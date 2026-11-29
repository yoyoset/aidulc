//! `/api/v1` 阅读/生词/查词/代调 AI 集成测试 (Rev.2 Phase 4)

use super::*;
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

#[tokio::test]
async fn v1_reading_and_vocab_roundtrip() {
    let state = temp_state("v1_data", Some("boot-secret"));
    let app = router(&state);
    let (_, reader_cookie) = issue_reader_pairing(app.clone()).await;

    let (st, body, _) = call(
        app.clone(),
        Method::PUT,
        "/api/v1/reading/e1",
        json!({ "chapter": 2, "position_ms": 1234, "time_spent_ms": 5000 }),
        None,
        Some(&reader_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");

    let (st, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/reading/e1",
        json!({}),
        None,
        Some(&reader_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["chapter"], 2);
    assert_eq!(body["data"]["book_key"], "e1");
    assert_eq!(body["data"]["position_ms"], 1234);

    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/vocab",
        json!({ "word": "reticent", "profile_id": "default", "context": "He was reticent." }),
        None,
        Some(&reader_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");

    let (st, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/vocab?profile_id=default",
        json!({}),
        None,
        Some(&reader_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let words: Vec<&str> = body["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v["lemma"].as_str())
        .collect();
    assert!(words.contains(&"reticent"), "词表应含新词: {words:?}");
}

#[tokio::test]
async fn v1_dict_lookup_without_ai_is_503() {
    let state = temp_state("v1_dict", Some("boot-secret"));
    let app = router(&state);
    let (_, reader_cookie) = issue_reader_pairing(app.clone()).await;
    let (st, body, _) = call(
        app,
        Method::POST,
        "/api/v1/dict/lookup",
        json!({ "word": "zzzznotaword" }),
        None,
        Some(&reader_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "AI_NOT_CONFIGURED");
}

#[tokio::test]
async fn v1_ai_chat_scope_and_permission() {
    let state = temp_state("v1_ai", Some("boot-secret"));
    let app = router(&state);
    let (_, reader_cookie) = issue_reader_pairing(app.clone()).await;
    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/ai/chat",
        json!({ "messages": [{ "role": "user", "content": "hi" }] }),
        None,
        Some(&reader_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "reader 不能代调 AI: {body}");

    // push 令牌作用域够, 但默认未开启「整本在线外发」→ 403 而不是偷偷花钱
    let token = push_token(app.clone()).await;
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/ai/chat")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "messages": [{ "role": "user", "content": "hi" }] }).to_string(),
        ))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let v: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["error"]["code"], "FORBIDDEN");
    assert!(v["error"]["message"]
        .as_str()
        .unwrap()
        .contains("整本在线外发"));
}

#[tokio::test]
async fn push_token_cannot_touch_reading_data() {
    let state = temp_state("v1_push_read", Some("boot-secret"));
    let app = router(&state);
    let token = push_token(app.clone()).await;
    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/reading/e1")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
}
