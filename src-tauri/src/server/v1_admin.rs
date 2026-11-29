//! server/v1_admin.rs —— `#/dashboard` 专用管理 API (2.0, 仅 admin 角色)
//!
//! 管**人**(账户 CRUD/重置口令/语言与书库标签)、管**钥**(制片 Ingest Key 签发与吊销)、
//! 管**书的标签**、以及 SQLite 在线热备下载。
//!
//! 权限: 每个 handler 第一行 `require_admin`, 非 admin 一律 403 (前端也会据此重定向)。

use axum::{
    body::Body,
    extract::{Path as AxumPath, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::{json, Value};
use std::sync::Arc;

use super::auth::{self, Principal};
use super::ServerState;
use crate::store::sessions_repo::SessionsRepo;
use crate::store::users_repo::{User, UsersRepo, ROLE_ADMIN};

fn err(status: StatusCode, code: &str, msg: &str) -> Response {
    (
        status,
        Json(json!({ "ok": false, "error": { "code": code, "message": msg } })),
    )
        .into_response()
}

fn require_admin(p: &Principal) -> Option<Response> {
    if p.is_admin() {
        None
    } else {
        Some(err(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "只有管理员账户能使用管理面板",
        ))
    }
}

fn user_json(u: &User) -> Value {
    json!({
        "id": u.id,
        "username": u.username,
        "name": u.name,
        "role": u.role,
        "languages": u.languages,
        "target_lang": u.target_lang,
        "allowed_tags": u.allowed_tags,
        "pin_less": u.pin_less,
        "has_password": !u.password_hash.is_empty(),
        "created_at": u.created_at,
    })
}

pub async fn list_users(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let users: Vec<Value> = UsersRepo::new(&state.db)
        .list()
        .iter()
        .map(user_json)
        .collect();
    (StatusCode::OK, Json(json!({ "ok": true, "data": users }))).into_response()
}

pub async fn create_user(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let username = body
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if username.is_empty() || name.is_empty() {
        return err(
            StatusCode::BAD_REQUEST,
            "BAD_USER",
            "登录名和昵称都不能为空",
        );
    }
    let repo = UsersRepo::new(&state.db);
    if repo.find_by_username(&username).is_some() {
        return err(StatusCode::CONFLICT, "USERNAME_TAKEN", "该登录名已被占用");
    }
    let now = crate::store::now_ms_for_store();
    let id = body
        .get("id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("u-{now}"));
    let mut u = UsersRepo::from_json_value(&id, &body, now);
    u.username = username;
    u.name = name;
    if let Some(pw) = body.get("password").and_then(|v| v.as_str()) {
        if !pw.trim().is_empty() {
            if pw.chars().count() < 6 {
                return err(StatusCode::BAD_REQUEST, "BAD_PASSWORD", "口令至少 6 位");
            }
            u.password_hash = crate::domain::auth_hash::hash_secret(pw.trim());
        }
    }
    if let Err(e) = repo.upsert(&u) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e);
    }
    (
        StatusCode::CREATED,
        Json(json!({ "ok": true, "data": user_json(&u) })),
    )
        .into_response()
}

pub async fn update_user(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let repo = UsersRepo::new(&state.db);
    let Some(mut u) = repo.get(&id) else {
        return err(StatusCode::NOT_FOUND, "NOT_FOUND", "账户不存在");
    };
    if let Some(v) = body.get("name").and_then(|v| v.as_str()) {
        if !v.trim().is_empty() {
            u.name = v.trim().to_string();
        }
    }
    if let Some(v) = body.get("username").and_then(|v| v.as_str()) {
        let v = v.trim();
        if !v.is_empty() && v != u.username {
            if let Some(other) = repo.find_by_username(v) {
                if other.id != u.id {
                    return err(StatusCode::CONFLICT, "USERNAME_TAKEN", "该登录名已被占用");
                }
            }
            u.username = v.to_string();
        }
    }
    if let Some(role) = body.get("role").and_then(|v| v.as_str()) {
        if role == ROLE_ADMIN || role == "user" {
            // 不允许把最后一个管理员降级 (否则没人能进管理面板)。
            if u.role == ROLE_ADMIN && role != ROLE_ADMIN && repo.count_admins() <= 1 {
                return err(
                    StatusCode::BAD_REQUEST,
                    "LAST_ADMIN",
                    "至少保留一个管理员账户",
                );
            }
            u.role = role.to_string();
        }
    }
    if let Some(langs) = body.get("languages").and_then(|v| v.as_array()) {
        let list: Vec<String> = langs
            .iter()
            .filter_map(|x| x.as_str())
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if !list.is_empty() {
            u.languages = list;
        }
    }
    if let Some(t) = body.get("target_lang").and_then(|v| v.as_str()) {
        if !t.trim().is_empty() {
            u.target_lang = t.trim().to_string();
        }
    }
    if let Some(tags) = body.get("allowed_tags").and_then(|v| v.as_array()) {
        u.allowed_tags = tags
            .iter()
            .filter_map(|x| x.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(pl) = body.get("pin_less").and_then(|v| v.as_bool()) {
        u.pin_less = pl;
    }
    if let Some(pw) = body.get("password").and_then(|v| v.as_str()) {
        if !pw.trim().is_empty() {
            if pw.chars().count() < 6 {
                return err(StatusCode::BAD_REQUEST, "BAD_PASSWORD", "口令至少 6 位");
            }
            u.password_hash = crate::domain::auth_hash::hash_secret(pw.trim());
            // 管理员重置口令后该账户所有旧设备会话立即失效。
            let _ = SessionsRepo::new(&state.db)
                .revoke_all_for_user(&u.id, crate::store::now_ms_for_store());
        }
    }
    u.updated_at = crate::store::now_ms_for_store();
    if let Err(e) = repo.upsert(&u) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e);
    }
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "data": user_json(&u) })),
    )
        .into_response()
}

