//! server/v1_study.rs —— 多语种查词与「✨ AI 精析用法」(2.0)
//!
//! - `POST /api/v1/dict/lookup`: 个人词典 → 同语种基底词典 → 服务端在线 AI 代调。
//!   语种取自请求 `edition_id` 对应书包的 source_language, 否则取账户第一门语言 (G6)。
//! - `POST /api/v1/study/analyze`: 阅读中对选中短语/句子的深挖 (俚语/语法/母语用法),
//!   可选直接沉淀进学习笔记 (一次点击完成"查—懂—存")。

use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::{json, Value};
use std::sync::Arc;

use super::auth::{Ctx, Principal};
use super::{dispatch_dict, ServerState};
use crate::store::users_repo::UsersRepo;

fn err(status: StatusCode, code: &str, msg: &str) -> Response {
    (
        status,
        Json(json!({ "ok": false, "error": { "code": code, "message": msg } })),
    )
        .into_response()
}

/// 解析本次请求的语种: 书包声明的 source_language 优先, 否则账户第一门语言。
fn resolve_lang(state: &ServerState, p: &Principal, body: &Value) -> (String, String) {
    let user = p
        .user_id
        .as_deref()
        .and_then(|id| UsersRepo::new(&state.db).get(id));
    let target = user
        .as_ref()
        .map(|u| u.target_lang.clone())
        .unwrap_or_else(|| "zh-CN".into());
    if let Some(edition_id) = body
        .get("edition_id")
        .or_else(|| body.get("editionId"))
        .and_then(|v| v.as_str())
    {
        if let Some(e) = crate::store::editions_repo::EditionsRepo::new(&state.db).get(edition_id) {
            if !e.source_language.is_empty() {
                return (e.source_language.to_lowercase(), target);
            }
        }
    }
    let lang = body
        .get("lang")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .or_else(|| user.and_then(|u| u.languages.first().cloned()))
        .unwrap_or_else(|| "en".into());
    (lang, target)
}

pub async fn lookup(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    let Ok(user) = p.require_user().map(|s| s.to_string()) else {
        return err(StatusCode::FORBIDDEN, "FORBIDDEN", "推书密钥不能查词");
    };
    let word = body
        .get("word")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if word.is_empty() {
        return err(StatusCode::BAD_REQUEST, "BAD_LOOKUP", "word 不能为空");
    }
    let (lang, target) = resolve_lang(&state, &p, &body);
    let ctx = Ctx {
        user_id: user,
        lang,
        target_lang: target,
    };
    let mut args = body.clone();
    if let Some(o) = args.as_object_mut() {
        o.insert("word".into(), json!(word));
    }
    match dispatch_dict::handle_word_lookup(&state, &args, &ctx) {
        Ok(v) => (StatusCode::OK, Json(json!({ "ok": true, "data": v }))).into_response(),
        Err(e) => {
            let (status, code) = match e.code {
                Some("AI_NOT_CONFIGURED") => (StatusCode::SERVICE_UNAVAILABLE, "AI_NOT_CONFIGURED"),
                Some("UPSTREAM_AI_ERROR") => (StatusCode::BAD_GATEWAY, "UPSTREAM_AI_ERROR"),
                _ => (StatusCode::BAD_REQUEST, "BAD_LOOKUP"),
            };
            err(status, code, &e.message)
        }
    }
}

pub async fn analyze(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    let Ok(user) = p.require_user().map(|s| s.to_string()) else {
        return err(StatusCode::FORBIDDEN, "FORBIDDEN", "推书密钥不能调用精析");
    };
    let text = body
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        return err(StatusCode::BAD_REQUEST, "BAD_ANALYZE", "text 不能为空");
    }
    let context = body
        .get("context")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let (lang, target) = resolve_lang(&state, &p, &body);
    let cfg = crate::services::config::Config::load(&state.paths.data_dir);
    let api_key = crate::services::credentials::get_online_key().unwrap_or_default();
    if !cfg.online_lookup_enabled || cfg.online_endpoint.trim().is_empty() || api_key.is_empty() {
        return err(
            StatusCode::SERVICE_UNAVAILABLE,
            "AI_NOT_CONFIGURED",
            "服务器还没有配置在线 AI (管理员: #/dashboard → 全局 AI 与词典)",
        );
    }
    let now = crate::store::now_ms_for_store();
    let limiter_key = p.token_id.clone().unwrap_or_else(|| "bootstrap".into());
    if !state
        .ai_limiter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .allow(&limiter_key, now, 60, 60_000)
    {
        return err(
            StatusCode::TOO_MANY_REQUESTS,
            "RATE_LIMITED",
            "AI 精析太频繁, 稍后再试",
        );
    }
    let model = if cfg.online_model.trim().is_empty() {
        "deepseek-chat"
    } else {
        cfg.online_model.trim()
    };
    let card = match crate::infrastructure::online_client::analyze_usage(
        &cfg.online_endpoint,
        &api_key,
        model,
        &text,
        &context,
        &lang,
        &target,
    ) {
        Ok(v) => v,
        Err(e) => return err(StatusCode::BAD_GATEWAY, "UPSTREAM_AI_ERROR", &e),
    };
    // 可选: 直接沉淀为学习笔记 (客户端把滚动保存交给 /api/v1/sync)。
    let mut saved_id = Value::Null;
    if body.get("save").and_then(|v| v.as_bool()).unwrap_or(false) {
        if let Some(h) = body.get("highlight") {
            let mut hl: crate::store::highlights_repo::Highlight =
                match serde_json::from_value(h.clone()) {
                    Ok(h) => h,
                    Err(e) => return err(StatusCode::BAD_REQUEST, "BAD_HIGHLIGHT", &e.to_string()),
                };
            hl.user_id = user.clone();
            hl.lang = lang.clone();
            if hl.category.trim().is_empty() {
                hl.category = card
                    .get("category")
                    .and_then(|c| c.as_str())
                    .unwrap_or("note")
                    .to_string();
            }
            if hl.explanation.trim().is_empty() {
                hl.explanation = card
                    .get("explanation")
                    .and_then(|c| c.as_str())
                    .unwrap_or("")
                    .to_string();
            }
            if hl.translation.trim().is_empty() {
                hl.translation = card
                    .get("translation")
                    .and_then(|c| c.as_str())
                    .unwrap_or("")
                    .to_string();
            }
            if hl.context_sentence.trim().is_empty() {
                hl.context_sentence = text.clone();
            }
            if hl.created_at <= 0 {
                hl.created_at = now;
            }
            hl.updated_at = now;
            if let Err(e) =
                crate::store::highlights_repo::HighlightsRepo::new(&state.db).upsert(&hl)
            {
                return err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e);
            }
            saved_id = json!(hl.id);
        }
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "data": { "card": card, "lang": lang, "saved_highlight_id": saved_id }
        })),
    )
        .into_response()
}
