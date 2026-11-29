//! server/v1_data.rs —— `/api/v1` 阅读/生词/查词/代调 AI (Rev.2 §五 Phase 4)
//!
//! 这些路由线的是同一批 `store/*_repo.rs` / `application/*` 实现, 只是给外部客户端
//! (备料台、未来 App) 一个稳定契约。作用域:
//!   reading/vocab/dict.lookup → reader/admin
//!   ai.chat                   → push/admin (服务端注入 Key, 客户端永不接触明文)

use axum::{
    extract::{Path as AxumPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

use super::acl::{self, Scope};
use super::auth::Principal;
use super::{dispatch_dict, ServerState};

fn v1_error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({ "ok": false, "error": { "code": code, "message": message } })),
    )
        .into_response()
}

fn reader_allowed(scope: Scope) -> bool {
    acl::allows(scope, acl::Access::Reader)
}

fn user_of(q: &HashMap<String, String>, body: Option<&Value>) -> String {
    body.and_then(|b| b.get("user_id").or_else(|| b.get("userId")))
        .and_then(|v| v.as_str())
        .or_else(|| q.get("user_id").map(|s| s.as_str()))
        .unwrap_or("me")
        .to_string()
}

pub async fn get_reading(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !reader_allowed(p.scope) {
        return v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "需要 reader 或 admin 作用域",
        );
    }
    let user = user_of(&q, None);
    let rs = crate::store::reading_repo::ReadingRepo::new(&state.db).get(&user, &id);
    (StatusCode::OK, Json(json!({ "ok": true, "data": rs }))).into_response()
}

pub async fn put_reading(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
    Query(q): Query<HashMap<String, String>>,
    Json(body): Json<Value>,
) -> Response {
    if !reader_allowed(p.scope) {
        return v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "需要 reader 或 admin 作用域",
        );
    }
    let mut body = body;
    if let Some(o) = body.as_object_mut() {
        o.insert("book_key".into(), json!(id));
        o.insert("user_id".into(), json!(user_of(&q, None)));
    }
    let mut rs: crate::store::reading_repo::ReadingState = match serde_json::from_value(body) {
        Ok(v) => v,
        Err(e) => {
            return v1_error(
                StatusCode::BAD_REQUEST,
                "BAD_READING",
                &format!("阅读状态格式不对: {e}"),
            )
        }
    };
    // 身份/书键以 URL 为准, 不信客户端自报 (成员不是安全边界, 但书键必须一致)
    rs.user_id = user_of(&q, None);
    rs.book_key = id;
    match crate::store::reading_repo::ReadingRepo::new(&state.db).save_with_daily(&rs) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "data": rs }))).into_response(),
        Err(e) => v1_error(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e),
    }
}

pub async fn get_vocab(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if !reader_allowed(p.scope) {
        return v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "需要 reader 或 admin 作用域",
        );
    }
    let user = user_of(&q, None);
    let profile = q.get("profile_id").map(|s| s.as_str()).unwrap_or("default");
    let list = crate::store::vocab_repo::VocabRepo::new(&state.db).list(&user, profile);
    (StatusCode::OK, Json(json!({ "ok": true, "data": list }))).into_response()
}

pub async fn post_vocab(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<HashMap<String, String>>,
    Json(body): Json<Value>,
) -> Response {
    if !reader_allowed(p.scope) {
        return v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "需要 reader 或 admin 作用域",
        );
    }
    let user = user_of(&q, Some(&body));
    let profile = body
        .get("profile_id")
        .or_else(|| body.get("profileId"))
        .and_then(|v| v.as_str())
        .unwrap_or("default");
    let word = body
        .get("word")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if word.is_empty() {
        return v1_error(StatusCode::BAD_REQUEST, "BAD_VOCAB", "word 不能为空");
    }
    let loc = crate::application::dictionary_service::SourceLocation {
        edition_id: body
            .get("edition_id")
            .or_else(|| body.get("editionId"))
            .and_then(|v| v.as_str())
            .map(String::from),
        chapter_index: body
            .get("chapter_index")
            .or_else(|| body.get("chapterIndex"))
            .and_then(|v| v.as_i64()),
        sentence_index: body
            .get("sentence_index")
            .or_else(|| body.get("sentenceIndex"))
            .and_then(|v| v.as_i64()),
    };
    match crate::application::dictionary_service::add_to_vocab(
        &state.db,
        &user,
        profile,
        word,
        body.get("context")
            .and_then(|v| v.as_str())
            .map(String::from),
        loc,
    ) {
        Ok(v) => (StatusCode::OK, Json(json!({ "ok": true, "data": v }))).into_response(),
        Err(e) => v1_error(StatusCode::BAD_REQUEST, "BAD_VOCAB", &e),
    }
}

