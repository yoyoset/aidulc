//! server/auth.rs —— Web 模式访问鉴权 (当设置 AIDULC_AUTH_TOKEN 时启用)

use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use std::sync::Arc;

use super::ServerState;

const COOKIE_NAME: &str = "aidulc_token";

fn extract_cookie_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some(val) = trimmed.strip_prefix(&format!("{COOKIE_NAME}=")) {
            return Some(val.to_string());
        }
    }
    None
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    raw.strip_prefix("Bearer ").map(|s| s.trim().to_string())
}

pub fn is_authorized(headers: &HeaderMap, expected: &str) -> bool {
    if expected.is_empty() {
        return true;
    }
    if let Some(b) = extract_bearer_token(headers) {
        if b == expected {
            return true;
        }
    }
    if let Some(c) = extract_cookie_token(headers) {
        if c == expected {
            return true;
        }
    }
    false
}

pub async fn auth_middleware(
    State(state): State<Arc<ServerState>>,
    req: Request,
    next: Next,
) -> Response {
    let Some(expected) = state.auth_token.as_deref() else {
        return next.run(req).await;
    };
    if expected.is_empty() {
        return next.run(req).await;
    }
    let path = req.uri().path();
    if path == "/api/health"
        || path == "/api/capabilities"
        || path.starts_with("/api/auth/")
        || !path.starts_with("/api/")
    {
        return next.run(req).await;
    }
    if is_authorized(req.headers(), expected) {
        return next.run(req).await;
    }
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "ok": false, "error": "需要登录验证 (AUTH_REQUIRED)" })),
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct LoginPayload {
    pub token: String,
}

pub async fn handle_login(
    State(state): State<Arc<ServerState>>,
    Json(payload): Json<LoginPayload>,
) -> impl IntoResponse {
    let Some(expected) = state.auth_token.as_deref() else {
        return (
            StatusCode::OK,
            HeaderMap::new(),
            Json(serde_json::json!({ "ok": true })),
        )
            .into_response();
    };
    if payload.token.trim() != expected {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "ok": false, "error": "访问口令不正确" })),
        )
            .into_response();
    }
    let mut headers = HeaderMap::new();
    let cookie =
        format!("{COOKIE_NAME}={expected}; Path=/; HttpOnly; SameSite=Lax; Max-Age=2592000");
    if let Ok(val) = header::HeaderValue::from_str(&cookie) {
        headers.insert(header::SET_COOKIE, val);
    }
    (
        StatusCode::OK,
        headers,
        Json(serde_json::json!({ "ok": true })),
    )
        .into_response()
}

pub async fn handle_logout() -> impl IntoResponse {
    let mut headers = HeaderMap::new();
    let cookie = format!("{COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");
    if let Ok(val) = header::HeaderValue::from_str(&cookie) {
        headers.insert(header::SET_COOKIE, val);
    }
    (
        StatusCode::OK,
        headers,
        Json(serde_json::json!({ "ok": true })),
    )
}
