//! 推书 v1 集成测试 (Rev.2 §3.5)

use super::*;
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

fn make_push_zip(path: &std::path::Path, title: &str, chapters: usize) -> Vec<u8> {
    use std::io::Write;
    let f = std::fs::File::create(path).unwrap();
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default();
    z.start_file("bookpack.json", opt).unwrap();
    let chs: Vec<Value> = (0..chapters)
        .map(|_| json!({ "title": "chapter", "sentences": [] }))
        .collect();
    let bp = json!({ "schemaVersion": 1, "title": title, "chapters": chs });
    z.write_all(bp.to_string().as_bytes()).unwrap();
    z.start_file("audio/ch_000.opus", opt).unwrap();
    z.write_all(b"fake-opus").unwrap();
    z.finish().unwrap();
    std::fs::read(path).unwrap()
}

fn sha_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

async fn push_token(app: Router) -> String {
    let (admin_cookie, _) = admin_login(app.clone()).await;
    let (st, body, _) = call(
        app,
        Method::POST,
        "/api/invoke/api_pairing_create",
        json!({ "name": "备料台", "scope": "push" }),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    body["data"]["token"].as_str().unwrap().to_string()
}

async fn put_book_raw(app: Router, token: &str, origin: &str, bytes: &[u8]) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(Method::PUT)
        .uri(format!("/api/v1/books/{origin}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header("x-content-sha256", sha_hex(bytes))
        .header(header::CONTENT_TYPE, "application/zip")
        .body(Body::from(bytes.to_vec()))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    let status = resp.status();
    let body = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

#[tokio::test]
async fn push_is_idempotent_and_replaces_in_place() {
    let state = temp_state("push_book", Some("boot-secret"));
    let app = router(&state);
    let token = push_token(app.clone()).await;
    let root = state.paths.data_dir.join("tmp");
    std::fs::create_dir_all(&root).unwrap();
    let zip1 = make_push_zip(&root.join("p1.zip"), "Because of Winn-Dixie", 1);

    let (st, body) = put_book_raw(app.clone(), &token, "origin-book-1", &zip1).await;
    assert_eq!(st, StatusCode::CREATED, "{body}");
    let id = body["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(id, "push-origin-book-1");
    assert_eq!(body["data"]["replaced"], false);

    // 同一份内容: 零写入
    let (st, body) = put_book_raw(app.clone(), &token, "origin-book-1", &zip1).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["unchanged"], true);
    assert_eq!(body["data"]["id"], id);

    // 内容变了: 原地替换, id 不变, 章数变化 → layout_changed
    let zip2 = make_push_zip(&root.join("p2.zip"), "Because of Winn-Dixie v2", 3);
    let (st, body) = put_book_raw(app.clone(), &token, "origin-book-1", &zip2).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["replaced"], true);
    assert_eq!(body["data"]["layout_changed"], true);
    assert_eq!(body["data"]["id"], id, "替换必须保留服务端 edition id");

    let (_, list, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/books",
        json!({}),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(
        list["error"]["code"], "FORBIDDEN",
        "push 令牌不能读阅读数据: {list}"
    );

    let (_, reader_cookie) = issue_reader_pairing(app.clone()).await;
    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/books")
        .header(header::COOKIE, &reader_cookie)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 256 * 1024)
        .await
        .unwrap();
    let list: Value = serde_json::from_slice(&bytes).unwrap();
    let rows = list["data"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], id);
    assert_eq!(rows[0]["title"], "Because of Winn-Dixie v2");
    assert_eq!(rows[0]["chapter_count"], 3);
    let pack_dir = rows[0]["pack_dir"].as_str().unwrap().to_string();

    // 管理员删除
    let (admin_cookie, _) = admin_login(app.clone()).await;
    let req = Request::builder()
        .method(Method::DELETE)
        .uri(format!("/api/v1/books/{id}"))
        .header(header::COOKIE, &admin_cookie)
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        !std::path::Path::new(&pack_dir).exists(),
        "删除应移除当前书包目录: {pack_dir}"
    );
}