pub async fn lookup_dict(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    if !reader_allowed(p.scope) {
        return v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "需要 reader 或 admin 作用域",
        );
    }
    let mut args = body.clone();
    if let Some(o) = args.as_object_mut() {
        o.entry("userId".to_string())
            .or_insert_with(|| json!(user_of(&HashMap::new(), Some(&body))));
    }
    match dispatch_dict::handle_word_lookup(&state, &args) {
        Ok(v) => (StatusCode::OK, Json(json!({ "ok": true, "data": v }))).into_response(),
        Err(e) => {
            let (status, code) = match e.code {
                Some("AI_NOT_CONFIGURED") => (StatusCode::SERVICE_UNAVAILABLE, "AI_NOT_CONFIGURED"),
                Some("UPSTREAM_AI_ERROR") => (StatusCode::BAD_GATEWAY, "UPSTREAM_AI_ERROR"),
                _ => (StatusCode::BAD_REQUEST, "BAD_LOOKUP"),
            };
            v1_error(status, code, &e.message)
        }
    }
}

pub async fn ai_chat(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    if !matches!(p.scope, Scope::Admin | Scope::Push) {
        return v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "AI 代调需要 push 或 admin 作用域",
        );
    }
    let now = crate::store::now_ms_for_store();
    let key = p.token_id.clone().unwrap_or_else(|| "bootstrap".into());
    let allowed = state
        .ai_limiter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .allow(&key, now, 60, 60_000);
    if !allowed {
        return v1_error(
            StatusCode::TOO_MANY_REQUESTS,
            "RATE_LIMITED",
            "AI 代调太频繁, 稍后再试",
        );
    }
    let cfg = crate::services::config::Config::load(&state.paths.data_dir);
    if !cfg.online_whole_book_enabled {
        return v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "管理页尚未开启「整本在线外发」; 代调会按该授权判断",
        );
    }
    let api_key = crate::services::credentials::get_online_key().unwrap_or_default();
    if api_key.is_empty() || cfg.online_endpoint.trim().is_empty() {
        return v1_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "AI_NOT_CONFIGURED",
            "服务器还没有配置在线 AI (管理员: 我的 → AI 查词服务)",
        );
    }
    let Some(messages) = body.get("messages").filter(|m| m.is_array()) else {
        return v1_error(StatusCode::BAD_REQUEST, "BAD_CHAT", "messages 必须是数组");
    };
    let model = body
        .get("model")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| cfg.online_model.trim());
    let model = if model.is_empty() {
        "deepseek-chat"
    } else {
        model
    };
    let max_tokens = body
        .get("max_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(1024)
        .clamp(1, 8192) as u32;
    crate::infrastructure::log::info(
        "server",
        &format!(
            "ai/chat scope={} token={} model={model}",
            p.scope.as_str(),
            key
        ),
    );
    match crate::infrastructure::online_client::chat(
        &cfg.online_endpoint,
        &api_key,
        model,
        messages,
        max_tokens,
    ) {
        Ok(content) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "data": { "content": content } })),
        )
            .into_response(),
        Err(e) => v1_error(StatusCode::BAD_GATEWAY, "UPSTREAM_AI_ERROR", &e),
    }
}
