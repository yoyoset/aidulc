//! 2.1 纯词库 / 事件账本 / 备料中心 HTTP 集成测试 (v43)
//!
//! 对着 docs/02 §5.1 的"必测用例"写负例: 未登录 401、越权 403、幂等重放、
//! 批量上限 413、跨账户隔离。全部走真实 axum 路由 + 临时库, 不 mock。

use super::*;
use axum::http::{Method, StatusCode};
use serde_json::{json, Value};

fn uid_of(state: &Arc<ServerState>, username: &str) -> String {
    crate::store::users_repo::UsersRepo::new(&state.db)
        .find_by_username(username)
        .expect("账户应存在")
        .id
}

fn word_event(id: &str, lemma: &str, kind: &str) -> Value {
    json!({
        "event_id": id,
        "lang": "en",
        "lemma": lemma,
        "event_type": kind,
        "surface_form": lemma,
        "context_sentence": format!("A sentence with {lemma}."),
        "book_key": "e1",
        "chapter": 0,
        "day": 20261201,
        "created_at": crate::store::now_ms_for_store(),
    })
}

#[tokio::test]
async fn words_require_login() {
    let state = temp_state("words_401", Some("boot-secret"));
    let app = router(&state);
    let (st, body, _) = call(app, Method::GET, "/api/v1/words", json!({}), None, None).await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "{body}");
}

#[tokio::test]
async fn add_list_and_click_counters_are_idempotent() {
    let state = temp_state("words_idem", Some("boot-secret"));
    let app = router(&state);
    let cookie = reader_login(app.clone()).await;

    // 1) 先点 2 次再"加入词库": 频次必须回填, 不是从 0 开始
    let batch = json!({ "events": [
        word_event("e1", "bank", "lookup"),
        word_event("e2", "bank", "lookup"),
    ]});
    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/word-events",
        batch,
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let results = body["data"]["results"].as_array().unwrap();
    assert!(results.iter().all(|r| r["status"] == "accepted"), "{body}");

    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/words",
        json!({ "lang": "en", "lemma": "bank", "brief_def": "n. 银行", "source_book_key": "e1" }),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["created"], true);
    assert_eq!(
        body["data"]["word"]["click_count"], 2,
        "加入词库应回填历史点击: {body}"
    );

    // 2) 重放同一 event_id 不双计
    let (_, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/word-events",
        json!({ "events": [word_event("e1", "bank", "lookup")] }),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(body["data"]["results"][0]["status"], "duplicate", "{body}");

    let (st, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/words?lang=en",
        json!({}),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["total"], 1);
    let w = &body["data"]["items"][0];
    assert_eq!(w["lemma"], "bank");
    assert_eq!(w["click_count"], 2, "重放不应加分: {body}");
    assert_eq!(w["in_current_book"], false, "还没读过这本书");
    assert!(w["priority_score"].as_i64().unwrap() >= 20);
}

