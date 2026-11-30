//! server/v1_admin_books.rs —— 管理端「书」的操作: 标签、导出、存储 (P2-6 / P2-7)
//!
//! 从 v1_admin.rs 拆出: 那边继续负责「人」(账户/密钥/热备), 这里负责「书」。
//! 权限口径不变: 每个 handler 第一行 `require_admin`。

use axum::{
    body::Body,
    extract::{Path as AxumPath, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::{json, Value};
use std::sync::Arc;

use super::auth::Principal;
use super::v1_admin::{err, require_admin};
use super::ServerState;

pub async fn list_book_tags(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let rows = crate::store::editions_repo::EditionsRepo::new(&state.db).tag_counts();
    let tags: Vec<Value> = rows
        .iter()
        .map(|(tag, count)| json!({ "tag": tag, "books": count }))
        .collect();
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "data": { "tags": tags } })),
    )
        .into_response()
}

/// `POST /api/v1/admin/books/batch-tags` —— 批量 add/remove/replace。
/// 先校验全部 id, 再单事务应用; 未知 id 全失败, 不做部分成功。
/// 返回 `{updated, books:[{id,tags}], removed_tags}` —— removed_tags 供前端提示
/// "移除后可能对受限账户隐藏这些书"。
pub async fn batch_book_tags(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let op = body.get("op").and_then(|v| v.as_str()).unwrap_or("add");
    let ids: Vec<String> = body
        .get("ids")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let tags: Vec<String> = body
        .get("tags")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return err(StatusCode::BAD_REQUEST, "BAD_REQUEST", "ids 不能为空");
    }
    if tags.is_empty() && op != "remove" {
        return err(StatusCode::BAD_REQUEST, "BAD_REQUEST", "tags 不能为空");
    }
    let repo = crate::store::editions_repo::EditionsRepo::new(&state.db);
    // 未知 id → 404, 且不写任何一本 (repo 先全量校验)。
    match repo.apply_tag_operation(op, &ids, &tags) {
        Ok(books) => {
            state.emit("library-changed", json!({}));
            let out: Vec<Value> = books
                .iter()
                .map(|e| json!({ "id": e.id, "tags": e.tags }))
                .collect();
            let removed = if op.eq_ignore_ascii_case("remove") {
                tags.clone()
            } else {
                Vec::<String>::new()
            };
            (
                StatusCode::OK,
                Json(json!({ "ok": true, "data": {
                    "updated": out.len(),
                    "books": out,
                    "removed_tags": removed,
                } })),
            )
                .into_response()
        }
        Err(e) if e.contains("书包不存在") => err(StatusCode::NOT_FOUND, "NOT_FOUND", &e),
        Err(e) => err(StatusCode::BAD_REQUEST, "BAD_REQUEST", &e),
    }
}

