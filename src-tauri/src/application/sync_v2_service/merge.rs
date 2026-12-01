//! sync_v2_service/merge.rs —— 单实体 LWW / 幂等合并与批处理报告

use serde_json::{json, Value};

use crate::domain::vocab::VOCAB_PROFILE_ID;
use crate::store::highlights_repo::{Highlight, HighlightsRepo};
use crate::store::reading_repo::{ReadingRepo, ReadingState};
use crate::store::reading_sessions_repo::ReadingSessionsRepo;
use crate::store::sync_tombstones_repo::{SyncTombstonesRepo, ENTITY_HIGHLIGHT, ENTITY_VOCAB};
use crate::store::vocab_repo::{normalize_lang, VocabRepo};
use crate::store::Db;

/// 单段阅读账单上限: 12 小时。超过的一律截断, 防止时钟错乱把统计冲爆。
const MAX_SESSION_MS: i64 = 12 * 60 * 60 * 1000;

fn tomb_key_vocab(lang: &str, lemma: &str) -> String {
    format!("{}:{}", normalize_lang(lang), lemma.trim().to_lowercase())
}

fn client_id(v: &Value, prefix: &str, index: usize) -> String {
    v.get("client_id")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| format!("{prefix}:{index}"))
}

fn item_result(id: &str, status: &str, code: &str, message: &str) -> Value {
    let mut v = json!({ "client_id": id, "status": status });
    if !code.is_empty() {
        v["code"] = json!(code);
    }
    if !message.is_empty() {
        v["message"] = json!(message);
    }
    v
}

fn bump(obj: &mut Value, key: &str) {
    obj[key] = json!(obj[key].as_i64().unwrap_or(0) + 1);
}

/// 逐项回传的累加器。抽出来是因为"计数 + results + errors"在每个实体的循环里
/// 都要重复一遍, 不抽的话 push 很快会超单函数 150 行。
pub(super) struct BatchReport {
    pub(super) applied: Value,
    pub(super) rejected: Value,
    pub(super) results: Vec<Value>,
    pub(super) errs: Vec<String>,
}

impl BatchReport {
    pub(super) fn new() -> Self {
        Self {
            applied: json!({ "reading": 0, "sessions": 0, "vocab": 0, "word_events": 0,
                             "highlights": 0, "vocab_deletes": 0, "highlight_deletes": 0 }),
            rejected: json!({ "vocab": 0, "word_events": 0, "highlights": 0 }),
            results: Vec::new(),
            errs: Vec::new(),
        }
    }

    pub(super) fn ok(&mut self, id: &str, key: &str) {
        bump(&mut self.applied, key);
        self.results.push(item_result(id, "accepted", "", ""));
    }

    /// 幂等重复: 不算失败也不算新写入, 与 accepted 一样由客户端清队列。
    pub(super) fn dup(&mut self, id: &str, code: &str, message: &str) {
        self.results
            .push(item_result(id, "duplicate", code, message));
    }

    pub(super) fn reject(&mut self, id: &str, key: &str, code: &str, message: &str) {
        bump(&mut self.rejected, key);
        self.results
            .push(item_result(id, "rejected", code, message));
    }

    pub(super) fn retry(&mut self, id: &str, err: &str) {
        self.errs.push(err.to_string());
        self.results.push(item_result(id, "retry", "INTERNAL", err));
    }

    /// 旧口径的幂等重复 (阅读账单): 状态仍是 accepted, 只用 code 区分, 免得旧客户端
    /// 只认 accepted/rejected 两个状态时把重复账单当成失败。
    fn accepted_dup(&mut self, id: &str, message: &str) {
        self.results
            .push(item_result(id, "accepted", "DUPLICATE", message));
    }
}

/// 逐项合并的统一外壳: 每个实体只提供"单条怎么合并"的闭包, 结果口径一致。
pub(super) fn run_items<F>(
    items: &[Value],
    prefix: &str,
    key: &str,
    rep: &mut BatchReport,
    mut f: F,
) where
    F: FnMut(&Value) -> Result<bool, String>,
{
    for (i, v) in items.iter().enumerate() {
        let id = client_id(v, prefix, i);
        match f(v) {
            Ok(true) => rep.ok(&id, key),
            Ok(false) => rep.reject(&id, key, "STALE_OR_TOMBSTONE", "更旧或已删除"),
            Err(e) => rep.retry(&id, &e),
        }
    }
}

/// 单条生词合并。返回 true = 接受(写入), false = 被墓碑/更旧数据拒绝。
pub(super) fn merge_vocab(db: &Db, user_id: &str, v: &Value) -> Result<bool, String> {
    let mut entry: crate::domain::vocab::VocabEntry =
        serde_json::from_value(v.clone()).map_err(|e| format!("生词格式不对: {e}"))?;
    let lang = normalize_lang(&entry.lang);
    entry.lang = lang.clone();
    let repo = VocabRepo::new(db).in_lang(&lang);
    let key = tomb_key_vocab(&lang, &entry.lemma);
    if SyncTombstonesRepo::new(db).deleted_after(user_id, ENTITY_VOCAB, &key, entry.updated_at) {
        return Ok(false);
    }
    if let Some(cur) = repo.get(user_id, VOCAB_PROFILE_ID, &entry.lemma) {
        let newer = entry.updated_at > cur.updated_at
            || (entry.updated_at == cur.updated_at && entry.reviews > cur.reviews);
        if !newer {
            return Ok(false);
        }
    }
    repo.upsert_sync(entry, user_id, VOCAB_PROFILE_ID)?;
    Ok(true)
}

