//! server/auth_http.rs —— 账户会话的 HTTP 表面 (登录 / 建管 / 我的资料)
//!
//! 与 `auth.rs` 的分工: auth.rs 管"身份是什么、如何校验、中间件怎么注入" (纯逻辑 +
//! 会话存储), 本文件只做请求体解析、Cookie 下发与状态码映射。拆开是为了单文件守
//! 600 行门禁, 不是新的抽象层。

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde::Deserialize;
use std::sync::Arc;

use super::auth::{
    constant_time_eq, device_session, hash_token, request_token, set_cookie_headers, unauthorized,
    ClientKey, Principal, MIN_PASSWORD_LEN,
};
use super::ServerState;
use crate::domain::auth_hash;
use crate::store::sessions_repo::SessionsRepo;
use crate::store::users_repo::{User, UsersRepo, DEFAULT_USER_ID, ROLE_ADMIN};

/* ---------- 首台初始化 / 登录 / 登出 / 我的资料 ---------- */

pub fn public_bootstrap(state: &ServerState) -> serde_json::Value {
    let users = UsersRepo::new(&state.db);
    serde_json::json!({
        "initialized": users.initialized(),
        "users": users.public_list(),
        "server_version": env!("CARGO_PKG_VERSION"),
        "auth_required": true,
    })
}

async fn handle_bootstrap(State(state): State<Arc<ServerState>>) -> impl IntoResponse {
    Json(serde_json::json!({ "ok": true, "data": public_bootstrap(&state) }))
}

#[derive(Deserialize)]
pub struct SetupPayload {
    pub username: String,
    #[serde(default)]
    pub name: String,
    pub password: String,
}

async fn handle_setup(
    State(state): State<Arc<ServerState>>,
    headers: HeaderMap,
    Json(p): Json<SetupPayload>,
) -> Response {
    let users = UsersRepo::new(&state.db);
    if users.initialized() {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "ok": false,
                "error": "服务器已初始化, 首次建管入口已永久关闭",
                "error_code": "ALREADY_INITIALIZED",
            })),
        )
            .into_response();
    }
    let username = p.username.trim();
    if username.is_empty() || p.password.chars().count() < MIN_PASSWORD_LEN {
        return bad_request(&format!("用户名不能为空, 口令至少 {MIN_PASSWORD_LEN} 位"));
    }
    if let Some(existing) = users.find_by_username(username) {
        if existing.id != DEFAULT_USER_ID {
            return bad_request("该用户名已被占用");
        }
    }
    let now = crate::store::now_ms_for_store();
    let mut u = users
        .first_admin()
        .or_else(|| users.get(DEFAULT_USER_ID))
        .unwrap_or_else(|| UsersRepo::new_member(DEFAULT_USER_ID, username, username, now));
    u.username = username.to_string();
    if !p.name.trim().is_empty() {
        u.name = p.name.trim().to_string();
    } else if u.name.trim().is_empty() {
        u.name = username.to_string();
    }
    u.role = ROLE_ADMIN.to_string();
    u.password_hash = auth_hash::hash_secret(&p.password);
    u.updated_at = now;
    if let Err(e) = users.upsert(&u) {
        return internal(&e);
    }
    match device_session(&state, &u, "管理员设备") {
        Ok(raw) => {
            let cookie = set_cookie_headers(&headers, Some(&raw));
            (
                StatusCode::OK,
                cookie,
                Json(serde_json::json!({
                    "ok": true, "data": { "token": raw, "user": public_user(&u) }
                })),
            )
                .into_response()
        }
        Err(e) => internal(&e),
    }
}

fn public_user(u: &User) -> serde_json::Value {
    serde_json::json!({
        "id": u.id,
        "username": u.username,
        "name": u.name,
        "role": u.role,
        "languages": u.languages,
        "target_lang": u.target_lang,
        "allowed_tags": u.allowed_tags,
        "pin_less": u.pin_less && !u.password_hash.is_empty(),
    })
}

#[derive(Deserialize)]
pub struct LoginPayload {
    /// 新客户端: 用户名 + 口令/PIN
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    /// 旧客户端/引导口令: 直接给口令或 6 位配对码
    #[serde(default)]
    pub token: String,
}

pub async fn handle_login(
    State(state): State<Arc<ServerState>>,
    headers: HeaderMap,
    client: Option<Extension<ClientKey>>,
    Json(payload): Json<LoginPayload>,
) -> Response {
    let key = client.map(|c| c.0 .0).unwrap_or_else(|| "local".into());
    let now = crate::store::now_ms_for_store();
    {
        let mut limiter = state
            .login_limiter
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !limiter.check(&key, now) {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(serde_json::json!({
                    "ok": false,
                    "error": "尝试次数过多, 请 10 分钟后再试",
                    "error_code": "RATE_LIMITED",
                })),
            )
                .into_response();
        }
    }

    let users = UsersRepo::new(&state.db);
    if !users.initialized() {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "ok": false, "error": "服务器尚未初始化", "error_code": "SETUP_REQUIRED",
            })),
        )
            .into_response();
    }

    let provided = if payload.token.trim().is_empty() {
        payload.password.trim().to_string()
    } else {
        payload.token.trim().to_string()
    };

    // ① 引导口令 (env) → 首个管理员
    if let Some(bootstrap) = state.auth_token.as_deref() {
        if !bootstrap.is_empty() && constant_time_eq(provided.as_bytes(), bootstrap.as_bytes()) {
            if let Some(admin) = users.first_admin() {
                return finish_login(&state, &headers, &key, &admin, "引导口令登录");
            }
        }
    }

    // ② 一次性配对码 (管理员在后台为某成员生成) —— 免去在电视/手机上敲长口令
    if provided.len() == 6 && provided.chars().all(|c| c.is_ascii_digit()) {
        let pairing = state
            .pairings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take(&provided, now);
        if let Some(p) = pairing {
            if let Some(user) = users.get(&p.user_id) {
                return finish_login(&state, &headers, &key, &user, &p.name);
            }
        }
    }

    // ③ 用户名 + 口令/PIN
    let username = payload.username.trim();
    if username.is_empty() {
        return login_failed(&state, &key, now);
    }
    let Some(user) = users.find_by_username(username) else {
        return login_failed(&state, &key, now);
    };
    let ok = if user.password_hash.is_empty() {
        false
    } else if provided.is_empty() {
        // 免 PIN 幼儿号: 点头像即进 (管理员显式开启)
        user.pin_less
    } else {
        auth_hash::verify_secret(&provided, &user.password_hash)
    };
    if !ok {
        return login_failed(&state, &key, now);
    }
    finish_login(&state, &headers, &key, &user, "网页登录")
}

