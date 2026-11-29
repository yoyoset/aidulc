//! application/sync_v2_service.rs —— 多设备「拉取 → 离线使用 → 回传」合并编排 (v41)
//!
//! 这里只做**跨表编排**与冲突裁决, 每张表仍由自己的 repo 写:
//! - 阅读位置 → ReadingRepo::merge_client_state (字段级: 位置按时间戳/书签并集)
//! - 阅读时长 → ReadingSessionsRepo 幂等账本 + ReadingRepo::add_daily_time
//! - 生词 SRS → VocabRepo::upsert_sync (updated_at LWW, 同毫秒取 reviews 大者)
//! - 语料笔记 → HighlightsRepo::upsert (updated_at LWW)
//! - 删除墓碑 → SyncTombstonesRepo (并拒绝早于墓碑的旧离线写入)
//!
//! 为什么不能复用 desktop 的 `sync_service`: 那套是"以整个 .aidu-data 包推拉"的
//! 单用户模型, 会整行覆盖阅读状态 (G8) 且没有墓碑 (G9), 多设备必然丢数据。

use serde_json::{json, Value};

use crate::domain::vocab::VOCAB_PROFILE_ID;
use crate::store::highlights_repo::{Highlight, HighlightsRepo};
use crate::store::reading_repo::{ReadingRepo, ReadingState};
use crate::store::reading_sessions_repo::ReadingSessionsRepo;
use crate::store::sync_tombstones_repo::{SyncTombstonesRepo, ENTITY_HIGHLIGHT, ENTITY_VOCAB};
use crate::store::vocab_repo::{normalize_lang, VocabRepo};
use crate::store::Db;

pub const PULL_LIMIT: usize = 2000;
/// 单段阅读账单上限: 12 小时。超过的一律截断, 防止时钟错乱把统计冲爆。
const MAX_SESSION_MS: i64 = 12 * 60 * 60 * 1000;

fn tomb_key_vocab(lang: &str, lemma: &str) -> String {
    format!("{}:{}", normalize_lang(lang), lemma.trim().to_lowercase())
}