pub async fn delete_user(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let repo = UsersRepo::new(&state.db);
    let Some(u) = repo.get(&id) else {
        return err(StatusCode::NOT_FOUND, "NOT_FOUND", "账户不存在");
    };
    if u.role == ROLE_ADMIN && repo.count_admins() <= 1 {
        return err(
            StatusCode::BAD_REQUEST,
            "LAST_ADMIN",
            "不能删除最后一个管理员",
        );
    }
    match crate::application::users_service::delete_if_empty(&state.db, &id) {
        Ok(()) => {
            let _ = SessionsRepo::new(&state.db)
                .revoke_all_for_user(&id, crate::store::now_ms_for_store());
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "data": { "deleted": id } })),
            )
                .into_response()
        }
        Err(e) => err(StatusCode::BAD_REQUEST, "DELETE_REJECTED", &e),
    }
}

pub async fn list_keys(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let keys: Vec<Value> = SessionsRepo::new(&state.db)
        .list()
        .into_iter()
        .filter(|s| s.kind == crate::store::sessions_repo::KIND_INGEST)
        .map(|s| {
            json!({
                "id": s.id, "name": s.name, "created_at": s.created_at,
                "last_used_at": s.last_used_at, "revoked_at": s.revoked_at,
            })
        })
        .collect();
    (StatusCode::OK, Json(json!({ "ok": true, "data": keys }))).into_response()
}

pub async fn create_key(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let name = body
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("备料台")
        .trim()
        .to_string();
    match auth::issue_ingest_key(&state, &name) {
        Ok(raw) => (
            StatusCode::CREATED,
            Json(json!({ "ok": true, "data": { "token": raw, "name": name } })),
        )
            .into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e),
    }
}

pub async fn revoke_key(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    match SessionsRepo::new(&state.db).revoke(&id, crate::store::now_ms_for_store()) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e),
    }
}

