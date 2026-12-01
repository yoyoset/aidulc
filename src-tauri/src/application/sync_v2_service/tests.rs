//! sync_v2_service/tests.rs —— sync_v2_service 单元测试

use super::*;
use crate::domain::vocab::VOCAB_PROFILE_ID;
use crate::store::highlights_repo::HighlightsRepo;
use crate::store::reading_repo::ReadingRepo;
use crate::store::reading_sessions_repo::ReadingSessionsRepo;
use crate::store::vocab_repo::VocabRepo;
use crate::store::word_events_repo::WordEventsRepo;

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
