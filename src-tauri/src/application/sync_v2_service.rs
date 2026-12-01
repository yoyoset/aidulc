//! application/sync_v2_service.rs —— 多设备「拉取 → 离线使用 → 回传」合并编排 (v41, v43 加 word_events)
//!
//! 这里只做**跨表编排**与冲突裁决, 每张表仍由自己的 repo 写:
//! - 阅读位置 → ReadingRepo::merge_client_state (字段级: 位置按时间戳/书签并集)
//! - 阅读时长 → ReadingSessionsRepo 幂等账本 (按 mode 分账) + ReadingRepo::add_daily_time
//! - 生词 SRS → VocabRepo::upsert_sync (updated_at LWW, 同毫秒取 reviews 大者)
//! - 语料笔记 → HighlightsRepo::upsert (updated_at LWW)
//! - 删除墓碑 → SyncTombstonesRepo (并拒绝早于墓碑的旧离线写入)
//! - 词事件 → `word_events.rs` (30 天窗口 / event_id 幂等 / lemma 归一, 规则与上面几项不同)
//!
//! 为什么不能复用 desktop 的 `sync_service`: 那套是"以整个 .aidu-data 包推拉"的
//! 单用户模型, 会整行覆盖阅读状态 (G8) 且没有墓碑 (G9), 多设备必然丢数据。

mod word_events;

use serde_json::{json, Value};

use crate::domain::vocab::VOCAB_PROFILE_ID;
use crate::store::highlights_repo::{Highlight, HighlightsRepo};
use crate::store::reading_repo::{ReadingRepo, ReadingState};
use crate::store::reading_sessions_repo::ReadingSessionsRepo;
use crate::store::sync_tombstones_repo::{SyncTombstonesRepo, ENTITY_HIGHLIGHT, ENTITY_VOCAB};
use crate::store::vocab_repo::{normalize_lang, VocabRepo};
use crate::store::word_events_repo::WordEventsRepo;
use crate::store::Db;

pub const PULL_LIMIT: usize = 2000;
/// 单段阅读账单上限: 12 小时。超过的一律截断, 防止时钟错乱把统计冲爆。
const MAX_SESSION_MS: i64 = 12 * 60 * 60 * 1000;

/// 分实体游标。旧客户端仍可只传一个 `since`，五个字段都取同一个值。
#[derive(Debug, Clone, Copy)]
pub struct SyncCursors {
    pub reading: i64,
    pub vocab: i64,
    pub events: i64,
    pub highlights: i64,
    pub tombstones: i64,
}

impl SyncCursors {
    pub fn from_since(since: i64) -> Self {
        Self {
            reading: since,
            vocab: since,
            events: since,
            highlights: since,
            tombstones: since,
        }
    }

    pub fn legacy_since(&self) -> i64 {
        let all = [
            self.reading,
            self.vocab,
            self.events,
            self.highlights,
            self.tombstones,
        ];
        all.into_iter().min().unwrap_or(0)
    }
}

fn tomb_key_vocab(lang: &str, lemma: &str) -> String {
    format!("{}:{}", normalize_lang(lang), lemma.trim().to_lowercase())
}

/// 增量拉取: 返回服务端自 `since` 以来该账户的所有变化 + 删除墓碑。
/// 保留旧签名给测试/旧调用方；新 HTTP 入口按实体游标调用 `pull_page`。
pub fn pull(db: &Db, user_id: &str, since: i64) -> Value {
    pull_page(db, user_id, &SyncCursors::from_since(since))
}