pub async fn update_book(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
    Json(body): Json<Value>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let repo = crate::store::editions_repo::EditionsRepo::new(&state.db);
    if repo.get(&id).is_none() {
        return err(StatusCode::NOT_FOUND, "NOT_FOUND", "书包不存在");
    }
    if let Some(tags) = body.get("tags").and_then(|v| v.as_array()) {
        let list: Vec<String> = tags
            .iter()
            .filter_map(|x| x.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if let Err(e) = repo.set_tags(&id, &list) {
            return err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e);
        }
    }
    if let Some(author) = body.get("author").and_then(|v| v.as_str()) {
        if let Some(mut e) = repo.get(&id) {
            e.author = author.trim().to_string();
            e.updated_at = crate::store::now_ms_for_store();
            if let Err(e2) = repo.upsert(&e) {
                return err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e2);
            }
        }
    }
    match repo.get(&id) {
        Some(e) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "data": { "id": e.id, "tags": e.tags, "author": e.author } })),
        )
            .into_response(),
        None => err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "更新后读取失败",
        ),
    }
}

/// 导出成品书包 (.zip, 含译文/讲解/全量音频/句级时间轴) 供离线保存或迁移。
/// 与备料台推书的 `export_book_zip` 同一实现: 排除 audio_raw/checkpoints 等中间产物。
pub async fn export_book(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let Some(e) = crate::store::editions_repo::EditionsRepo::new(&state.db).get(&id) else {
        return err(StatusCode::NOT_FOUND, "NOT_FOUND", "书包不存在");
    };
    let pack = std::path::PathBuf::from(&e.pack_dir);
    if !pack.is_dir() {
        return err(StatusCode::NOT_FOUND, "PACK_MISSING", "书包目录不存在");
    }
    let safe_title: String = e
        .title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let tmp = state.paths.data_dir.join(format!(
        "export-{}-{}.zip",
        safe_title,
        crate::store::now_ms_for_store()
    ));
    let build = {
        let pack = pack.clone();
        let tmp = tmp.clone();
        tokio::task::spawn_blocking(move || {
            crate::application::book_transfer_service::export_book_zip(&pack, &tmp)
        })
        .await
    };
    match build {
        Ok(Ok(())) => {}
        Ok(Err(e)) => return err(StatusCode::INTERNAL_SERVER_ERROR, "EXPORT_FAILED", &e),
        Err(e) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "EXPORT_FAILED",
                &format!("打包任务异常: {e}"),
            )
        }
    }
    let bytes = match tokio::fs::read(&tmp).await {
        Ok(b) => b,
        Err(e) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "EXPORT_FAILED",
                &e.to_string(),
            )
        }
    };
    let _ = tokio::fs::remove_file(&tmp).await;
    let filename = format!(
        "{}.zip",
        if safe_title.is_empty() {
            "bookpack"
        } else {
            &safe_title
        }
    );
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/zip"),
    );
    if let Ok(v) =
        axum::http::HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
    {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    (StatusCode::OK, headers, Body::from(bytes)).into_response()
}

/// 在线热备: `VACUUM INTO` 一份一致性快照并直接下载 (WAL 下不能直接拷 data.db)。
pub async fn backup(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let tmp = state
        .paths
        .data_dir
        .join(format!("backup-{}.db", crate::store::now_ms_for_store()));
    let result = {
        let conn = state.db.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy().to_string()])
    };
    if let Err(e) = result {
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "BACKUP_FAILED",
            &format!("热备失败: {e}"),
        );
    }
    let bytes = match tokio::fs::read(&tmp).await {
        Ok(b) => b,
        Err(e) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "BACKUP_FAILED",
                &e.to_string(),
            )
        }
    };
    let _ = tokio::fs::remove_file(&tmp).await;
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/octet-stream"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"aidulc-backup.db\"",
            ),
        ],
        Body::from(bytes),
    )
        .into_response()
}