#[tokio::test]
async fn three_lookups_of_unknown_word_nudge_promotion() {
    let state = temp_state("words_nudge", Some("boot-secret"));
    let app = router(&state);
    let cookie = reader_login(app.clone()).await;
    let mut body = json!({ "events": [
        word_event("n1", "serendipity", "lookup"),
        word_event("n2", "serendipity", "lookup"),
        word_event("n3", "serendipity", "lookup"),
    ]});
    // 归一化窗口按服务端 now 计算, 测试数据的时间要落在 14 天内
    let now = crate::store::now_ms_for_store();
    if let Some(evs) = body["events"].as_array_mut() {
        for e in evs {
            e["created_at"] = json!(now);
        }
    }
    let (st, resp, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/word-events",
        body,
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{resp}");
    let nudge = resp["data"]["nudge_promote"].as_array().unwrap();
    assert!(
        nudge.iter().any(|n| n["lemma"] == "serendipity"),
        "查满 3 次应提示入库: {resp}"
    );
}

#[tokio::test]
async fn words_are_scoped_to_the_session_account() {
    let state = temp_state("words_scope", Some("boot-secret"));
    let app = router(&state);
    let reader_cookie = reader_login(app.clone()).await;
    let (_, body, headers) = call(
        app.clone(),
        Method::POST,
        "/api/auth/login",
        json!({ "token": "boot-secret" }),
        None,
        None,
    )
    .await;
    assert_eq!(body["ok"], true);
    let admin_cookie = cookie_from(&headers);

    call(
        app.clone(),
        Method::POST,
        "/api/v1/words",
        json!({ "lang": "en", "lemma": "reticent" }),
        None,
        Some(&reader_cookie),
    )
    .await;
    let (_, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/words?lang=en",
        json!({}),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(body["data"]["total"], 0, "管理员看不到 kid 的词库: {body}");
}

#[tokio::test]
async fn event_batch_over_200_is_413() {
    let state = temp_state("words_413", Some("boot-secret"));
    let app = router(&state);
    let cookie = reader_login(app.clone()).await;
    let evs: Vec<Value> = (0..201)
        .map(|i| word_event(&format!("x{i}"), "bank", "lookup"))
        .collect();
    let (st, body, _) = call(
        app,
        Method::POST,
        "/api/v1/word-events",
        json!({ "events": evs }),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE, "{body}");
    assert_eq!(body["error"]["code"], "PAYLOAD_TOO_LARGE");
}

#[tokio::test]
async fn delete_word_writes_tombstone_and_hides_it() {
    let state = temp_state("words_delete", Some("boot-secret"));
    let app = router(&state);
    let cookie = reader_login(app.clone()).await;
    call(
        app.clone(),
        Method::POST,
        "/api/v1/words",
        json!({ "lang": "en", "lemma": "bank" }),
        None,
        Some(&cookie),
    )
    .await;
    let (st, body, _) = call(
        app.clone(),
        Method::DELETE,
        "/api/v1/words/en/bank",
        json!({}),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(body["data"]["tombstone_at"].as_i64().unwrap() > 0);

    let kid = uid_of(&state, "kid");
    let tomb =
        crate::store::sync_tombstones_repo::SyncTombstonesRepo::new(&state.db).since(&kid, 0, 10);
    assert!(
        tomb.iter().any(|t| t.entity_key == "en:bank"),
        "删词必须留墓碑: {tomb:?}"
    );

    let (_, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/words?lang=en",
        json!({}),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(body["data"]["total"], 0);

    // 再删一次 → 404 (不暴露"曾经存在")
    let (st, _, _) = call(
        app,
        Method::DELETE,
        "/api/v1/words/en/bank",
        json!({}),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn stats_overview_shape_and_counts() {
    let state = temp_state("words_stats", Some("boot-secret"));
    let app = router(&state);
    let cookie = reader_login(app.clone()).await;
    call(
        app.clone(),
        Method::POST,
        "/api/v1/words",
        json!({ "lang": "en", "lemma": "bank" }),
        None,
        Some(&cookie),
    )
    .await;
    let (st, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/word-stats/overview?lang=en&range=7d",
        json!({}),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let d = &body["data"];
    assert_eq!(d["total_words"], 1);
    assert_eq!(d["mastered_count"], 0);
    assert!(d["daily_series"].is_array());
    assert!(d["study_time_today_ms"]["read"].is_i64());
    assert!(d["streak_days"].is_i64());
}

#[tokio::test]
async fn prep_hub_is_admin_only_and_heartbeat_works_for_ingest() {
    let state = temp_state("prep_hub", Some("boot-secret"));
    let app = router(&state);
    let reader_cookie = reader_login(app.clone()).await;
    let (st, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/admin/prep/overview",
        json!({}),
        None,
        Some(&reader_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "{body}");

    // 制片端用 Ingest Key (不代表任何人) 发心跳
    let token = push_token(app.clone()).await;
    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/prep/heartbeat",
        json!({
            "node_id": "n1", "name": "本机 GPU", "platform": "windows_gpu",
            "status": "busy", "current_stage": "S4", "progress_pct": 42
        }),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["ack"], true);

    // 非法 platform 拒绝
    let (st, _, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/prep/heartbeat",
        json!({ "node_id": "n2", "name": "x", "platform": "toaster" }),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // 管理员能看到节点与流水字段
    let (_, _, headers) = call(
        app.clone(),
        Method::POST,
        "/api/auth/login",
        json!({ "token": "boot-secret" }),
        None,
        None,
    )
    .await;
    let admin_cookie = cookie_from(&headers);
    let (st, body, _) = call(
        app,
        Method::GET,
        "/api/v1/admin/prep/overview",
        json!({}),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["nodes"][0]["node_id"], "n1");
    assert_eq!(body["data"]["nodes"][0]["status"], "busy");
}
