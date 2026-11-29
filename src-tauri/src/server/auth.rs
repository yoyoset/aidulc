//! server/auth.rs —— 账户会话 / 登录 / 首次建管 / Ingest Key (Aidulc 2.0, v41)
//!
//! 与 1.x 设备令牌模型的差别 (G2 的根治):
//! - 请求里的 `userId` **一律不可信**。服务端从会话表 (`sessions.user_id`) 推出"我是谁",
//!   再把它注入命令上下文。客户端篡改/漏传参数都影响不到别人。
//! - `AIDULC_AUTH_TOKEN` 仍然有效, 但降级为**引导口令**: 用它登录会映射到首个管理员账户,
//!   用于容器初始化/忘记口令时的应急入口 (`aidulc-server reset-admin` 是另一条路)。
//! - 制片台/Colab 的 Ingest Key 是 `kind='ingest'` 会话 (user_id 为空): 只代表"可以推书",
//!   永远拿不到任何个人数据。
//!
//! 公开路径 (不需要登录): /api/health /api/capabilities /api/v1/bootstrap
//! /api/v1/auth/setup /api/v1/auth/login /api/auth/* (旧别名) 以及全部静态资源。

use axum::{
    extract::{ConnectInfo, Extension, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use super::acl::Scope;
use super::ServerState;
use crate::domain::auth_hash;
use crate::store::sessions_repo::{Session, SessionsRepo, KIND_DEVICE, KIND_INGEST};
use crate::store::users_repo::{User, UsersRepo, DEFAULT_USER_ID, ROLE_ADMIN};

const COOKIE_NAME: &str = "aidulc_token";
const COOKIE_MAX_AGE: i64 = 60 * 60 * 24 * 30;
pub const LOGIN_WINDOW_MS: i64 = 10 * 60 * 1000;
pub const LOGIN_MAX_ATTEMPTS: i64 = 10;
pub const PAIRING_TTL_MS: i64 = 10 * 60 * 1000;
const MIN_PASSWORD_LEN: usize = 6;

/// 鉴权后注入请求的调用者身份。**唯一可信的用户身份来源**。
#[derive(Debug, Clone)]
pub struct Principal {
    /// 会话 id; 引导口令/未开鉴权时为 None。
    pub token_id: Option<String>,
    /// 真实账户 id。Ingest Key 与"尚未建管"时为空 —— 此时任何个人接口一律拒绝。
    pub user_id: Option<String>,
    /// 'admin' | 'user' | 'ingest'
    pub role: String,
    /// 设备能力 (沿用 server/acl.rs 的静态表)。
    pub scope: Scope,
    pub label: String,
}

impl Principal {
    pub fn admin_bootstrap(user_id: Option<String>) -> Self {
        Self {
            token_id: None,
            user_id,
            role: ROLE_ADMIN.to_string(),
            scope: Scope::Admin,
            label: "bootstrap".into(),
        }
    }

    pub fn is_admin(&self) -> bool {
        self.role == ROLE_ADMIN
    }

    /// 个人数据接口用: 取不到用户身份就明确拒绝 (不会静默落到 "me")。
    pub fn require_user(&self) -> Result<&str, String> {
        match self.user_id.as_deref() {
            Some(id) if !id.is_empty() => Ok(id),
            _ => Err("当前凭证不代表任何账户 (推书密钥不能读写个人数据)".to_string()),
        }
    }
}

/// 命令上下文 —— 由会话推出, 不再从请求参数读 userId。
#[derive(Debug, Clone)]
pub struct Ctx {
    pub user_id: String,
    /// 当前查词/生词语种 (来自请求 `lang`, 必须在该账户 languages 内; 缺省取第一门)。
    pub lang: String,
    pub target_lang: String,
}

impl Ctx {
    pub fn for_principal(state: &ServerState, p: &Principal, args: &serde_json::Value) -> Ctx {
        let user = p
            .user_id
            .as_deref()
            .and_then(|id| UsersRepo::new(&state.db).get(id));
        let (langs, target) = match &user {
            Some(u) if !u.languages.is_empty() => (u.languages.clone(), u.target_lang.clone()),
            _ => (vec!["en".to_string()], "zh-CN".to_string()),
        };
        let asked = args
            .get("lang")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        let lang = asked
            .filter(|l| langs.iter().any(|x| x.eq_ignore_ascii_case(l)))
            .unwrap_or_else(|| langs[0].clone());
        Ctx {
            user_id: p.user_id.clone().unwrap_or_default(),
            lang,
            target_lang: target,
        }
    }
}

/// 中间件算出的来源标识, 供登录限流使用 (登录发生在鉴权之前)。
#[derive(Debug, Clone)]
pub struct ClientKey(pub String);

#[derive(Debug, Default)]
pub struct RateLimiter {
    // key → (窗口起点 ms, 次数)
    attempts: HashMap<String, (i64, i64)>,
}

impl RateLimiter {
    pub fn check(&mut self, key: &str, now: i64) -> bool {
        let entry = self.attempts.entry(key.to_string()).or_insert((now, 0));
        if now - entry.0 > LOGIN_WINDOW_MS {
            *entry = (now, 0);
        }
        entry.1 < LOGIN_MAX_ATTEMPTS
    }

    pub fn fail(&mut self, key: &str, now: i64) {
        let entry = self.attempts.entry(key.to_string()).or_insert((now, 0));
        if now - entry.0 > LOGIN_WINDOW_MS {
            *entry = (now, 0);
        }
        entry.1 += 1;
    }

    pub fn succeed(&mut self, key: &str) {
        self.attempts.remove(key);
    }

    /// 通用计数限流 (AI 代调等): 每次请求都计数, 不区分成功失败。
    pub fn allow(&mut self, key: &str, now: i64, max: i64, window_ms: i64) -> bool {
        let entry = self.attempts.entry(key.to_string()).or_insert((now, 0));
        if now - entry.0 > window_ms {
            *entry = (now, 0);
        }
        if entry.1 >= max {
            return false;
        }
        entry.1 += 1;
        true
    }
}

#[derive(Debug, Clone)]
pub struct PendingPairing {
    pub user_id: String,
    pub name: String,
    pub scope: Scope,
    pub expires_at: i64,
}

#[derive(Debug, Default)]
pub struct PairingStore {
    pending: HashMap<String, PendingPairing>,
}

impl PairingStore {
    /// 生成一次性 6 位配对码; 同一时刻不重复。过期项顺手清理。
    pub fn create(&mut self, user_id: String, name: String, scope: Scope, now: i64) -> String {
        self.pending.retain(|_, p| p.expires_at > now);
        loop {
            let code = random_digits(6);
            if !self.pending.contains_key(&code) {
                self.pending.insert(
                    code.clone(),
                    PendingPairing {
                        user_id,
                        name,
                        scope,
                        expires_at: now + PAIRING_TTL_MS,
                    },
                );
                return code;
            }
        }
    }

    /// 取走 (单次使用); 过期/不存在 → None。
    pub fn take(&mut self, code: &str, now: i64) -> Option<PendingPairing> {
        self.pending.remove(code).filter(|p| p.expires_at > now)
    }
}

// ---- 随机数 / 摘要 / 恒定时间比较 ----

fn random_bytes(len: usize) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; len];
    getrandom::getrandom(&mut buf).map_err(|e| format!("系统随机数不可用: {e}"))?;
    Ok(buf)
}