/// `GET /api/v1/admin/books/:id` —— 管理端单书详情 (P2-2c)。
/// 管理员视角可见全部; 返回 catalog DTO + `origin_id` (排障/推书幂等对照用),
/// 仍不下发 `pack_dir` 等服务器内部路径。
pub async fn get_book_admin(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let Some(user_id) = p.user_id.as_deref() else {
        return err(StatusCode::FORBIDDEN, "FORBIDDEN", "需要管理员账户");
    };
    let Some(viewer) =
        crate::application::catalog_service::Viewer::for_management(&state.db, user_id)
    else {
        return err(StatusCode::NOT_FOUND, "NOT_FOUND", "书包不存在");
    };
    let Some(e) = crate::store::editions_repo::EditionsRepo::new(&state.db).get(&id) else {
        return err(StatusCode::NOT_FOUND, "NOT_FOUND", "书包不存在");
    };
    if !viewer.can_view(&e) {
        return err(StatusCode::NOT_FOUND, "NOT_FOUND", "书包不存在");
    }
    let meta = crate::application::catalog_service::resolve_meta(
        &state.db,
        &state.paths.data_dir,
        state.audio_aac,
        &e,
    );
    // 管理端看的是书目资产, 不带某个读者的进度 (进度是 per-user, 不在这里猜)。
    let mut dto = crate::application::catalog_service::catalog_dto(&e, None, meta);
    if let Some(obj) = dto.as_object_mut() {
        obj.insert("origin_id".into(), json!(e.origin_id));
    }
    (StatusCode::OK, Json(json!({ "ok": true, "data": dto }))).into_response()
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
        Some(e) => {
            // P2-6: 标签影响可见性, 单本 PATCH 也要让其它客户端刷新书单。
            state.emit("library-changed", json!({}));
            (
                StatusCode::OK,
                Json(
                    json!({ "ok": true, "data": { "id": e.id, "tags": e.tags, "author": e.author } }),
                ),
            )
                .into_response()
        }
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
    let file = match tokio::fs::File::open(&tmp).await {
        Ok(f) => f,
        Err(e) => {
            return err(
                StatusCode::INTERNAL_SERVER_ERROR,
                "EXPORT_FAILED",
                &e.to_string(),
            )
        }
    };
    let len = file.metadata().await.map(|m| m.len()).unwrap_or(0);
    let filename = format!(
        "{}.zip",
        if safe_title.is_empty() {
            "bookpack"
        } else {
            &safe_title
        }
    );
    // P2-7: 分块流式回传 —— 200 MB 书包不再整包读进内存; 流结束 (或客户端断开)
    // 后由发送任务删除临时 zip, 避免 data_dir 里堆导出残留。
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<axum::body::Bytes, std::io::Error>>(4);
    let tmp_for_task = tmp.clone();
    tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        let mut f = file;
        let mut buf = vec![0u8; 1024 * 1024];
        loop {
            match f.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    if tx
                        .send(Ok(axum::body::Bytes::copy_from_slice(&buf[..n])))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e)).await;
                    break;
                }
            }
        }
        let _ = tokio::fs::remove_file(&tmp_for_task).await;
    });
    let resp = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(header::CONTENT_LENGTH, len)
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        );
    match resp.body(Body::from_stream(
        tokio_stream::wrappers::ReceiverStream::new(rx),
    )) {
        Ok(r) => r,
        Err(e) => err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "EXPORT_FAILED",
            &e.to_string(),
        ),
    }
}

/// `GET /api/v1/admin/storage` —— 真实存储用量。
/// 共享 pack_dir 只计一次 (按目录去重), 每本书的 bytes 标注 shared; 磁盘剩余
/// 读不到时返回 `disk_free_bytes: 0` + `disk_free_known:false`, 不伪造数字。
pub async fn storage(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let editions = crate::store::editions_repo::EditionsRepo::new(&state.db).list();
    let mut seen: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
    let mut books = Vec::with_capacity(editions.len());
    let mut total = 0i64;
    for e in &editions {
        if e.pack_dir.is_empty() {
            books.push(json!({
                "id": e.id, "title": e.title, "bytes": 0,
                "pack_present": false, "shared": false,
            }));
            continue;
        }
        let bytes = if let Some(b) = seen.get(&e.pack_dir) {
            *b
        } else {
            let b =
                crate::application::catalog_service::dir_size(std::path::Path::new(&e.pack_dir));
            seen.insert(e.pack_dir.clone(), b);
            total += b;
            b
        };
        books.push(json!({
            "id": e.id,
            "title": e.title,
            "bytes": bytes,
            "pack_present": std::path::Path::new(&e.pack_dir).is_dir(),
            "shared": editions.iter().filter(|x| x.pack_dir == e.pack_dir).count() > 1,
        }));
    }
    let data_dir = state.paths.data_dir.to_string_lossy().to_string();
    let free = crate::infrastructure::downloader::disk_free_bytes(&data_dir);
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "data": {
            "total_bytes": total,
            "shared_pack_dirs": seen.len(),
            "disk_free_bytes": free,
            "disk_free_known": free > 0,
            "books": books,
        } })),
    )
        .into_response()
}
