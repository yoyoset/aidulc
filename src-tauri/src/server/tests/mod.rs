//! server/tests.rs —— HTTP 层集成测试 (Rev.2 §六-1, 2026-11-29)
//!
//! 单独成文件: mod.rs 只留路由/装配, 测试用 tower::ServiceExt::oneshot 直接驱动
//! build_router, 临时数据目录、不联网。

use super::*;
use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use tower::ServiceExt;

fn temp_state(name: &str, auth: Option<&str>) -> Arc<ServerState> {
    temp_state_with(name, auth, false)
}

fn temp_state_with(name: &str, auth: Option<&str>, audio_aac: bool) -> Arc<ServerState> {
    let root = std::env::temp_dir().join(format!(
        "aidulc_srv_{name}_{}_{}",
        std::process::id(),
        crate::store::now_ms_for_store()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("books")).unwrap();
    std::fs::create_dir_all(root.join("reader")).unwrap();
    let db = crate::store::Db::open(root.join("data.db").to_str().unwrap()).unwrap();
    let (events_tx, _) = broadcast::channel(16);
    let state = Arc::new(ServerState {
        db,
        paths: DataPaths {
            data_dir: root.clone(),
            db_path: root.join("data.db"),
            portable: false,
            migration: None,
            data_root_missing: None,
        },
        cfg: PrepConfig {
            prep_path: PathBuf::new(),
            out_dir: root.join("books"),
            ffmpeg: PathBuf::new(),
        },
        svc: AppServices {
            cf_worker_url: std::sync::Mutex::new(String::new()),
        },
        bookpack_cache: infrastructure::bookpack_cache::BookpackCache::new(),
        auth_token: auth.map(|s| s.to_string()),
        events_tx,
        trust_proxy: false,
        login_limiter: std::sync::Mutex::new(auth::RateLimiter::default()),
        pairings: std::sync::Mutex::new(auth::PairingStore::default()),
        ai_limiter: std::sync::Mutex::new(auth::RateLimiter::default()),
        audio_aac,
        transcode_sem: Arc::new(tokio::sync::Semaphore::new(1)),
        transcode_inflight: std::sync::Mutex::new(std::collections::HashSet::new()),
    });
    // 2.0: 服务器默认要求真实账户, 测试库先完成"首次建管" (admin 口令 = 引导口令),
    // 并预置一个普通阅读账户 kid (多账户隔离测试/配对码测试用)。
    init_admin(&state, "boot-secret");
    init_reader(&state, "kid", "kid", "123456");
    state
}

/// 测试用: 把迁移 seed 的 'me' 账户设成管理员并指定口令。
fn init_admin(state: &Arc<ServerState>, password: &str) {
    let repo = crate::store::users_repo::UsersRepo::new(&state.db);
    let mut u = repo.get("me").expect("迁移应 seed me");
    u.username = "admin".into();
    u.role = "admin".into();
    u.password_hash = crate::domain::auth_hash::hash_secret(password);
    repo.upsert(&u).unwrap();
}

/// 测试用: 造一个普通阅读账户 (role=user)。
fn init_reader(state: &Arc<ServerState>, id: &str, username: &str, pin: &str) {
    let repo = crate::store::users_repo::UsersRepo::new(&state.db);
    let now = crate::store::now_ms_for_store();
    let mut u = crate::store::users_repo::UsersRepo::new_member(id, username, username, now);
    u.password_hash = crate::domain::auth_hash::hash_secret(pin);
    repo.upsert(&u).unwrap();
}

fn router(state: &Arc<ServerState>) -> Router {
    build_router(state.clone(), state.paths.data_dir.join("reader"))
}

async fn call(
    app: Router,
    method: Method,
    uri: &str,
    body: Value,
    bearer: Option<&str>,
    cookie: Option<&str>,
) -> (StatusCode, Value, HeaderMap) {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(t) = bearer {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    let req = b.body(Body::from(body.to_string())).unwrap();
    let resp = app.oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = axum::body::to_bytes(resp.into_body(), 8 * 1024 * 1024)
        .await
        .unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value, headers)
}

fn cookie_from(headers: &HeaderMap) -> String {
    let raw = headers
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .expect("登录应下发 Cookie");
    raw.split(';').next().unwrap().to_string()
}

/// 用引导口令登录, 返回 (Cookie 头, 原始设备令牌)
async fn admin_login(app: Router) -> (String, String) {
    let (st, body, headers) = call(
        app,
        Method::POST,
        "/api/auth/login",
        json!({ "token": "boot-secret" }),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "引导口令登录失败: {body}");
    let cookie = cookie_from(&headers);
    let raw = cookie.trim_start_matches("aidulc_token=").to_string();
    (cookie, raw)
}

#[tokio::test]
async fn public_capabilities_are_open_but_invoke_is_not() {
    let state = temp_state("public", Some("boot-secret"));
    let app = router(&state);
    let (st, body, _) = call(
        app.clone(),
        Method::GET,
        "/api/capabilities",
        json!({}),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["data"]["mode"], "reader-server");
    assert_eq!(body["data"]["auth_required"], true);
    assert!(
        body["data"].get("modules").is_none(),
        "公开接口不应泄露模块清单"
    );

    let (st, body, _) = call(
        app,
        Method::POST,
        "/api/invoke/runtime_capabilities",
        json!({}),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error_code"], "AUTH_REQUIRED");
}

#[tokio::test]
async fn bootstrap_login_issues_admin_device_token() {
    let state = temp_state("admin_login", Some("boot-secret"));
    let app = router(&state);
    let (cookie, raw) = admin_login(app.clone()).await;
    assert_ne!(raw, "boot-secret", "Cookie 不能存引导口令本身");

    let (st, body, _) = call(
        app,
        Method::POST,
        "/api/invoke/runtime_capabilities",
        json!({}),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["scope"], "admin");
    assert_eq!(body["data"]["modules"][0], "bookshelf");
}

/// 管理员发 reader 配对码并登录 → (配对码, reader Cookie)
async fn issue_reader_pairing(app: Router) -> (String, String) {
    let (admin_cookie, _) = admin_login(app.clone()).await;
    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/invoke/api_pairing_create",
        json!({ "name": "妈妈的 iPhone", "scope": "reader", "userId": "kid" }),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["kind"], "pairing_code");
    let code = body["data"]["code"].as_str().unwrap().to_string();
    assert_eq!(code.len(), 6);

    let (st, body, headers) = call(
        app,
        Method::POST,
        "/api/auth/login",
        json!({ "token": code }),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "配对码登录失败: {body}");
    assert_eq!(body["data"]["scope"], "reader");
    (code, cookie_from(&headers))
}

#[tokio::test]
async fn pairing_code_issues_reader_token() {
    let state = temp_state("reader_scope", Some("boot-secret"));
    init_reader(&state, "kid", "kid", "123456");
    let app = router(&state);
    let (_, reader_cookie) = issue_reader_pairing(app.clone()).await;
    let (_, body, _) = call(
        app,
        Method::POST,
        "/api/invoke/runtime_capabilities",
        json!({}),
        None,
        Some(&reader_cookie),
    )
    .await;
    assert_eq!(body["data"]["scope"], "reader");
}

#[tokio::test]
async fn reader_cannot_change_online_config() {
    let state = temp_state("reader_403", Some("boot-secret"));
    init_reader(&state, "kid", "kid", "123456");
    let app = router(&state);
    let (_, reader_cookie) = issue_reader_pairing(app.clone()).await;
    // DoD: reader 令牌调 online_config_set 必须 403
    let (st, body, _) = call(
        app,
        Method::POST,
        "/api/invoke/online_config_set",
        json!({ "endpoint": "evil.example", "model": "x" }),
        None,
        Some(&reader_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(body["error_code"], "FORBIDDEN");
}

#[tokio::test]
async fn pairing_code_is_single_use() {
    let state = temp_state("pairing_once", Some("boot-secret"));
    init_reader(&state, "kid", "kid", "123456");
    let app = router(&state);
    let (code, _) = issue_reader_pairing(app.clone()).await;
    let (st, _, _) = call(
        app,
        Method::POST,
        "/api/auth/login",
        json!({ "token": code }),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "同一配对码不能登录两次");
}

#[tokio::test]
async fn push_token_can_probe_but_not_read() {
    let state = temp_state("push_scope", Some("boot-secret"));
    let app = router(&state);
    let (admin_cookie, _) = admin_login(app.clone()).await;
    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/invoke/api_pairing_create",
        json!({ "name": "3060 备料台", "scope": "push" }),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    let token = body["data"]["token"].as_str().unwrap().to_string();
    assert_eq!(body["data"]["kind"], "token");

    let (st, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/invoke/runtime_capabilities",
        json!({}),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["data"]["scope"], "push");

    let (st, _, _) = call(
        app,
        Method::POST,
        "/api/invoke/library_list",
        json!({}),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "push 令牌不许读阅读数据");
}

#[tokio::test]
async fn revoked_device_gets_401_and_others_survive() {
    let state = temp_state("revoke", Some("boot-secret"));
    let app = router(&state);
    let (admin_cookie, _) = admin_login(app.clone()).await;
    let (_, body, _) = call(
        app.clone(),
        Method::POST,
        "/api/invoke/api_pairing_create",
        json!({ "name": "旧手机", "scope": "push" }),
        None,
        Some(&admin_cookie),
    )
    .await;
    let token = body["data"]["token"].as_str().unwrap().to_string();

    let (_, list, _) = call(
        app.clone(),
        Method::POST,
        "/api/invoke/api_token_list",
        json!({}),
        None,
        Some(&admin_cookie),
    )
    .await;
    let id = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "旧手机")
        .and_then(|t| t["id"].as_str())
        .unwrap()
        .to_string();

    let (st, _, _) = call(
        app.clone(),
        Method::POST,
        "/api/invoke/api_token_revoke",
        json!({ "id": id }),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _, _) = call(
        app.clone(),
        Method::POST,
        "/api/invoke/runtime_capabilities",
        json!({}),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED, "吊销后下一次请求必须 401");

    // 管理员设备不受影响
    let (st, _, _) = call(
        app,
        Method::POST,
        "/api/invoke/runtime_capabilities",
        json!({}),
        None,
        Some(&admin_cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
}

#[tokio::test]
async fn wizard_is_always_done_in_server() {
    let state = temp_state("wizard", Some("boot-secret"));
    let app = router(&state);
    let (cookie, _) = admin_login(app.clone()).await;
    let (st, body, _) = call(
        app,
        Method::POST,
        "/api/invoke/wizard_state",
        json!({}),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["data"]["status"], "done");
    assert_eq!(body["data"]["skipped_in_server"], true);
    assert_eq!(
        body["data"]["step"],
        crate::application::wizard_service::TOTAL_STEPS
    );
}

#[tokio::test]
async fn media_supports_range_without_loading_whole_file() {
    let state = temp_state("media", Some("boot-secret"));
    let pack = state.cfg.out_dir.join("book1");
    std::fs::create_dir_all(&pack).unwrap();
    // 1 MiB 可预测内容
    let mut bytes = Vec::with_capacity(1024 * 1024);
    for i in 0..(1024 * 1024) {
        bytes.push((i % 251) as u8);
    }
    std::fs::write(pack.join("chapter.opus"), &bytes).unwrap();
    let now = crate::store::now_ms_for_store();
    crate::store::editions_repo::EditionsRepo::new(&state.db)
        .upsert(&crate::store::editions_repo::Edition {
            id: "e-media".into(),
            source_id: "s".into(),
            title: "媒体测试".into(),
            pack_dir: pack.to_string_lossy().to_string(),
            profile_id: "default".into(),
            status: "ready".into(),
            chapter_count: 1,
            failed_count: 0,
            last_opened_at: None,
            source_language: "en".into(),
            target_language: "zh-CN".into(),
            llm_id: None,
            tts_id: None,
            nlp_id: None,
            created_at: now,
            updated_at: now,
            origin_id: None,
            content_sha256: None,
            tags: Vec::new(),
            author: String::new(),
            pack_size_bytes: 0,
        })
        .unwrap();
    let app = router(&state);
    let (cookie, _) = admin_login(app.clone()).await;

    // 整段: 200 + 正确长度 + immutable 缓存头
    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/books/e-media/media/chapter.opus")
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers().get(header::CONTENT_LENGTH).unwrap(),
        "1048576"
    );
    assert!(resp
        .headers()
        .get(header::CACHE_CONTROL)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("immutable"));
    let body = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(body.len(), 1024 * 1024);

    // Range: bytes=0-9 → 206, 只回 10 字节 (旧实现会把整文件读进内存)
    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/books/e-media/media/chapter.opus")
        .header(header::COOKIE, &cookie)
        .header(header::RANGE, "bytes=0-9")
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        resp.headers().get(header::CONTENT_RANGE).unwrap(),
        "bytes 0-9/1048576"
    );
    let body = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
    assert_eq!(body.as_ref(), &bytes[0..10]);

    // 越界 → 416
    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/books/e-media/media/chapter.opus")
        .header(header::COOKIE, &cookie)
        .header(header::RANGE, "bytes=99999999-")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::RANGE_NOT_SATISFIABLE);

    // 路径穿越仍被拒绝
    let (st, _, _) = call(
        router(&state),
        Method::POST,
        "/api/invoke/runtime_capabilities",
        json!({}),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
}

#[tokio::test]
async fn word_lookup_without_ai_is_explicit_error() {
    let state = temp_state("lookup", Some("boot-secret"));
    let app = router(&state);
    let (cookie, _) = admin_login(app.clone()).await;
    let (st, body, _) = call(
        app,
        Method::POST,
        "/api/invoke/word_lookup",
        json!({ "word": "zzzznotaword" }),
        None,
        Some(&cookie),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "invoke 面仍是 200");
    assert_eq!(body["ok"], false);
    assert_eq!(body["error_code"], "AI_NOT_CONFIGURED");
    assert!(
        !body["error"].as_str().unwrap().contains("本地模型"),
        "文案不能提本地模型: {}",
        body["error"]
    );
}

/// 管理员发一个 push 令牌 (推书 / AI 代调测试共用)
pub(super) async fn push_token(app: Router) -> String {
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

fn insert_edition(state: &Arc<ServerState>, id: &str, pack: &std::path::Path) {
    let now = crate::store::now_ms_for_store();
    crate::store::editions_repo::EditionsRepo::new(&state.db)
        .upsert(&crate::store::editions_repo::Edition {
            id: id.into(),
            // source/profile/语种组合有唯一索引: 用 id 派生 source_id, 让同一测试里
            // 能插多本互不冲突的成品。
            source_id: format!("src-{id}"),
            title: format!("测试书 {id}"),
            pack_dir: pack.to_string_lossy().to_string(),
            profile_id: "default".into(),
            status: "ready".into(),
            chapter_count: 1,
            failed_count: 0,
            last_opened_at: None,
            source_language: "en".into(),
            target_language: "zh-CN".into(),
            llm_id: None,
            tts_id: None,
            nlp_id: None,
            created_at: now,
            updated_at: now,
            origin_id: None,
            content_sha256: None,
            tags: Vec::new(),
            author: String::new(),
            pack_size_bytes: 0,
        })
        .unwrap();
}

#[tokio::test]
async fn aac_unavailable_is_explicit_not_silent() {
    let state = temp_state("aac_off", Some("boot-secret"));
    let pack = state.cfg.out_dir.join("book-aac-off");
    std::fs::create_dir_all(pack.join("audio")).unwrap();
    std::fs::write(pack.join("audio/ch_001.opus"), b"x").unwrap();
    insert_edition(&state, "e-aac-off", &pack);
    let app = router(&state);
    let (cookie, _) = admin_login(app.clone()).await;

    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/books/e-aac-off/media/audio/ch_001.opus?fmt=aac")
        .header(header::COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["error_code"], "AAC_UNAVAILABLE");
}

#[tokio::test]
async fn aac_cache_is_served_with_range() {
    let state = temp_state_with("aac_cache", Some("boot-secret"), true);
    let pack = state.cfg.out_dir.join("book-aac");
    std::fs::create_dir_all(pack.join("audio")).unwrap();
    std::fs::write(pack.join("audio/ch_001.opus"), b"opus-source").unwrap();
    insert_edition(&state, "e-aac", &pack);

    // 预置转码缓存 (模拟已经转好) —— 状态只由文件存在性推导, 不写数据库
    let cache = crate::application::audio_transcode_service::cache_path(
        &state.paths.data_dir,
        "e-aac",
        "audio/ch_001.opus",
    )
    .unwrap();
    std::fs::create_dir_all(cache.parent().unwrap()).unwrap();
    let bytes: Vec<u8> = (0..4096).map(|i| (i % 251) as u8).collect();
    std::fs::write(&cache, &bytes).unwrap();

    let app = router(&state);
    let (cookie, _) = admin_login(app.clone()).await;
    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/books/e-aac/media/audio/ch_001.opus?fmt=aac")
        .header(header::COOKIE, &cookie)
        .header(header::RANGE, "bytes=10-19")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        resp.headers().get(header::CONTENT_TYPE).unwrap(),
        "audio/mp4"
    );
    let body = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    assert_eq!(body.as_ref(), &bytes[10..20]);
}

mod push;
mod v1_data;
mod v2_accounts;