pub fn random_hex(len: usize) -> Result<String, String> {
    let bytes = random_bytes(len)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// 6 位数字配对码。模偏差在 1e6 空间里可忽略, 且配合 10 次/10 分钟限流与 10 分钟 TTL。
fn random_digits(n: usize) -> String {
    let bytes = random_bytes(n * 2).unwrap_or_else(|_| vec![7u8; n * 2]);
    let mut out = String::with_capacity(n);
    for chunk in bytes.chunks(2).take(n) {
        let v = u16::from_le_bytes([chunk[0], *chunk.get(1).unwrap_or(&0)]) as u32;
        out.push(char::from_digit(v % 10, 10).unwrap_or('0'));
    }
    out
}

pub fn hash_token(raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(raw.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// 恒定时间比较 (长度不同直接 false; 长度本身不是秘密)。
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

// ---- Cookie / 请求头 ----

fn extract_cookie_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix(&format!("{COOKIE_NAME}=")) {
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    raw.strip_prefix("Bearer ")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn request_token(headers: &HeaderMap) -> Option<String> {
    extract_bearer_token(headers).or_else(|| extract_cookie_token(headers))
}

fn cookie_secure(headers: &HeaderMap) -> bool {
    if matches!(std::env::var("AIDULC_COOKIE_SECURE").as_deref(), Ok("1")) {
        return true;
    }
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.eq_ignore_ascii_case("https"))
        .unwrap_or(false)
}

fn set_cookie_headers(headers: &HeaderMap, token: Option<&str>) -> HeaderMap {
    let mut out = HeaderMap::new();
    let secure = if cookie_secure(headers) {
        "; Secure"
    } else {
        ""
    };
    let cookie = match token {
        Some(t) => format!(
            "{COOKIE_NAME}={t}; Path=/; HttpOnly; SameSite=Lax; Max-Age={COOKIE_MAX_AGE}{secure}"
        ),
        None => format!("{COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}"),
    };
    if let Ok(val) = header::HeaderValue::from_str(&cookie) {
        out.insert(header::SET_COOKIE, val);
    }
    out
}

/// 来源 IP: 只信隧道对端传来的转发头 (`AIDULC_TRUST_PROXY=1`), 否则用 TCP 对端。
/// 不设时经 VPS 反代的所有请求都来自隧道地址 —— 那是 SELFHOST_VPS 实测踩过的家庭锁死坑。
pub fn client_key(state: &ServerState, headers: &HeaderMap, peer: Option<SocketAddr>) -> String {
    if state.trust_proxy {
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            if let Some(last) = xff
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .last()
            {
                return last.to_string();
            }
        }
        if let Some(real) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
            if !real.trim().is_empty() {
                return real.trim().to_string();
            }
        }
    }
    peer.map(|p| p.ip().to_string())
        .unwrap_or_else(|| "local".to_string())
}

// ---- 会话签发 ----

fn new_session_id(now: i64, raw: &str) -> String {
    format!("sess-{now}-{}", &raw[..8.min(raw.len())])
}

fn create_session(
    state: &ServerState,
    user_id: Option<&str>,
    kind: &str,
    scope: Scope,
    name: &str,
) -> Result<String, String> {
    let raw = random_hex(32)?;
    let now = crate::store::now_ms_for_store();
    let s = Session {
        id: new_session_id(now, &raw),
        user_id: user_id.map(String::from),
        kind: kind.to_string(),
        name: name.trim().to_string(),
        scope: scope.as_str().to_string(),
        token_hash: hash_token(&raw),
        created_at: now,
        last_used_at: None,
        revoked_at: None,
    };
    SessionsRepo::new(&state.db).create(&s)?;
    Ok(raw)
}

fn device_session(state: &ServerState, user: &User, name: &str) -> Result<String, String> {
    let scope = if user.role == ROLE_ADMIN {
        Scope::Admin
    } else {
        Scope::Reader
    };
    create_session(state, Some(&user.id), KIND_DEVICE, scope, name)
}

/// 制片台/Colab 的 Ingest Key (不代表任何账户)。
pub fn issue_ingest_key(state: &ServerState, name: &str) -> Result<String, String> {
    create_session(state, None, KIND_INGEST, Scope::Push, name)
}

fn resolve_principal(state: &ServerState, raw: &str) -> Option<Principal> {
    // 引导口令 (env) 始终有效, 等同首个管理员的会话。
    if let Some(bootstrap) = state.auth_token.as_deref() {
        if !bootstrap.is_empty() && constant_time_eq(raw.as_bytes(), bootstrap.as_bytes()) {
            let users = UsersRepo::new(&state.db);
            let uid = users.first_admin().map(|u| u.id).or_else(|| {
                if users.get(DEFAULT_USER_ID).is_some() {
                    Some(DEFAULT_USER_ID.to_string())
                } else {
                    None
                }
            });
            return Some(Principal::admin_bootstrap(uid));
        }
    }
    let repo = SessionsRepo::new(&state.db);
    let session = repo.find_active_by_hash(&hash_token(raw))?;
    let now = crate::store::now_ms_for_store();
    if session
        .last_used_at
        .map(|t| now - t > 60_000)
        .unwrap_or(true)
    {
        let _ = repo.touch(&session.id, now);
    }
    if session.kind == KIND_INGEST {
        return Some(Principal {
            token_id: Some(session.id),
            user_id: None,
            role: "ingest".into(),
            scope: Scope::Push,
            label: session.name,
        });
    }
    let user = UsersRepo::new(&state.db).get(session.user_id.as_deref()?)?;
    // 设备会话的能力永远由账户角色决定 (不以库里的旧 scope 为准, 防止降级后的旧令牌越权)。
    let (role, scope) = if user.role == ROLE_ADMIN {
        (ROLE_ADMIN.to_string(), Scope::Admin)
    } else {
        (user.role.clone(), Scope::Reader)
    };
    Some(Principal {
        token_id: Some(session.id),
        user_id: Some(user.id),
        role,
        scope,
        label: session.name,
    })
}

// ---- 中间件 ----

fn is_public_path(path: &str) -> bool {
    if !path.starts_with("/api/") {
        return true;
    }
    matches!(
        path,
        "/api/health" | "/api/capabilities" | "/api/v1/bootstrap" | "/api/v1/auth/setup"
    ) || path.starts_with("/api/auth/")
        || path.starts_with("/api/v1/auth/")
}

pub async fn auth_middleware(
    State(state): State<Arc<ServerState>>,
    mut req: Request,
    next: Next,
) -> Response {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0);
    let client = client_key(&state, req.headers(), peer);
    req.extensions_mut().insert(ClientKey(client));

    let path = req.uri().path().to_string();
    if is_public_path(&path) {
        return next.run(req).await;
    }

    let initialized = UsersRepo::new(&state.db).initialized();
    if !initialized {
        // 首台服务器尚未建管理员: 除公开路径外一律引导去初始化, 不给任何数据面。
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "ok": false,
                "error": "服务器尚未初始化, 请先创建管理员账户",
                "error_code": "SETUP_REQUIRED",
            })),
        )
            .into_response();
    }

    let Some(raw) = request_token(req.headers()) else {
        return unauthorized("需要登录验证");
    };
    match resolve_principal(&state, &raw) {
        Some(principal) => {
            req.extensions_mut().insert(principal);
            next.run(req).await
        }
        None => unauthorized("登录已失效, 请重新登录"),
    }
}

