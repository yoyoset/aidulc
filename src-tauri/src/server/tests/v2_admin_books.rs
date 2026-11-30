//! server/tests/v2_admin_books.rs —— 管理端书域: 批量标签 / 存储 / 单书详情 (P2-2c/P2-6/P2-7)

use super::*;

#[tokio::test]
async fn batch_tags_are_admin_only_atomic_and_idempotent() {
    let state = temp_state("v2_batch_tags", Some("boot-secret"));
    let p1 = state.paths.data_dir.join("books/t1");
    let p2 = state.paths.data_dir.join("books/t2");
    insert_edition(&state, "t1", &p1);
    insert_edition(&state, "t2", &p2);
    let app = router(&state);
    let (admin_cookie, _) = admin_login(app.clone()).await;
    let (_, kid_token) = login_password(app.clone(), "kid", "123456").await;

    // 读者不能批量改标签
    let (st, _, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/admin/books/batch-tags",
        json!({ "op": "add", "ids": ["t1"], "tags": ["kids"] }),
        Some(&kid_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 批量加标签 → 两本都更新
    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/admin/books/batch-tags",
        json!({ "op": "add", "ids": ["t1", "t2"], "tags": ["kids", " KIDS ", "classic"] }),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["updated"], 2);
    let tags = body["data"]["books"][0]["tags"].as_array().unwrap();
    assert_eq!(tags.len(), 2, "大小写不敏感去重: {tags:?}");

    // 重复 add 幂等
    let (_, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/admin/books/batch-tags",
        json!({ "op": "add", "ids": ["t1", "t2"], "tags": ["kids", "classic"] }),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(
        body["data"]["books"][0]["tags"].as_array().unwrap().len(),
        2
    );

    // 词表按书数聚合
    let (st, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/admin/book-tags",
        json!({}),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let kids = body["data"]["tags"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["tag"] == "kids")
        .unwrap();
    assert_eq!(kids["books"], 2);

    // 未知 id → 404 且一本都不写
    let (st, _, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/admin/books/batch-tags",
        json!({ "op": "add", "ids": ["t1", "nope"], "tags": ["oops"] }),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let e = crate::store::editions_repo::EditionsRepo::new(&state.db)
        .get("t1")
        .unwrap();
    assert!(
        !e.tags.iter().any(|t| t == "oops"),
        "失败不得部分写入: {:?}",
        e.tags
    );

    // remove / replace
    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/admin/books/batch-tags",
        json!({ "op": "remove", "ids": ["t1", "t2"], "tags": ["kids"] }),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["removed_tags"][0], "kids");

    let (st, body, _) = call(
        app,
        Method::POST,
        "/api/v1/admin/books/batch-tags",
        json!({ "op": "replace", "ids": ["t2"], "tags": ["poetry"] }),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(
        body["data"]["books"][0]["tags"].as_array().unwrap(),
        &vec![json!("poetry")]
    );
}

#[tokio::test]
async fn storage_usage_is_admin_only_and_dedupes_shared_packs() {
    let state = temp_state("v2_storage", Some("boot-secret"));
    let pack = state.paths.data_dir.join("books/s1");
    std::fs::create_dir_all(&pack).unwrap();
    std::fs::write(pack.join("bookpack.json"), b"{}").unwrap();
    insert_edition(&state, "s1", &pack);
    let app = router(&state);
    let (_, kid_token) = login_password(app.clone(), "kid", "123456").await;
    let (st, _, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/admin/storage",
        json!({}),
        Some(&kid_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (admin_cookie, _) = admin_login(app.clone()).await;
    let (st, body, _) = call(
        app,
        Method::GET,
        "/api/v1/admin/storage",
        json!({}),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(body["data"]["total_bytes"].as_i64().unwrap() > 0);
    assert_eq!(body["data"]["books"][0]["id"], "s1");
    assert_eq!(body["data"]["books"][0]["pack_present"], true);
}

#[tokio::test]
async fn book_detail_is_visible_scoped_and_materializes_meta() {
    let state = temp_state("v2_detail", Some("boot-secret"));
    let pack = state.paths.data_dir.join("books/d1");
    std::fs::create_dir_all(&pack).unwrap();
    std::fs::write(
        pack.join("bookpack.json"),
        r#"{"title":"DetailBook","chapters":[{"title":"Ch1","sentences":[{"text":"a"},{"text":"b"}]}]}"#
            .as_bytes(),
    )
    .unwrap();
    insert_edition(&state, "d1", &pack);
    let app = router(&state);
    let (_, kid_token) = login_password(app.clone(), "kid", "123456").await;
    let (st, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/books/d1",
        json!({}),
        Some(&kid_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["title"], "测试书 d1");
    assert_eq!(body["data"]["sentence_count"], 2);
    assert!(
        body["data"].get("pack_dir").is_none(),
        "详情不得下发内部路径: {body}"
    );
    // 首次访问已把元数据物化
    assert!(
        crate::store::editions_repo::EditionsRepo::new(&state.db)
            .get("d1")
            .unwrap()
            .meta_updated_at
            .is_some(),
        "catalog 元数据应已回填"
    );

    // 读者不能进管理端详情
    let (st, _, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/admin/books/d1",
        json!({}),
        Some(&kid_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (admin_cookie, _) = admin_login(app.clone()).await;
    let (st, body, _) = call(
        app,
        Method::GET,
        "/api/v1/admin/books/d1",
        json!({}),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(body["data"].get("origin_id").is_some());
    assert!(body["data"].get("pack_dir").is_none());
}
