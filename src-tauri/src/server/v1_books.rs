//! server/v1_books.rs —— `/api/v1/books` 外部契约 (Rev.2 §3.5 / §五, 2026-11-29)
//!
//! 只负责 HTTP 路由、鉴权、请求头解析、流式写临时文件与响应封装;
//! 核心推书入库/原地替换逻辑在 `application::book_push_service`。

use axum::{
    body::{Body, Bytes},
    extract::{Path as AxumPath, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio_stream::StreamExt;

use super::acl::{self, Scope};
use super::auth::Principal;
use super::{dispatch_read, ServerState};
use crate::application::book_push_service::{self, PushFailure, PushMeta};

const MAX_PUSH_BYTES: u64 = 1024 * 1024 * 1024; // 1 GB, 与反代上限一致

fn v1_error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({ "ok": false, "error": { "code": code, "message": message } })),
    )
        .into_response()
}

fn can_push(scope: Scope) -> bool {
    matches!(scope, Scope::Admin | Scope::Push)
}

fn push_meta_from_headers(headers: &HeaderMap) -> PushMeta {
    let pick = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let tags = pick("x-book-tags")
        .map(|s| {
            s.split(',')
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default();
    PushMeta {
        source_language: pick("x-source-language").map(|s| s.to_lowercase()),
        target_language: pick("x-target-language"),
        tags,
        author: pick("x-book-author"),
    }
}

/// `GET /api/v1/books/:id` —— 单本书详情 (P2-2c)。不返回完整 bookpack, 不含内部字段;
/// 不可见/不存在统一 404 (与 catalog/bundle 同一可见性策略)。
pub async fn get_book(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    let Ok(user_id) = p.require_user() else {
        return v1_error(StatusCode::FORBIDDEN, "FORBIDDEN", "推书密钥不能读详情");
    };
    let Some(e) = crate::application::catalog_service::visible_edition(&state.db, user_id, &id)
    else {
        return v1_error(StatusCode::NOT_FOUND, "NOT_FOUND", "书包不存在");
    };
    let meta = crate::application::catalog_service::resolve_meta(
        &state.db,
        &state.paths.data_dir,
        state.audio_aac,
        &e,
    );
    let reading = crate::store::reading_repo::ReadingRepo::new(&state.db).get(user_id, &id);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "data": crate::application::catalog_service::catalog_dto(&e, reading.as_ref(), meta),
        })),
    )
        .into_response()
}

pub async fn put_book(
    State(state): State<Arc<ServerState>>,
    Extension(principal): Extension<Principal>,
    AxumPath(origin_id): AxumPath<String>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if !can_push(principal.scope) {
        return v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "需要 push 或 admin 作用域的令牌",
        );
    }
    if book_push_service::safe_origin(&origin_id).is_none() {
        return v1_error(
            StatusCode::BAD_REQUEST,
            "BAD_ORIGIN_ID",
            "origin_id 不能为空或过长",
        );
    }
    let meta = push_meta_from_headers(&headers);
    let Some((tmp, sha)) = write_body_to_tmp(&state, body).await else {
        return v1_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "写临时文件失败",
        );
    };
    if let Some(expected) = headers
        .get("x-content-sha256")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
    {
        if expected != sha {
            let _ = std::fs::remove_file(&tmp);
            return v1_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "CHECKSUM_MISMATCH",
                "X-Content-SHA256 与收到的内容不一致",
            );
        }
    }
    let result = run_push_blocking(&state, &origin_id, &sha, &tmp, &meta).await;
    let _ = std::fs::remove_file(&tmp);
    respond_push(&state, &origin_id, result)
}

async fn run_push_blocking(
    state: &Arc<ServerState>,
    origin_id: &str,
    sha: &str,
    tmp: &PathBuf,
    meta: &PushMeta,
) -> Result<book_push_service::PushOutcome, PushFailure> {
    let state_bg = state.clone();
    let origin_bg = origin_id.to_string();
    let sha_bg = sha.to_string();
    let tmp_bg = tmp.clone();
    let meta_bg = meta.clone();
    tokio::task::spawn_blocking(move || {
        book_push_service::apply_push(
            &state_bg.db,
            &state_bg.paths.data_dir,
            &state_bg.cfg.out_dir,
            &origin_bg,
            &sha_bg,
            &tmp_bg,
            &meta_bg,
        )
    })
    .await
    .unwrap_or_else(|e| {
        Err(PushFailure {
            status: 500,
            code: "INTERNAL".into(),
            message: format!("推送任务异常: {e}"),
        })
    })
}

