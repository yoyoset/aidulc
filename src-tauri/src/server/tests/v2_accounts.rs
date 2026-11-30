//! server/tests/v2_accounts.rs —— 2.0 账户隔离 / 多端同步 / 书单过滤 (G1/G2/G5/G7/G8/G9)

use super::*;

/// 用户名 + 口令登录, 返回 (Cookie, Bearer Token)。
async fn login_password(app: Router, username: &str, password: &str) -> (String, String) {
    let (st, body, headers) = call(
        app,
        Method::POST,
        "/api/v1/auth/login",
        json!({ "username": username, "password": password }),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "登录失败: {body}");
    let token = body["data"]["token"].as_str().unwrap().to_string();
    (cookie_from(&headers), token)
}

#[tokio::test]
async fn bootstrap_reports_uninitialized_and_setup_runs_once() {
    let state = temp_state("v2_setup", Some("boot-secret"));
    // 模拟"刚部署、还没建管理员": 清掉摘要即可 (角色与历史数据都保留)。
    {
        let conn = state.db.conn.lock().unwrap();
        conn.execute("UPDATE users SET password_hash='' WHERE id='me'", [])
            .unwrap();
    }
    let app = router(&state);
    let (st, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/bootstrap",
        json!({}),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["data"]["initialized"], false);
    assert_eq!(body["data"]["users"][0]["username"], "admin");

    // 其它数据面在未初始化时一律拒绝, 并给出明确错误码
    let (st, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/catalog",
        json!({}),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(body["error_code"], "SETUP_REQUIRED");

    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/auth/setup",
        json!({ "username": "admin", "name": "爸爸", "password": "newpass123" }),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["user"]["role"], "admin");

    // 一旦存在管理员, 建管入口永久关闭
    let (st, body, _) = call(
        app,
        Method::POST,
        "/api/v1/auth/setup",
        json!({ "username": "admin2", "password": "another123" }),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(body["error_code"], "ALREADY_INITIALIZED");
}

#[tokio::test]
async fn sync_identity_comes_from_session_not_request_body() {
    let state = temp_state("v2_isolation", Some("boot-secret"));
    let app = router(&state);
    let (admin_cookie, _) = admin_login(app.clone()).await;

    // kid 离线攒了一个词, 并在请求体里伪造 user_id=me 想写到管理员名下
    let (_, kid_token) = login_password(app.clone(), "kid", "123456").await;
    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/sync",
        json!({
            "user_id": "me",
            "vocab": [{
                "word": "gutter", "lemma": "gutter", "lang": "en", "meaning": "排水沟",
                "updatedAt": 1000, "addedAt": 1, "reviews": 0
            }]
        }),
        Some(&kid_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["applied"]["vocab"], 1);

    let (_, kid_pull, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/sync?since=0",
        json!({}),
        Some(&kid_token),
        None,
    )
    .await;
    assert_eq!(kid_pull["data"]["vocab"].as_array().unwrap().len(), 1);
    assert_eq!(
        kid_pull["data"]["vocab"][0]["lang"], "en",
        "语种要随词汇一起下发 (多语种复习按轨道分组)"
    );

    let (_, admin_pull, _) = call(
        app,
        Method::GET,
        "/api/v1/sync?since=0",
        json!({}),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(
        admin_pull["data"]["vocab"].as_array().unwrap().len(),
        0,
        "伪造 user_id 不得写进别人账户"
    );
}

#[tokio::test]
async fn reading_progress_is_per_account_not_per_edition() {
    let state = temp_state("v2_progress", Some("boot-secret"));
    let pack = state.paths.data_dir.join("books/p1");
    insert_edition(&state, "p1", &pack);
    let app = router(&state);
    let (admin_cookie, _) = admin_login(app.clone()).await;
    let (_, kid_token) = login_password(app.clone(), "kid", "123456").await;

    // kid 打开并读到第 3 章
    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/v1/sync",
        json!({"reading":[{
            "book_key":"p1","chapter":3,"position_ms":1200,"position_updated_at":50,
            "bookmarks":{"3":[{"i":2,"at":50}]},"time_spent_ms":0
        }]}),
        Some(&kid_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");

    // 管理员点赞书单: 书的 last_opened_at 不应被 kid 的行为改变 (G1)
    let (_, admin_catalog, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/catalog",
        json!({}),
        None,
        Some(&admin_cookie),
    )
    .await;
    let card = admin_catalog["data"]["books"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "p1")
        .expect("管理员应看到这本书");
    assert_eq!(
        card["last_opened_at"], 0,
        "管理员没读过这本书, 不能因为 kid 读过就排到自己书架前面: {card}"
    );

    // kid 自己的书单则带着进度
    let (_, kid_catalog, _) = call(
        app,
        Method::GET,
        "/api/v1/catalog",
        json!({}),
        Some(&kid_token),
        None,
    )
    .await;
    let card = kid_catalog["data"]["books"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "p1")
        .unwrap();
    assert_eq!(card["reading_chapter"], 3);
    assert_eq!(card["last_opened_at"], 0, "只有翻页时间, 没有打开动作");
}

#[tokio::test]
async fn catalog_filters_by_account_languages_and_tags() {
    let state = temp_state("v2_catalog", Some("boot-secret"));
    let en = state.paths.data_dir.join("books/en1");
    let ja = state.paths.data_dir.join("books/ja1");
    insert_edition(&state, "en1", &en);
    insert_edition(&state, "ja1", &ja);
    {
        // ja1 声明日语 + "儿童" 标签
        let repo = crate::store::editions_repo::EditionsRepo::new(&state.db);
        let mut e = repo.get("ja1").unwrap();
        e.source_language = "ja".into();
        repo.upsert(&e).unwrap();
        repo.set_tags("ja1", &["儿童".to_string()]).unwrap();
    }
    let app = router(&state);
    let (admin_cookie, _) = admin_login(app.clone()).await;

    // 管理员只学英语 → 只看到 en1
    let (_, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/catalog",
        json!({}),
        None,
        Some(&admin_cookie),
    )
    .await;
    let ids: Vec<&str> = body["data"]["books"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["id"].as_str())
        .collect();
    assert_eq!(ids, vec!["en1"]);

    // 把 kid 设成学日语且只允许「儿童」标签 → 只看到 ja1
    let (st, body, _) = call(
        app.clone(),
        Method::PATCH,
        "/api/v1/admin/users/kid",
        json!({ "languages": ["ja"], "allowed_tags": ["儿童"] }),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let (_, kid_token) = login_password(app.clone(), "kid", "123456").await;
    let (_, body, _) = call(
        app,
        Method::GET,
        "/api/v1/catalog",
        json!({}),
        Some(&kid_token),
        None,
    )
    .await;
    let ids: Vec<&str> = body["data"]["books"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["id"].as_str())
        .collect();
    assert_eq!(ids, vec!["ja1"]);
}

#[tokio::test]
async fn hidden_book_is_404_on_every_reader_entry() {
    let state = temp_state("v2_hidden", Some("boot-secret"));
    let en = state.paths.data_dir.join("books/en1");
    let ja = state.paths.data_dir.join("books/ja1");
    std::fs::create_dir_all(ja.join("audio")).unwrap();
    std::fs::write(ja.join("audio/ch01.opus"), b"opus-bytes").unwrap();
    insert_edition(&state, "en1", &en);
    insert_edition(&state, "ja1", &ja);
    {
        let repo = crate::store::editions_repo::EditionsRepo::new(&state.db);
        let mut e = repo.get("ja1").unwrap();
        e.source_language = "ja".into();
        e.tags = vec!["儿童".into()];
        repo.upsert(&e).unwrap();
    }
    let app = router(&state);
    let (admin_cookie, _) = admin_login(app.clone()).await;
    // kid 只允许英语 —— ja1 对他"不存在"
    let (st, body, _) = call(
        app.clone(),
        Method::PATCH,
        "/api/v1/admin/users/kid",
        json!({ "languages": ["en"], "allowed_tags": [] }),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let (_, kid_token) = login_password(app.clone(), "kid", "123456").await;

    // 1) 书单只给可见书
    let (_, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/catalog",
        json!({}),
        Some(&kid_token),
        None,
    )
    .await;
    let ids: Vec<&str> = body["data"]["books"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["id"].as_str())
        .collect();
    assert_eq!(ids, vec!["en1"]);

    // 2) 知道 ID 也拿不到离线包 (404, 不是 403)
    let (st, _, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/books/ja1/bundle",
        json!({}),
        Some(&kid_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 3) 媒体/章节/打开同样拒绝
    let (st, _, _) = call(
        app.clone(),
        Method::GET,
        "/api/books/ja1/media/audio/ch01.opus",
        json!({}),
        Some(&kid_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    for (cmd, args) in [
        ("library_open", json!({ "id": "ja1" })),
        ("load_bookpack", json!({ "bookId": "ja1" })),
        (
            "load_bookpack_chapter",
            json!({ "bookId": "ja1", "chapterIndex": 0 }),
        ),
        (
            "read_image",
            json!({ "basePath": ja.to_string_lossy(), "file": "cover.png" }),
        ),
    ] {
        let (st, body, _) = call(
            app.clone(),
            Method::POST,
            &format!("/api/invoke/{cmd}"),
            args,
            Some(&kid_token),
            None,
        )
        .await;
        assert!(st.is_success(), "{cmd} HTTP {st}");
        assert_eq!(body["ok"], false, "{cmd} 必须拒绝隐藏书: {body}");
    }

    // 4) 推书密钥不能读媒体 (即使知道 ID)
    let push = super::push_token(app.clone()).await;
    let (st, _, _) = call(
        app,
        Method::GET,
        "/api/books/ja1/media/audio/ch01.opus",
        json!({}),
        Some(&push),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn visible_book_media_still_served_for_owner() {
    let state = temp_state("v2_media_ok", Some("boot-secret"));
    let pack = state.paths.data_dir.join("books/en2");
    std::fs::create_dir_all(pack.join("audio")).unwrap();
    std::fs::write(pack.join("audio/ch01.opus"), b"opus-bytes").unwrap();
    insert_edition(&state, "en2", &pack);
    let app = router(&state);
    let (_, kid_token) = login_password(app.clone(), "kid", "123456").await;
    let (st, _, _) = call(
        app,
        Method::GET,
        "/api/books/en2/media/audio/ch01.opus",
        json!({}),
        Some(&kid_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
}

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
async fn admin_api_is_admin_only_and_never_leaks_password_hash() {
    let state = temp_state("v2_admin", Some("boot-secret"));
    let app = router(&state);
    let (_, kid_token) = login_password(app.clone(), "kid", "123456").await;
    let (st, _, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/admin/users",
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
        "/api/v1/admin/users",
        json!({}),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let text = body.to_string();
    assert!(!text.contains("pbkdf2"), "成员列表不能带口令摘要");
    assert_eq!(body["data"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn ingest_key_can_read_manifest_but_no_personal_data() {
    let state = temp_state("v2_ingest", Some("boot-secret"));
    let pack = state.paths.data_dir.join("books/p1");
    insert_edition(&state, "p1", &pack);
    let app = router(&state);
    let token = push_token(app.clone()).await;

    let (st, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/v1/books/manifest",
        json!({}),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "推书密钥需要能查重 (G4): {body}");
    assert_eq!(body["data"][0]["id"], "p1");

    let (st, _, _) = call(
        app,
        Method::GET,
        "/api/v1/catalog",
        json!({}),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "推书密钥不能读书单");
}