/// 单条笔记合并 (updated_at LWW, 墓碑优先)。
pub(super) fn merge_highlight(db: &Db, user_id: &str, v: &Value) -> Result<bool, String> {
    let mut h: Highlight =
        serde_json::from_value(v.clone()).map_err(|e| format!("笔记格式不对: {e}"))?;
    h.user_id = user_id.to_string();
    let tombstones = SyncTombstonesRepo::new(db);
    if tombstones.deleted_after(user_id, ENTITY_HIGHLIGHT, &h.id, h.updated_at) {
        return Ok(false);
    }
    let repo = HighlightsRepo::new(db);
    let stale = repo
        .get(user_id, &h.id)
        .is_some_and(|cur| h.updated_at <= cur.updated_at);
    if stale {
        return Ok(false);
    }
    repo.upsert(&h)?;
    Ok(true)
}

fn record_reading_session(db: &Db, user_id: &str, v: &Value) -> Result<bool, String> {
    let text = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("");
    let session_id = text("session_id").to_string();
    let book_key = text("book_key").to_string();
    if book_key.is_empty() {
        return Err("阅读时长账单缺 book_key".into());
    }
    let day = v
        .get("day")
        .and_then(|x| x.as_i64())
        .unwrap_or_else(|| crate::store::now_ms_for_store() / 86_400_000);
    let delta = v
        .get("delta_ms")
        .and_then(|x| x.as_i64())
        .unwrap_or(0)
        .clamp(0, MAX_SESSION_MS);
    // 旧客户端不带 mode: 按精读算 (record_with_mode 也会把未知值收敛为 read)。
    let mode = v.get("mode").and_then(|x| x.as_str()).unwrap_or("read");
    let repo = ReadingSessionsRepo::new(db);
    let inserted = repo.record_with_mode(&session_id, user_id, &book_key, day, delta, mode)?;
    if inserted && delta > 0 {
        ReadingRepo::new(db).add_daily_time(user_id, &book_key, day, delta)?;
    }
    Ok(inserted)
}

pub(super) fn push_reading(db: &Db, user_id: &str, v: &Value) -> Result<(), String> {
    let mut rs: ReadingState =
        serde_json::from_value(v.clone()).map_err(|e| format!("阅读状态格式不对: {e}"))?;
    rs.user_id = user_id.to_string();
    ReadingRepo::new(db).merge_client_state(&rs)?;
    Ok(())
}

pub(super) fn push_sessions(db: &Db, user_id: &str, items: &[Value], rep: &mut BatchReport) {
    for (i, v) in items.iter().enumerate() {
        let id = client_id(v, "session", i);
        match record_reading_session(db, user_id, v) {
            Ok(true) => rep.ok(&id, "sessions"),
            Ok(false) => rep.accepted_dup(&id, "已记账，幂等忽略"),
            Err(e) => rep.retry(&id, &e),
        }
    }
}

pub(super) fn push_vocab_deletes(db: &Db, user_id: &str, items: &[Value], rep: &mut BatchReport) {
    let tombstones = SyncTombstonesRepo::new(db);
    let repo = VocabRepo::new(db);
    for (i, v) in items.iter().enumerate() {
        let id = client_id(v, "vocab_delete", i);
        let lang = normalize_lang(v.get("lang").and_then(|x| x.as_str()).unwrap_or("en"));
        let lemma = v.get("lemma").and_then(|x| x.as_str()).unwrap_or("");
        if lemma.is_empty() {
            rep.reject(&id, "vocab", "BAD_ITEM", "缺少 lemma");
            continue;
        }
        let at = v
            .get("deleted_at")
            .and_then(|x| x.as_i64())
            .unwrap_or_else(crate::store::now_ms_for_store);
        let key = tomb_key_vocab(&lang, lemma);
        let removed = repo
            .in_lang(&lang)
            .remove(user_id, VOCAB_PROFILE_ID, lemma)
            .and_then(|_| tombstones.record(user_id, ENTITY_VOCAB, &key, at));
        match removed {
            Ok(()) => rep.ok(&id, "vocab_deletes"),
            Err(e) => rep.retry(&id, &e),
        }
    }
}

pub(super) fn push_highlight_deletes(
    db: &Db,
    user_id: &str,
    items: &[Value],
    rep: &mut BatchReport,
) {
    let tombstones = SyncTombstonesRepo::new(db);
    let repo = HighlightsRepo::new(db);
    for (i, v) in items.iter().enumerate() {
        let id = client_id(v, "highlight_delete", i);
        let target = v.get("id").and_then(|x| x.as_str()).unwrap_or("");
        if target.is_empty() {
            rep.reject(&id, "highlights", "BAD_ITEM", "缺少 id");
            continue;
        }
        let at = v
            .get("deleted_at")
            .and_then(|x| x.as_i64())
            .unwrap_or_else(crate::store::now_ms_for_store);
        let removed = repo
            .remove(user_id, target)
            .and_then(|_| tombstones.record(user_id, ENTITY_HIGHLIGHT, target, at));
        match removed {
            Ok(()) => rep.ok(&id, "highlight_deletes"),
            Err(e) => rep.retry(&id, &e),
        }
    }
}