/// 增量拉取: 返回服务端自 `since` 以来该账户的所有变化 + 删除墓碑。
pub fn pull(db: &Db, user_id: &str, since: i64) -> Value {
    let now = crate::store::now_ms_for_store();
    let reading = ReadingRepo::new(db).changed_since(user_id, since, PULL_LIMIT);
    let vocab = VocabRepo::new(db).changed_since(user_id, since, PULL_LIMIT);
    let highlights = HighlightsRepo::new(db).changed_since(user_id, since, PULL_LIMIT);
    let tombstones = SyncTombstonesRepo::new(db).since(user_id, since, PULL_LIMIT);
    json!({
        "server_time": now,
        "since": since,
        "reading": reading,
        "vocab": vocab,
        "highlights": highlights,
        "tombstones": tombstones,
        "counts": {
            "reading": reading.len(),
            "vocab": vocab.len(),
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
    let tombstones = SyncTombstonesRepo::new(db);
    if tombstones.deleted_after(
        user_id,
        ENTITY_VOCAB,
        &tomb_key_vocab(&lang, &entry.lemma),
        entry.updated_at,
    ) {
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
    if let Some(cur) = repo.get(user_id, &h.id) {
        if h.updated_at <= cur.updated_at {
            return Ok(false);
        }
    }
    repo.upsert(&h)?;
    Ok(true)
}

fn record_reading_session(db: &Db, user_id: &str, v: &Value) -> Result<bool, String> {
    let session_id = v
        .get("session_id")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let book_key = v
        .get("book_key")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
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
    let inserted =
        ReadingSessionsRepo::new(db).record(&session_id, user_id, &book_key, day, delta)?;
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

/// 批量回传。返回 `{applied, rejected}` 计数, 供客户端清 Outbox。
pub fn push(db: &Db, user_id: &str, body: &Value) -> Result<Value, String> {
    let array = |key: &str| -> Vec<Value> {
        body.get(key)
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
    };
    let mut applied = json!({ "reading": 0, "sessions": 0, "vocab": 0, "highlights": 0,
                              "vocab_deletes": 0, "highlight_deletes": 0 });
    let mut rejected = json!({ "vocab": 0, "highlights": 0 });
    let mut errs: Vec<String> = Vec::new();

    for v in array("reading") {
        match push_reading(db, user_id, &v) {
            Ok(()) => applied["reading"] = json!(applied["reading"].as_i64().unwrap_or(0) + 1),
            Err(e) => errs.push(e),
        }
    }
    for v in array("reading_sessions") {
        match record_reading_session(db, user_id, &v) {
            Ok(true) => applied["sessions"] = json!(applied["sessions"].as_i64().unwrap_or(0) + 1),
            Ok(false) => {}
            Err(e) => errs.push(e),
        }
    }
    for v in array("vocab") {
        match merge_vocab(db, user_id, &v) {
            Ok(true) => applied["vocab"] = json!(applied["vocab"].as_i64().unwrap_or(0) + 1),
            Ok(false) => rejected["vocab"] = json!(rejected["vocab"].as_i64().unwrap_or(0) + 1),
            Err(e) => errs.push(e),
        }
    }
    for v in array("highlights") {
        match merge_highlight(db, user_id, &v) {
            Ok(true) => {
                applied["highlights"] = json!(applied["highlights"].as_i64().unwrap_or(0) + 1)
            }
            Ok(false) => {
                rejected["highlights"] = json!(rejected["highlights"].as_i64().unwrap_or(0) + 1)
            }
            Err(e) => errs.push(e),
        }
    }
    let tombstones = SyncTombstonesRepo::new(db);
    let repo = VocabRepo::new(db);
    for v in array("vocab_deletes") {
        let lang = normalize_lang(v.get("lang").and_then(|x| x.as_str()).unwrap_or("en"));
        let lemma = v.get("lemma").and_then(|x| x.as_str()).unwrap_or("");
        if lemma.is_empty() {
            continue;
        }
        let at = v
            .get("deleted_at")
            .and_then(|x| x.as_i64())
            .unwrap_or_else(crate::store::now_ms_for_store);
        repo.in_lang(&lang)
            .remove(user_id, VOCAB_PROFILE_ID, lemma)?;
        tombstones.record(user_id, ENTITY_VOCAB, &tomb_key_vocab(&lang, lemma), at)?;
        applied["vocab_deletes"] = json!(applied["vocab_deletes"].as_i64().unwrap_or(0) + 1);
    }
    let hl_repo = HighlightsRepo::new(db);
    for v in array("highlight_deletes") {
        let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let at = v
            .get("deleted_at")
            .and_then(|x| x.as_i64())
            .unwrap_or_else(crate::store::now_ms_for_store);
        hl_repo.remove(user_id, id)?;
        tombstones.record(user_id, ENTITY_HIGHLIGHT, id, at)?;
        applied["highlight_deletes"] =
            json!(applied["highlight_deletes"].as_i64().unwrap_or(0) + 1);
    }
    rejected["errors"] = json!(errs);
    Ok(json!({
        "applied": applied,
        "rejected": rejected,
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
        assert_eq!(got.meaning, "新释义");
        assert_eq!(got.reviews, 5);
    }

    #[test]
    fn tombstone_blocks_stale_resurrection() {
        let db = temp_db();
        push(&db, "me", &json!({"vocab": [vocab("bank", 100, 1)]})).unwrap();
        // 删除 (墓碑 deleted_at=300)
        push(
            &db,
            "me",
            &json!({"vocab_deletes": [{"lang":"en","lemma":"bank","deleted_at":300}]}),
        )
        .unwrap();
        assert!(VocabRepo::new(&db)
            .get("me", VOCAB_PROFILE_ID, "bank")
            .is_none());
        // 离线设备拿着旧数据 (updated_at=100) 回传 → 必须拒绝
        let r = push(&db, "me", &json!({"vocab": [vocab("bank", 100, 1)]})).unwrap();
        assert_eq!(r["rejected"]["vocab"], 1);
        assert!(
            VocabRepo::new(&db)
                .get("me", VOCAB_PROFILE_ID, "bank")
                .is_none(),
            "旧离线写入不能复活已删词"
        );
        // 删除后用户又主动重加 (更新的写入) → 放行
        let r = push(&db, "me", &json!({"vocab": [vocab("bank", 400, 1)]})).unwrap();
        assert_eq!(r["applied"]["vocab"], 1);
    }

    #[test]
    fn two_offline_devices_add_reading_time_and_keep_newest_position() {
        let db = temp_db();
        let day = 19_000;
        push(
            &db,
            "me",
            &json!({"reading_sessions": [
                {"session_id":"tablet-1","book_key":"b","day":day,"delta_ms":20*60_000},
                {"session_id":"phone-1","book_key":"b","day":day,"delta_ms":30*60_000}
            ]}),
        )
        .unwrap();
        let total = ReadingRepo::new(&db).daily_times("me", "b", day, day);
        assert_eq!(total[0].1, 50 * 60_000, "两设备离线时长应相加");

        // 重传同一批账单 → 不重复
        push(
            &db,
            "me",
            &json!({"reading_sessions": [
                {"session_id":"tablet-1","book_key":"b","day":day,"delta_ms":20*60_000}
            ]}),
        )
        .unwrap();
        assert_eq!(
            ReadingRepo::new(&db).daily_times("me", "b", day, day)[0].1,
            50 * 60_000
        );

        // 位置: 后读的手机 (位置时间更新) 赢, 但书签取并集
        push(
            &db,
            "me",
            &json!({"reading": [{
                "book_key":"b","chapter":1,"position_ms":10,"position_updated_at":100,
                "bookmarks":{"1":[{"i":3,"at":100}]},"time_spent_ms":0
            }]}),
        )
        .unwrap();
        push(
            &db,
            "me",
            &json!({"reading": [{
                "book_key":"b","chapter":2,"position_ms":99,"position_updated_at":50,
                "bookmarks":{"2":[{"i":7,"at":50}]},"time_spent_ms":0
            }]}),
        )
        .unwrap();
        let st = ReadingRepo::new(&db).get("me", "b").unwrap();
        assert_eq!((st.chapter, st.position_ms), (1, 10), "位置按时间戳取最新");
        assert!(
            st.bookmarks.contains_key("1") && st.bookmarks.contains_key("2"),
            "书签并集"
        );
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
        assert_eq!(
            HighlightsRepo::new(&db)
                .get("me", "h1")
                .unwrap()
                .selected_text,
            "new"
        );
        push(
            &db,
            "me",
            &json!({"highlight_deletes":[{"id":"h1","deleted_at":30}]}),
        )
        .unwrap();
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
}
