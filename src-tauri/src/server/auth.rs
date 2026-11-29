//! server/auth.rs —— 设备令牌鉴权 / 配对 / 登录限流 (Rev.2 §四, 2026-11-29)
//!
//! 单口令 (`AIDULC_AUTH_TOKEN`) 只保留为**引导口令**: 用它登录后签发一枚 admin 设备令牌,
//! 之后浏览器 Cookie 里存的是设备令牌, 不再是口令本身。设备令牌只存 SHA-256 摘要,
//! 可以逐设备吊销。手机/备料台分别拿 reader/push 作用域 (见 `server/acl.rs`)。
//!
//! 实测坑沿用 [SELFHOST_VPS.md](../SELFHOST_VPS.md): 反代后所有请求来自隧道地址,
//! 不信任 `X-Forwarded-For` 时 5 次失败会把全家锁住 → `AIDULC_TRUST_PROXY=1`。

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
use crate::store::api_tokens_repo::{ApiToken, ApiTokensRepo};

const COOKIE_NAME: &str = "aidulc_token";
const COOKIE_MAX_AGE: i64 = 60 * 60 * 24 * 30;
pub const LOGIN_WINDOW_MS: i64 = 10 * 60 * 1000;
pub const LOGIN_MAX_ATTEMPTS: i64 = 10;
pub const PAIRING_TTL_MS: i64 = 10 * 60 * 1000;

/// 鉴权后注入请求的调用者身份。
#[derive(Debug, Clone)]
pub struct Principal {
    /// 设备令牌 id; 引导口令登录/未开鉴权时为 None (无法逐设备吊销的部分)。
    pub token_id: Option<String>,
    pub scope: Scope,
    pub label: String,
}

impl Principal {
    pub fn admin_bootstrap() -> Self {
        Self {
            token_id: None,
            scope: Scope::Admin,
            label: "bootstrap".into(),
        }
    }
}

/// 中间件算出的来源标识, 供登录限流使用 (登录发生在鉴权之前)。
#[derive(Debug, Clone)]
pub struct ClientKey(pub String);

#[derive(Debug, Default)]
pub struct RateLimiter {
    // key → (窗口起点 ms, 失败次数)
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
    pub fn create(&mut self, name: String, scope: Scope, now: i64) -> String {
        self.pending.retain(|_, p| p.expires_at > now);
        loop {
            let code = random_digits(6);
            if !self.pending.contains_key(&code) {
                self.pending.insert(
                    code.clone(),
                    PendingPairing {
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

fn cookie_secure(_state: &ServerState, headers: &HeaderMap) -> bool {
    if matches!(std::env::var("AIDULC_COOKIE_SECURE").as_deref(), Ok("1")) {
        return true;
    }
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.eq_ignore_ascii_case("https"))
        .unwrap_or(false)
}

fn set_cookie_headers(state: &ServerState, headers: &HeaderMap, token: Option<&str>) -> HeaderMap {
    let mut out = HeaderMap::new();
    let secure = if cookie_secure(state, headers) {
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

// ---- 令牌签发 ----

pub fn issue_token(state: &ServerState, name: &str, scope: Scope) -> Result<String, String> {
    let raw = random_hex(32)?;
    let now = crate::store::now_ms_for_store();
    let id = format!("tok-{now}-{}", &raw[..8]);
    let token = ApiToken {
        id,
        name: name.trim().to_string(),
        scope: scope.as_str().to_string(),
        token_hash: hash_token(&raw),
        created_at: now,
        last_used_at: None,
        revoked_at: None,
    };
    ApiTokensRepo::new(&state.db).create(&token)?;
    Ok(raw)
}

fn resolve_principal(state: &ServerState, raw: &str) -> Option<Principal> {
    // 引导口令 (env) 本身始终有效, 等同 admin; 它不落库, 因此无法逐设备吊销。
    if let Some(bootstrap) = state.auth_token.as_deref() {
        if !bootstrap.is_empty() && constant_time_eq(raw.as_bytes(), bootstrap.as_bytes()) {
            return Some(Principal::admin_bootstrap());
        }
    }
    let repo = ApiTokensRepo::new(&state.db);
    let token = repo.find_active_by_hash(&hash_token(raw))?;
    let scope = Scope::parse(&token.scope)?;
    let now = crate::store::now_ms_for_store();
    // 热路径节流: 每分钟最多写一次 last_used_at
    if token.last_used_at.map(|t| now - t > 60_000).unwrap_or(true) {
        let _ = repo.touch(&token.id, now);
    }
    Some(Principal {
        token_id: Some(token.id),
        scope,
        label: token.name,
    })
}

// ---- 中间件 / 登录 / 登出 ----

pub async fn auth_middleware(
    State(state): State<Arc<ServerState>>,
    mut req: Request,
    next: Next,
) -> Response {
    // 来源标识对所有 /api 请求都算 (登录也用它限流)
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0);
    let client = client_key(&state, req.headers(), peer);
    req.extensions_mut().insert(ClientKey(client));

    let path = req.uri().path().to_string();
    if path == "/api/health"
        || path == "/api/capabilities"
        || path.starts_with("/api/auth/")
        || !path.starts_with("/api/")
    {
        return next.run(req).await;
    }

    // 未设置引导口令 = 内网信任模式 (启动日志与管理页有红色常驻提示)
    let Some(expected) = state.auth_token.as_deref() else {
        req.extensions_mut().insert(Principal::admin_bootstrap());
        return next.run(req).await;
    };
    if expected.is_empty() {
        req.extensions_mut().insert(Principal::admin_bootstrap());
        return next.run(req).await;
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

#[derive(Deserialize)]
pub struct LoginPayload {
    pub token: String,
}

pub async fn handle_login(
    State(state): State<Arc<ServerState>>,
    headers: HeaderMap,
    client: Option<Extension<ClientKey>>,
    Json(payload): Json<LoginPayload>,
) -> impl IntoResponse {
    let Some(expected) = state.auth_token.as_deref() else {
        // 未开鉴权: 保持现状 (直接用), 不签发无意义的令牌
        return (
            StatusCode::OK,
            HeaderMap::new(),
            Json(serde_json::json!({ "ok": true })),
        )
            .into_response();
    };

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

    let provided = payload.token.trim();

    // ① 引导口令 (admin)
    if !expected.is_empty() && constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
        state
            .login_limiter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .succeed(&key);
        return match issue_token(&state, "admin 设备", Scope::Admin) {
            Ok(raw) => {
                let cookie_headers = set_cookie_headers(&state, &headers, Some(&raw));
                (
                    StatusCode::OK,
                    cookie_headers,
                    Json(serde_json::json!({ "ok": true, "scope": "admin" })),
                )
                    .into_response()
            }
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "ok": false, "error": e })),
            )
                .into_response(),
        };
    }

    // ② 一次性配对码 (reader) —— 管理员在「我的 → 设备与令牌」生成
    let pairing = if provided.len() == 6 && provided.chars().all(|c| c.is_ascii_digit()) {
        state
            .pairings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take(provided, now)
    } else {
        None
    };
    if let Some(p) = pairing {
        state
            .login_limiter
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .succeed(&key);
        return match issue_token(&state, &p.name, p.scope) {
            Ok(raw) => {
                let cookie_headers = set_cookie_headers(&state, &headers, Some(&raw));
                (
                    StatusCode::OK,
                    cookie_headers,
                    Json(serde_json::json!({ "ok": true, "scope": p.scope.as_str() })),
                )
                    .into_response()
            }
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "ok": false, "error": e })),
            )
                .into_response(),
        };
    }

    state
        .login_limiter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .fail(&key, now);
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({
            "ok": false,
            "error": "口令或配对码不正确",
            "error_code": "AUTH_REQUIRED",
        })),
    )
        .into_response()
}

