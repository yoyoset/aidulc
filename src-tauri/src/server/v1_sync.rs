//! server/v1_sync.rs —— 多设备统一增量同步 (`GET/POST /api/v1/sync`)
//!
//! GET  ?since=<ms>  拉取自游标以来的变化 (阅读位置/生词/词事件/笔记/墓碑)
//! POST              批量回传 Outbox (字段级合并, 幂等)
//!
//! 身份只从会话取 (G2)。合并规则在 `application::sync_v2_service`, 这里只做
//! HTTP 外壳与错误码映射。

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

use super::auth::Principal;
use super::ServerState;

fn err(status: StatusCode, code: &str, msg: &str) -> Response {
    (
        status,
        Json(json!({ "ok": false, "error": { "code": code, "message": msg } })),
    )
        .into_response()
}

fn can_sync(p: &Principal) -> bool {
    matches!(
        p.scope,
        super::acl::Scope::Admin | super::acl::Scope::Reader
    )
}

pub async fn pull(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !can_sync(&p) {
        return err(StatusCode::FORBIDDEN, "FORBIDDEN", "需要登录账户的阅读端");
    }
    let Ok(user) = p.require_user() else {
        return err(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "推书密钥不能同步个人数据",
        );
    };
    let since = q
        .get("since")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
        .max(0);
    let cursor = |key: &str| {
        q.get(key)
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(since)
            .max(0)
    };
    let cursors = crate::application::sync_v2_service::SyncCursors {
        reading: cursor("reading_since"),
        vocab: cursor("vocab_since"),
        // events_since 只是"客户端已拿到哪": 服务端仍会把它夹到 30 天窗口内 (B2),
        // 所以首次登录传 0 也不会把几年历史整个拉下来。
        events: cursor("events_since"),
        highlights: cursor("highlights_since"),
        tombstones: cursor("tombstones_since"),
    };
    let data = crate::application::sync_v2_service::pull_page(&state.db, user, &cursors);
    (StatusCode::OK, Json(json!({ "ok": true, "data": data }))).into_response()
}

pub async fn push(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    if !can_sync(&p) {
        return err(StatusCode::FORBIDDEN, "FORBIDDEN", "需要登录账户的阅读端");
    }
    let Ok(user) = p.require_user() else {
        return err(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "推书密钥不能同步个人数据",
        );
    };
    match crate::application::sync_v2_service::push(&state.db, user, &body) {
        Ok(report) => (StatusCode::OK, Json(json!({ "ok": true, "data": report }))).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, "BAD_SYNC", &e),
    }
}