fn unauthorized(message: &str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({
            "ok": false,
            "error": message,
            "error_code": "AUTH_REQUIRED",
        })),
    )
        .into_response()
}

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

/* ---------- invoke 面的管理命令 (作用域已在上游 ACL 拦截) ---------- */

/// 管理页「设备与令牌」的发码入口。
/// 函数名与前端 invoke 名一致 —— F29 门禁按 COMMANDS.path 最后一段反查 Rust 函数。
pub fn api_pairing_create(
    state: &ServerState,
    name: &str,
    scope: Scope,
    user_id: &str,
) -> Result<serde_json::Value, String> {
    if scope == Scope::Push {
        let raw = issue_ingest_key(
            state,
            if name.trim().is_empty() {
                "备料台"
            } else {
                name
            },
        )?;
        return Ok(serde_json::json!({
            "kind": "token",
            "token": raw,
            "scope": scope.as_str(),
        }));
    }
    let label = if name.trim().is_empty() {
        "阅读设备"
    } else {
        name.trim()
    };
    let now = crate::store::now_ms_for_store();
    let code = state
        .pairings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .create(user_id.to_string(), label.to_string(), scope, now);
    Ok(serde_json::json!({
        "kind": "pairing_code",
        "code": code,
        "expires_at": now + PAIRING_TTL_MS,
        "scope": scope.as_str(),
        "user_id": user_id,
    }))
}

