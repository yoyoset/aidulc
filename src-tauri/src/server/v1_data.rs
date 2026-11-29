//! server/v1_data.rs —— 阅读状态 / 生词 / AI 代调 (外部客户端稳定契约)
//!
//! 2.0 (v41): 身份一律来自会话 (`Principal.user_id`), 请求里的 `user_id` 不再被读取 (G2)。
//! 阅读状态走字段级合并 (merge_client_state), 不再整行覆盖 (G8)。
//! 查词已迁到 `v1_study::lookup` (多语种感知); 这里保留 AI 代调 (制片端/整本外发)。

use axum::{
    extract::{Path as AxumPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

use super::acl::Scope;
use super::auth::Principal;
use super::ServerState;

fn v1_error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({ "ok": false, "error": { "code": code, "message": message } })),
    )
        .into_response()
}

fn reader_user(p: &Principal) -> Result<String, Response> {
    if !matches!(p.scope, Scope::Admin | Scope::Reader) {
        return Err(v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "需要 reader 或 admin 作用域",
        ));
    }
    p.require_user().map(|s| s.to_string()).map_err(|_| {
        v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "推书密钥不能读写个人阅读数据",
        )
    })
}

fn lang_of(p: &Principal, state: &ServerState, q: &HashMap<String, String>) -> String {
    if let Some(l) = q.get("lang").map(|s| s.trim().to_lowercase()) {
        if !l.is_empty() {
            return l;
        }
    }
    p.user_id
        .as_deref()
        .and_then(|id| crate::store::users_repo::UsersRepo::new(&state.db).get(id))
        .and_then(|u| u.languages.first().cloned())
        .unwrap_or_else(|| "en".into())
}

pub async fn get_reading(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let Ok(user) = reader_user(&p) else {
        return v1_error(StatusCode::FORBIDDEN, "FORBIDDEN", "推书密钥不能读进度");
    };
    let rs = crate::store::reading_repo::ReadingRepo::new(&state.db).get(&user, &id);
    (StatusCode::OK, Json(json!({ "ok": true, "data": rs }))).into_response()
}

pub async fn put_reading(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    let Ok(user) = reader_user(&p) else {
        return v1_error(StatusCode::FORBIDDEN, "FORBIDDEN", "推书密钥不能写进度");
    };
    let mut body = body;
    if let Some(o) = body.as_object_mut() {
        o.insert("book_key".into(), json!(id));
        o.insert("user_id".into(), json!(user));
    }
    let rs: crate::store::reading_repo::ReadingState = match serde_json::from_value(body) {
        Ok(v) => v,
        Err(e) => {
            return v1_error(
                StatusCode::BAD_REQUEST,
                "BAD_READING",
                &format!("阅读状态格式不对: {e}"),
            )
        }
    };
    match crate::store::reading_repo::ReadingRepo::new(&state.db).merge_client_state(&rs) {
        Ok(merged) => (StatusCode::OK, Json(json!({ "ok": true, "data": merged }))).into_response(),
        Err(e) => v1_error(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e),
    }
}

pub async fn get_vocab(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let Ok(user) = reader_user(&p) else {
        return v1_error(StatusCode::FORBIDDEN, "FORBIDDEN", "推书密钥不能读生词");
    };
    let lang = lang_of(&p, &state, &q);
    let profile = q.get("profile_id").map(|s| s.as_str()).unwrap_or("default");
    let list = crate::store::vocab_repo::VocabRepo::new(&state.db)
        .in_lang(&lang)
        .list(&user, profile);
    (StatusCode::OK, Json(json!({ "ok": true, "data": list }))).into_response()
}

pub async fn post_vocab(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<HashMap<String, String>>,
    Json(body): Json<Value>,
) -> Response {
    let Ok(user) = reader_user(&p) else {
        return v1_error(StatusCode::FORBIDDEN, "FORBIDDEN", "推书密钥不能写生词");
    };
    let lang = body
        .get("lang")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| lang_of(&p, &state, &q));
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
        "default",
        word,
        body.get("context")
            .and_then(|v| v.as_str())
            .map(String::from),
        loc,
        &lang,
    ) {
        Ok(v) => (StatusCode::OK, Json(json!({ "ok": true, "data": v }))).into_response(),
        Err(e) => v1_error(StatusCode::BAD_REQUEST, "BAD_VOCAB", &e),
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
            "服务器还没有配置在线 AI (管理员: #/dashboard → 全局 AI 与词典)",
        );
    }
    let Some(messages) = body.get("messages").filter(|m| m.is_array()) else {
        return v1_error(StatusCode::BAD_REQUEST, "BAD_CHAT", "messages 必须是数组");
    };
    let model = body
        .get("model")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if cfg.online_model.trim().is_empty() {
                "deepseek-chat"
            } else {
                cfg.online_model.trim()
            }
        });
    let max_tokens = body
        .get("max_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(1024)
        .clamp(1, 8192) as u32;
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