fn respond_push(
    state: &Arc<ServerState>,
    origin_id: &str,
    result: Result<book_push_service::PushOutcome, PushFailure>,
) -> Response {
    match result {
        Ok(out) => {
            if state.audio_aac {
                if let Some((id, pack)) = out.transcode {
                    super::audio::spawn_book(state.clone(), &id, &pack);
                }
            }
            // v43 备料中心: 推书成败都进 ingest_logs (只加一条记录, 不动推书逻辑)。
            let edition_id = out.data.get("id").and_then(|v| v.as_str()).unwrap_or("");
            crate::application::prep_hub_service::log_pack_success(
                &state.db,
                crate::store::prep_ops_repo::SOURCE_PREP_PUSH,
                origin_id,
                edition_id,
                json!({ "unchanged": out.data.get("unchanged"), "replaced": out.data.get("replaced") }),
            );
            state.emit("library-changed", json!({}));
            let status = StatusCode::from_u16(out.status).unwrap_or(StatusCode::OK);
            (status, Json(json!({ "ok": true, "data": out.data }))).into_response()
        }
        Err(f) => {
            crate::application::prep_hub_service::log_ingest(
                &state.db,
                crate::store::prep_ops_repo::SOURCE_PREP_PUSH,
                origin_id,
                "",
                false,
                json!({ "code": f.code, "error": f.message }),
            );
            let status =
                StatusCode::from_u16(f.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            v1_error(status, &f.code, &f.message)
        }
    }
}

/// 边收边写临时文件, 同时算 sha256; 超上限立即中止。
/// 返回 (临时文件, sha hex)。失败返回 None 并已清理。
async fn write_body_to_tmp(state: &ServerState, body: Body) -> Option<(PathBuf, String)> {
    let tmp_dir = state.paths.data_dir.join("tmp");
    if tokio::fs::create_dir_all(&tmp_dir).await.is_err() {
        return None;
    }
    let ts = crate::store::now_ms_for_store();
    let tmp = tmp_dir.join(format!("push-{ts}-{}.zip", std::process::id()));
    let mut file = tokio::fs::File::create(&tmp).await.ok()?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let Ok(chunk): Result<Bytes, _> = chunk else {
            let _ = tokio::fs::remove_file(&tmp).await;
            return None;
        };
        total += chunk.len() as u64;
        if total > MAX_PUSH_BYTES {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp).await;
            return None;
        }
        hasher.update(&chunk);
        if file.write_all(&chunk).await.is_err() {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp).await;
            return None;
        }
    }
    if file.flush().await.is_err() {
        drop(file);
        let _ = tokio::fs::remove_file(&tmp).await;
        return None;
    }
    drop(file);
    let sha = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    Some((tmp, sha))
}

pub async fn list_books(
    State(state): State<Arc<ServerState>>,
    Extension(principal): Extension<Principal>,
) -> Response {
    if !acl::allows(principal.scope, acl::Access::Reader) {
        return v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "push 令牌不能读取阅读数据",
        );
    }
    let Ok(user) = principal.require_user() else {
        return v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "push 令牌不能读取阅读数据",
        );
    };
    match dispatch_read::edition_list_json(&state, user) {
        Ok(v) => (StatusCode::OK, Json(json!({ "ok": true, "data": v }))).into_response(),
        Err(e) => v1_error(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e),
    }
}

/// 制片端/Colab 推书前的查重摘要 (G4): 只含书目身份信息, 不含任何个人数据。
pub async fn manifest(
    State(state): State<Arc<ServerState>>,
    Extension(principal): Extension<Principal>,
) -> Response {
    if !can_push(principal.scope) {
        return v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "需要 push 或 admin 作用域的令牌",
        );
    }
    let list: Vec<Value> = crate::store::editions_repo::EditionsRepo::new(&state.db)
        .list()
        .into_iter()
        .map(|e| {
            json!({
                "id": e.id,
                "origin_id": e.origin_id,
                "title": e.title,
                "author": e.author,
                "source_language": e.source_language,
                "target_language": e.target_language,
                "tags": e.tags,
                "content_sha256": e.content_sha256,
                "pack_size_bytes": e.pack_size_bytes,
                "chapter_count": e.chapter_count,
            })
        })
        .collect();
    (StatusCode::OK, Json(json!({ "ok": true, "data": list }))).into_response()
}

pub async fn delete_book(
    State(state): State<Arc<ServerState>>,
    Extension(principal): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if principal.scope != Scope::Admin {
        return v1_error(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "删除书包需要 admin 作用域",
        );
    }
    let editions = crate::store::editions_repo::EditionsRepo::new(&state.db);
    let Some(ed) = editions.get(&id) else {
        return v1_error(StatusCode::NOT_FOUND, "NOT_FOUND", "书包不存在");
    };
    let state_bg = state.clone();
    let id_bg = id.clone();
    let res = tokio::task::spawn_blocking(move || {
        let packs =
            crate::application::library_asset_service::delete_edition(&state_bg.db, &id_bg)?;
        for p in &packs {
            state_bg.bookpack_cache.invalidate(p);
            let _ = std::fs::remove_dir_all(p);
        }
        crate::application::audio_transcode_service::remove_edition_cache(
            &state_bg.paths.data_dir,
            &id_bg,
        );
        Ok::<(), String>(())
    })
    .await
    .unwrap_or_else(|e| Err(format!("删除任务异常: {e}")));
    match res {
        Ok(()) => {
            state.emit("library-changed", json!({}));
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "data": { "deleted": true, "id": ed.id } })),
            )
                .into_response()
        }
        Err(e) => v1_error(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e),
    }
}