pub async fn handle_logout(
    State(state): State<Arc<ServerState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    // 登出 = 吊销这台设备的令牌 (引导口令没有令牌可吊销, 只清 Cookie)
    if let Some(raw) = request_token(&headers) {
        let repo = ApiTokensRepo::new(&state.db);
        if let Some(t) = repo.find_active_by_hash(&hash_token(&raw)) {
            let _ = repo.revoke(&t.id, crate::store::now_ms_for_store());
        }
    }
    let cookie_headers = set_cookie_headers(&state, &headers, None);
    (
        StatusCode::OK,
        cookie_headers,
        Json(serde_json::json!({ "ok": true })),
    )
}

/// 管理页「设备与令牌」的发码入口 (invoke 命令, 已过 admin ACL)。
/// 函数名与前端 invoke 名一致 —— F29 门禁按 COMMANDS.path 最后一段反查 Rust 函数。
pub fn api_pairing_create(
    state: &ServerState,
    name: &str,
    scope: Scope,
) -> Result<serde_json::Value, String> {
    let name = if name.trim().is_empty() {
        match scope {
            Scope::Reader => "阅读设备",
            Scope::Push => "备料台",
            Scope::Admin => "管理员设备",
        }
    } else {
        name.trim()
    };
    if scope == Scope::Reader {
        let now = crate::store::now_ms_for_store();
        let code = state
            .pairings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .create(name.to_string(), scope, now);
        return Ok(serde_json::json!({
            "kind": "pairing_code",
            "code": code,
            "expires_at": now + PAIRING_TTL_MS,
            "scope": scope.as_str(),
        }));
    }
    // push (以及以后可能的 admin) 直接发令牌, 明文只出现这一次
    let raw = issue_token(state, name, scope)?;
    Ok(serde_json::json!({
        "kind": "token",
        "token": raw,
        "scope": scope.as_str(),
    }))
}

pub fn api_token_list(state: &ServerState) -> serde_json::Value {
    serde_json::Value::Array(
        ApiTokensRepo::new(&state.db)
            .list()
            .into_iter()
            .map(|t| serde_json::to_value(t).unwrap_or_default())
            .collect(),
    )
}

pub fn api_token_revoke(state: &ServerState, id: &str) -> Result<serde_json::Value, String> {
    ApiTokensRepo::new(&state.db).revoke(id, crate::store::now_ms_for_store())?;
    Ok(serde_json::json!({ "revoked": true }))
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
        let code = p.create("手机".into(), Scope::Reader, 1000);
        assert_eq!(code.len(), 6);
        assert!(p.take(&code, 1000).is_some());
        assert!(p.take(&code, 1000).is_none(), "配对码只能用一次");
        let code2 = p.create("手机".into(), Scope::Reader, 1000);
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
}