/// 按实体游标分页拉取。每实体最多 `PULL_LIMIT` 条；任一实体截断时
/// `has_more=true`，客户端不得推进该实体 cursor。
pub fn pull_page(db: &Db, user_id: &str, cursors: &SyncCursors) -> Value {
    let snapshot = crate::store::now_ms_for_store();
    // B2: 事件下限取 max(客户端游标, 30 天前), 游标再旧也不把更早的事件带出去。
    let events_since = word_events::events_since(cursors.events, snapshot);
    let (reading, reading_cursor) =
        ReadingRepo::new(db).changed_since_with_cursor(user_id, cursors.reading, PULL_LIMIT);
    let (vocab, vocab_cursor) =
        VocabRepo::new(db).changed_since_with_cursor(user_id, cursors.vocab, PULL_LIMIT);
    let (events, events_cursor) =
        WordEventsRepo::new(db).changed_since_with_cursor(user_id, events_since, PULL_LIMIT);
    let (highlights, highlights_cursor) =
        HighlightsRepo::new(db).changed_since_with_cursor(user_id, cursors.highlights, PULL_LIMIT);
    let (tombstones, tombstones_cursor) =
        SyncTombstonesRepo::new(db).since_with_cursor(user_id, cursors.tombstones, PULL_LIMIT);

    let full = |n: usize| n >= PULL_LIMIT;
    let has_more = full(reading.len())
        || full(vocab.len())
        || full(events.len())
        || full(highlights.len())
        || full(tombstones.len());
    // 旧客户端只看 server_time。截断时返回旧 since，强制它重拉同一页；
    // 新客户端看 entity_cursors，按实体推进。
    let server_time = if has_more {
        cursors.legacy_since()
    } else {
        snapshot
    };
    json!({
        "server_time": server_time,
        "since": cursors.legacy_since(),
        "next_since": server_time,
        "has_more": has_more,
        "entity_cursors": {
            "reading": reading_cursor,
            "vocab": vocab_cursor,
            "events": events_cursor,
            "highlights": highlights_cursor,
            "tombstones": tombstones_cursor,
        },
        "reading": reading,
        "vocab": vocab,
        "word_events": events,
        "highlights": highlights,
        "tombstones": tombstones,
        "counts": {
            "reading": reading.len(),
            "vocab": vocab.len(),
            "events": events.len(),
            "highlights": highlights.len(),
            "tombstones": tombstones.len(),
        }
    })
}