pub fn api_token_list(state: &ServerState) -> serde_json::Value {
    serde_json::Value::Array(
        SessionsRepo::new(&state.db)
            .list()
            .into_iter()
            .map(|s| serde_json::to_value(s).unwrap_or_default())
            .collect(),
    )
}

pub fn api_token_revoke(state: &ServerState, id: &str) -> Result<serde_json::Value, String> {
    SessionsRepo::new(&state.db).revoke(id, crate::store::now_ms_for_store())?;
    Ok(serde_json::json!({ "revoked": true }))
}

/// 旧的 issue_token 语义 (admin/push 直接发令牌) 保留给调用方兼容。
pub fn issue_token(state: &ServerState, name: &str, scope: Scope) -> Result<String, String> {
    if scope == Scope::Push {
        return issue_ingest_key(state, name);
    }
    let users = UsersRepo::new(&state.db);
    let admin = users
        .first_admin()
        .ok_or_else(|| "服务器尚未创建管理员账户".to_string())?;
    device_session(state, &admin, name)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_eq_matches_normal_eq() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn rate_limiter_blocks_after_max_and_recovers() {
        let mut r = RateLimiter::default();
        for i in 0..LOGIN_MAX_ATTEMPTS {
            assert!(r.check("ip", 1000), "第 {i} 次仍应允许");
            r.fail("ip", 1000);
        }
        assert!(!r.check("ip", 1000), "达到上限后应拒绝");
        assert!(r.check("ip", 1000 + LOGIN_WINDOW_MS + 1), "窗口过后恢复");
        r.fail("ip", 1000 + LOGIN_WINDOW_MS + 1);
        r.succeed("ip");
        assert!(
            r.check("ip", 1000 + LOGIN_WINDOW_MS + 1),
            "成功登录清空计数"
        );
    }

    #[test]
    fn pairing_code_is_single_use_and_expires() {
        let mut p = PairingStore::default();
        let code = p.create("me".into(), "手机".into(), Scope::Reader, 1000);
        assert_eq!(code.len(), 6);
        assert_eq!(p.take(&code, 1000).unwrap().user_id, "me");
        assert!(p.take(&code, 1000).is_none(), "配对码只能用一次");
        let code2 = p.create("me".into(), "手机".into(), Scope::Reader, 1000);
        assert!(
            p.take(&code2, 1000 + PAIRING_TTL_MS + 1).is_none(),
            "过期后不可用"
        );
    }

    #[test]
    fn hashing_is_stable_and_hex() {
        let h = hash_token("secret");
        assert_eq!(h, hash_token("secret"));
        assert_eq!(h.len(), 64);
        assert_ne!(h, hash_token("secret2"));
    }

    #[test]
    fn principal_without_user_cannot_act_as_person() {
        let p = Principal {
            token_id: Some("s".into()),
            user_id: None,
            role: "ingest".into(),
            scope: Scope::Push,
            label: "备料台".into(),
        };
        assert!(p.require_user().is_err());
        assert!(!p.is_admin());
    }
}