fn finish_login(
    state: &ServerState,
    headers: &HeaderMap,
    key: &str,
    user: &User,
    label: &str,
) -> Response {
    state
        .login_limiter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .succeed(key);
    match device_session(state, user, label) {
        Ok(raw) => {
            let cookie = set_cookie_headers(headers, Some(&raw));
            (
                StatusCode::OK,
                cookie,
                Json(serde_json::json!({
                    "ok": true,
                    "data": {
                        "token": raw,
                        "scope": if user.role == ROLE_ADMIN { "admin" } else { "reader" },
                        "user": public_user(user),
                    }
                })),
            )
                .into_response()
        }
        Err(e) => internal(&e),
    }
}

fn login_failed(state: &ServerState, key: &str, now: i64) -> Response {
    state
        .login_limiter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .fail(key, now);
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({
            "ok": false,
            "error": "用户名或口令不正确",
            "error_code": "AUTH_REQUIRED",
        })),
    )
        .into_response()
}

pub async fn handle_logout(State(state): State<Arc<ServerState>>, headers: HeaderMap) -> Response {
    if let Some(raw) = request_token(&headers) {
        let repo = SessionsRepo::new(&state.db);
        if let Some(s) = repo.find_active_by_hash(&hash_token(&raw)) {
            let _ = repo.revoke(&s.id, crate::store::now_ms_for_store());
        }
    }
    let cookie = set_cookie_headers(&headers, None);
    (
        StatusCode::OK,
        cookie,
        Json(serde_json::json!({ "ok": true })),
    )
        .into_response()
}

async fn handle_me(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
) -> Response {
    let Some(id) = p.user_id.as_deref() else {
        return unauthorized("推书密钥不代表任何账户");
    };
    match UsersRepo::new(&state.db).get(id) {
        Some(u) => Json(serde_json::json!({
            "ok": true,
            "data": { "user": public_user(&u), "scope": p.scope.as_str() }
        }))
        .into_response(),
        None => unauthorized("账户不存在"),
    }
}

#[derive(Deserialize)]
pub struct MePatch {
    pub name: Option<String>,
    pub languages: Option<Vec<String>>,
    pub target_lang: Option<String>,
    /// 改自己的口令/PIN (= 同时设 current 口令)
    pub password: Option<String>,
}

async fn handle_me_patch(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(patch): Json<MePatch>,
) -> Response {
    let Some(id) = p.user_id.as_deref() else {
        return unauthorized("推书密钥不代表任何账户");
    };
    let repo = UsersRepo::new(&state.db);
    let Some(mut u) = repo.get(id) else {
        return unauthorized("账户不存在");
    };
    if let Some(name) = patch.name.map(|s| s.trim().to_string()) {
        if name.is_empty() {
            return bad_request("昵称不能为空");
        }
        u.name = name;
    }
    if let Some(langs) = patch.languages {
        let list: Vec<String> = langs
            .into_iter()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if !list.is_empty() {
            u.languages = list;
        }
    }
    if let Some(t) = patch.target_lang.map(|s| s.trim().to_string()) {
        if !t.is_empty() {
            u.target_lang = t;
        }
    }
    if let Some(pw) = patch.password {
        if !pw.trim().is_empty() {
            if pw.chars().count() < MIN_PASSWORD_LEN {
                return bad_request(&format!("口令至少 {MIN_PASSWORD_LEN} 位"));
            }
            u.password_hash = auth_hash::hash_secret(pw.trim());
        }
    }
    u.updated_at = crate::store::now_ms_for_store();
    if let Err(e) = repo.upsert(&u) {
        return internal(&e);
    }
    Json(serde_json::json!({ "ok": true, "data": public_user(&u) })).into_response()
}

fn bad_request(msg: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({ "ok": false, "error": msg })),
    )
        .into_response()
}

fn internal(msg: &str) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "ok": false, "error": msg })),
    )
        .into_response()
}

/// 服务器启动时把账户/会话相关路由挂上 (由 server/mod.rs 调用)。
pub fn router() -> axum::Router<Arc<ServerState>> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/v1/bootstrap", get(handle_bootstrap))
        .route("/api/v1/auth/setup", post(handle_setup))
        .route("/api/v1/auth/login", post(handle_login))
        .route("/api/v1/auth/logout", post(handle_logout))
        .route("/api/auth/login", post(handle_login))
        .route("/api/auth/logout", post(handle_logout))
        .route("/api/v1/me", get(handle_me).patch(handle_me_patch))
}