/// 单条生词合并。返回 true = 接受(写入), false = 被墓碑/更旧数据拒绝。
fn merge_vocab(db: &Db, user_id: &str, v: &Value) -> Result<bool, String> {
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
fn merge_highlight(db: &Db, user_id: &str, v: &Value) -> Result<bool, String> {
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

fn push_reading(db: &Db, user_id: &str, v: &Value) -> Result<(), String> {
    let mut rs: ReadingState =
        serde_json::from_value(v.clone()).map_err(|e| format!("阅读状态格式不对: {e}"))?;
    rs.user_id = user_id.to_string();
    ReadingRepo::new(db).merge_client_state(&rs)?;
    Ok(())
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
struct BatchReport {
    applied: Value,
    rejected: Value,
    results: Vec<Value>,
    errs: Vec<String>,
}

impl BatchReport {
    fn new() -> Self {
        Self {
            applied: json!({ "reading": 0, "sessions": 0, "vocab": 0, "word_events": 0,
                             "highlights": 0, "vocab_deletes": 0, "highlight_deletes": 0 }),
            rejected: json!({ "vocab": 0, "word_events": 0, "highlights": 0 }),
            results: Vec::new(),
            errs: Vec::new(),
        }
    }

    fn ok(&mut self, id: &str, key: &str) {
        bump(&mut self.applied, key);
        self.results.push(item_result(id, "accepted", "", ""));
    }

    /// 幂等重复: 不算失败也不算新写入, 与 accepted 一样由客户端清队列。
    fn dup(&mut self, id: &str, code: &str, message: &str) {
        self.results
            .push(item_result(id, "duplicate", code, message));
    }

    fn reject(&mut self, id: &str, key: &str, code: &str, message: &str) {
        bump(&mut self.rejected, key);
        self.results
            .push(item_result(id, "rejected", code, message));
    }

    fn retry(&mut self, id: &str, err: &str) {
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
fn run_items<F>(items: &[Value], prefix: &str, key: &str, rep: &mut BatchReport, mut f: F)
where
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

fn push_sessions(db: &Db, user_id: &str, items: &[Value], rep: &mut BatchReport) {
    for (i, v) in items.iter().enumerate() {
        let id = client_id(v, "session", i);
        match record_reading_session(db, user_id, v) {
            Ok(true) => rep.ok(&id, "sessions"),
            Ok(false) => rep.accepted_dup(&id, "已记账，幂等忽略"),
            Err(e) => rep.retry(&id, &e),
        }
    }
}

fn push_vocab_deletes(db: &Db, user_id: &str, items: &[Value], rep: &mut BatchReport) {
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

fn push_highlight_deletes(db: &Db, user_id: &str, items: &[Value], rep: &mut BatchReport) {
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

/// 批量回传。保留 `{applied, rejected}` 计数，并新增逐项 `results`。
pub fn push(db: &Db, user_id: &str, body: &Value) -> Result<Value, String> {
    let array = |key: &str| -> Vec<Value> {
        body.get(key)
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
    };
    // 500 条上限先查: 整批拒收发生在任何写入之前, 不会留下"处理了一半"的状态。
    let events = array("word_events");
    if events.len() > word_events::MAX_WORD_EVENTS_PER_BATCH {
        return Err(format!(
            "单批 word_events 最多 {} 条",
            word_events::MAX_WORD_EVENTS_PER_BATCH
        ));
    }
    let mut rep = BatchReport::new();
    let vocab = array("vocab");
    run_items(&array("reading"), "reading", "reading", &mut rep, |v| {
        push_reading(db, user_id, v).map(|_| true)
    });
    push_sessions(db, user_id, &array("reading_sessions"), &mut rep);
    // 生词先落库, 同一批里的 word_events 才能重算到已存在的汇总列上。
    run_items(&vocab, "vocab", "vocab", &mut rep, |v| {
        merge_vocab(db, user_id, v)
    });
    word_events::push(db, user_id, &events, &mut rep);
    run_items(
        &array("highlights"),
        "highlight",
        "highlights",
        &mut rep,
        |v| merge_highlight(db, user_id, v),
    );
    push_vocab_deletes(db, user_id, &array("vocab_deletes"), &mut rep);
    push_highlight_deletes(db, user_id, &array("highlight_deletes"), &mut rep);
    rep.rejected["errors"] = json!(rep.errs);
    Ok(json!({
        "applied": rep.applied,
        "rejected": rep.rejected,
        "results": rep.results,
        "server_time": crate::store::now_ms_for_store(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> Db {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("aidulc_sync2_test_{}_{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Db::open(path.to_str().unwrap()).unwrap()
    }

    fn vocab(word: &str, updated_at: i64, reviews: i64) -> Value {
        json!({
            "word": word, "lemma": word, "lang": "en", "meaning": "释义",
            "updatedAt": updated_at, "addedAt": 1, "reviews": reviews,
            "stage": "new", "easeFactor": 2.5
        })
    }

    fn event(id: &str, lemma: &str, kind: &str, at: i64) -> Value {
        // day 是客户端本地日 YYYYMMDD (契约 wordEvent.day), 不是 epoch 天。
        json!({ "event_id": id, "lang": "en", "lemma": lemma, "event_type": kind,
                "surface_form": lemma, "book_key": "b", "chapter": 1,
                "day": 20261201, "created_at": at })
    }

    #[test]
    fn lww_by_updated_at_and_reviews_tiebreak() {
        let db = temp_db();
        // 旧写入
        push(&db, "me", &json!({"vocab": [vocab("bank", 100, 1)]})).unwrap();
        // 更旧的写入被拒
        let r = push(&db, "me", &json!({"vocab": [vocab("bank", 50, 9)]})).unwrap();
        assert_eq!(r["rejected"]["vocab"], 1);
        // 更新的写入胜出
        let r = push(&db, "me", &json!({"vocab": [vocab("bank", 200, 1)]})).unwrap();
        assert_eq!(r["applied"]["vocab"], 1);
        // 同毫秒取 reviews 大者
        let mut newer = vocab("bank", 200, 5);
        newer["meaning"] = json!("新释义");
        push(&db, "me", &json!({"vocab": [newer]})).unwrap();
        let got = VocabRepo::new(&db)
            .get("me", VOCAB_PROFILE_ID, "bank")
            .unwrap();
        assert_eq!((got.meaning.as_str(), got.reviews), ("新释义", 5));
    }

    #[test]
    fn tombstone_blocks_stale_resurrection() {
        let db = temp_db();
        push(&db, "me", &json!({"vocab": [vocab("bank", 100, 1)]})).unwrap();
        // 删除 (墓碑 deleted_at=300)
        let del = json!({"vocab_deletes": [{"lang":"en","lemma":"bank","deleted_at":300}]});
        push(&db, "me", &del).unwrap();
        let gone = VocabRepo::new(&db).get("me", VOCAB_PROFILE_ID, "bank");
        assert!(gone.is_none());
        // 离线设备拿着旧数据 (updated_at=100) 回传 → 必须拒绝
        let r = push(&db, "me", &json!({"vocab": [vocab("bank", 100, 1)]})).unwrap();
        assert_eq!(r["rejected"]["vocab"], 1);
        let still_gone = VocabRepo::new(&db).get("me", VOCAB_PROFILE_ID, "bank");
        assert!(still_gone.is_none(), "旧离线写入不能复活已删词");
        // 删除后用户又主动重加 (更新的写入) → 放行
        let r = push(&db, "me", &json!({"vocab": [vocab("bank", 400, 1)]})).unwrap();
        assert_eq!(r["applied"]["vocab"], 1);
    }

    #[test]
    fn two_offline_devices_add_reading_time_and_keep_newest_position() {
        let db = temp_db();
        let day = 19_000;
        let batch = json!({"reading_sessions": [
            {"session_id":"tablet-1","book_key":"b","day":day,"delta_ms":20*60_000},
            {"session_id":"phone-1","book_key":"b","day":day,"delta_ms":30*60_000}
        ]});
        push(&db, "me", &batch).unwrap();
        let total = ReadingRepo::new(&db).daily_times("me", "b", day, day);
        assert_eq!(total[0].1, 50 * 60_000, "两设备离线时长应相加");

        // 重传同一批账单 → 不重复
        let again = json!({"reading_sessions": [
            {"session_id":"tablet-1","book_key":"b","day":day,"delta_ms":20*60_000}
        ]});
        push(&db, "me", &again).unwrap();
        let after = ReadingRepo::new(&db).daily_times("me", "b", day, day);
        assert_eq!(after[0].1, 50 * 60_000);

        // 位置: 后读的手机 (位置时间更新) 赢, 但书签取并集
        let later = json!({"reading": [{ "book_key":"b","chapter":1,"position_ms":10,
            "position_updated_at":100,"bookmarks":{"1":[{"i":3,"at":100}]},"time_spent_ms":0 }]});
        let older = json!({"reading": [{ "book_key":"b","chapter":2,"position_ms":99,
            "position_updated_at":50,"bookmarks":{"2":[{"i":7,"at":50}]},"time_spent_ms":0 }]});
        push(&db, "me", &later).unwrap();
        push(&db, "me", &older).unwrap();
        let st = ReadingRepo::new(&db).get("me", "b").unwrap();
        assert_eq!((st.chapter, st.position_ms), (1, 10), "位置按时间戳取最新");
        let union = st.bookmarks.contains_key("1") && st.bookmarks.contains_key("2");
        assert!(union, "书签并集");
    }

    #[test]
    fn pull_is_incremental_and_user_scoped() {
        let db = temp_db();
        push(&db, "me", &json!({"vocab": [vocab("bank", 100, 1)]})).unwrap();
        push(&db, "kid", &json!({"vocab": [vocab("bank", 100, 1)]})).unwrap();
        let all = pull(&db, "me", 0);
        assert_eq!(all["vocab"].as_array().unwrap().len(), 1, "只拉自己的词");
        let none = pull(&db, "me", 101);
        assert_eq!(none["vocab"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn push_returns_per_item_results_and_keeps_counts() {
        let db = temp_db();
        let mut ok = vocab("bank", 100, 1);
        ok["client_id"] = json!("v-ok");
        let mut old = vocab("bank", 50, 1);
        old["client_id"] = json!("v-old");
        let body = json!({
            "client_id": "batch-1",
            "vocab": [ok, old],
            "reading_sessions": [
                { "client_id": "s-1", "session_id": "s1", "book_key": "b", "delta_ms": 1000 }
            ]
        });
        let r = push(&db, "me", &body).unwrap();
        let results = r["results"].as_array().unwrap();
        assert_eq!(results.len(), 3, "{r}");
        let by_id = |id: &str| results.iter().find(|x| x["client_id"] == id).unwrap();
        assert_eq!(by_id("v-ok")["status"], "accepted");
        assert_eq!(by_id("v-old")["status"], "rejected");
        assert_eq!(by_id("s-1")["status"], "accepted");
        assert_eq!(r["applied"]["vocab"], 1);
        assert_eq!(r["rejected"]["vocab"], 1);
    }

    #[test]
    fn pull_page_reports_entity_cursors_and_has_more() {
        let db = temp_db();
        let items: Vec<Value> = (0..PULL_LIMIT + 1)
            .map(|i| vocab(&format!("word{i}"), 100 + i as i64, 1))
            .collect();
        push(&db, "me", &json!({ "vocab": items })).unwrap();

        let first = pull_page(&db, "me", &SyncCursors::from_since(0));
        assert_eq!(first["has_more"], true);
        assert_eq!(first["vocab"].as_array().unwrap().len(), PULL_LIMIT);
        let cursor = first["entity_cursors"]["vocab"].as_i64().unwrap();
        assert!(cursor > 0);

        let next = SyncCursors {
            reading: 0,
            vocab: cursor,
            events: 0,
            highlights: 0,
            tombstones: 0,
        };
        let second = pull_page(&db, "me", &next);
        assert_eq!(second["has_more"], false);
        // 游标用 >= 保证同毫秒不丢；边界会重复，客户端按 updated_at 幂等合并。
        let n = second["vocab"].as_array().unwrap().len();
        assert!((1..=2).contains(&n));
    }

    #[test]
    fn highlight_lww_and_delete_tombstone() {
        let db = temp_db();
        let h = |updated: i64, text: &str| {
            json!({"id":"h1","book_key":"b","chapter":0,"sentence_index":0,
                   "selected_text":text,"note":"","category":"idiom",
                   "created_at":1,"updated_at":updated})
        };
        push(&db, "me", &json!({"highlights": [h(10, "old")]})).unwrap();
        let r = push(&db, "me", &json!({"highlights": [h(20, "new")]})).unwrap();
        assert_eq!(r["applied"]["highlights"], 1);
        let got = HighlightsRepo::new(&db).get("me", "h1").unwrap();
        assert_eq!(got.selected_text, "new");
        let del = json!({"highlight_deletes":[{"id":"h1","deleted_at":30}]});
        push(&db, "me", &del).unwrap();
        assert!(HighlightsRepo::new(&db).get("me", "h1").is_none());
        let r = push(&db, "me", &json!({"highlights": [h(20, "zombie")]})).unwrap();
        assert_eq!(r["rejected"]["highlights"], 1, "墓碑拒绝旧笔记复活");
    }

    #[test]
    fn vocab_entry_helper_never_imports_foreign_user() {
        // 服务器只按会话 user_id 落库: 请求体带 user_id 也不会写到别人名下。
        let db = temp_db();
        let mut v = vocab("bank", 10, 1);
        v["user_id"] = json!("victim");
        push(&db, "me", &json!({"vocab": [v]})).unwrap();
        assert!(VocabRepo::new(&db)
            .get("me", VOCAB_PROFILE_ID, "bank")
            .is_some());
        assert!(VocabRepo::new(&db)
            .get("victim", VOCAB_PROFILE_ID, "bank")
            .is_none());
    }

    #[test]
    fn word_events_pull_is_windowed_to_30_days() {
        let db = temp_db();
        let now = crate::store::now_ms_for_store();
        let window = word_events::EVENTS_WINDOW_MS;
        let old = event("e-old", "bank", "lookup", now - 61 * 86_400_000);
        let fresh = event("e-new", "bank", "lookup", now - 3 * 86_400_000);
        push(&db, "me", &json!({"word_events": [old, fresh]})).unwrap();
        let got = pull(&db, "me", 0);
        let events = got["word_events"].as_array().unwrap();
        let ids: Vec<&str> = events
            .iter()
            .map(|e| e["event_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["e-new"], "61 天前的事件不进同步管道");
        assert_eq!(got["counts"]["events"], 1);
        // 事件游标也不能被旧游标拖到 30 天窗口之前
        let cursor = got["entity_cursors"]["events"].as_i64().unwrap();
        assert!(cursor >= now - window);
    }

    #[test]
    fn replayed_event_id_does_not_double_count_clicks() {
        let db = temp_db();
        push(&db, "me", &json!({"vocab": [vocab("bank", 100, 1)]})).unwrap();
        let ev = event("e1", "bank", "lookup", crate::store::now_ms_for_store());
        let first = push(&db, "me", &json!({"word_events": [ev.clone()]})).unwrap();
        assert_eq!(first["applied"]["word_events"], 1);
        assert_eq!(first["results"][0]["status"], "accepted");
        // 同一 event_id 重放: 第二次是 duplicate, 汇总列不变
        let second = push(&db, "me", &json!({"word_events": [ev]})).unwrap();
        assert_eq!(second["results"][0]["status"], "duplicate");
        assert_eq!(second["applied"]["word_events"], 0);
        let rows = VocabRepo::new(&db)
            .in_lang("en")
            .word_rows("me", VOCAB_PROFILE_ID);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].click_count, 1, "同一 event_id 重放不双计");
    }

    #[test]
    fn offline_surface_form_merges_into_canonical_lemma() {
        let db = temp_db();
        let now = crate::store::now_ms_for_store();
        let run = event("e1", "run", "lookup", now);
        let running = event("e2", "running", "lookup", now + 1);
        push(&db, "me", &json!({"word_events": [run, running]})).unwrap();
        let repo = WordEventsRepo::new(&db);
        assert_eq!(repo.count_type_since("me", "en", "run", "lookup", 0), 2);
        assert_eq!(repo.count_type_since("me", "en", "running", "lookup", 0), 0);
    }

    #[test]
    fn reading_session_mode_splits_listen_time() {
        let db = temp_db();
        let batch = json!({"reading_sessions": [
            {"session_id":"s-read","book_key":"b","day":42,"delta_ms":1000},
            {"session_id":"s-listen","book_key":"b","day":42,"delta_ms":2000,"mode":"listen"}
        ]});
        push(&db, "me", &batch).unwrap();
        let totals = ReadingSessionsRepo::new(&db).mode_totals_day("me", 42);
        assert_eq!(totals, (1000, 0, 2000), "listen 单独累计");
        // 未知 mode 一律按 read 记账, 不静默丢时长
        let odd = json!({"reading_sessions": [
            {"session_id":"s-odd","book_key":"b","day":42,"delta_ms":500,"mode":"whatever"}
        ]});
        push(&db, "me", &odd).unwrap();
        assert_eq!(
            ReadingSessionsRepo::new(&db).mode_totals_day("me", 42),
            (1500, 0, 2000)
        );
    }
}
