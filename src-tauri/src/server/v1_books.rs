//! server/v1_books.rs —— `/api/v1/books` 外部契约 (Rev.2 §3.5 / §五, 2026-11-29)
//!
//! `PUT /api/v1/books/{origin_id}` 是备料台一键幂等推书的入口:
//! - `origin_id` = 备料台本机 edition_id (稳定)
//! - `X-Content-SHA256` = 整包摘要; 相同 → 200 `{unchanged:true}`, 零写入
//! - 不同 → 原地替换 pack, **保留服务端 edition_id** (进度/书签/生词出处不丢)
//! - `bookpack` 版本不兼容 → 422 `UNSUPPORTED_BOOKPACK_VERSION`
//!
//! 与 invoke 面不同, v1 用正确的 HTTP 状态码 + `{ok:false,error:{code,message}}`。
//! 所有写路径复用 `book_transfer_service` 与 `store/*_repo.rs`, 不绕过存储所有权。

use axum::{
    body::{Body, Bytes},
    extract::{Path as AxumPath, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio_stream::StreamExt;

use super::acl::{self, Scope};
use super::auth::Principal;
use super::{dispatch_read, ServerState};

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

fn safe_origin(origin: &str) -> Option<String> {
    let out: String = origin
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if out.trim_matches('_').is_empty() || out.len() > 64 {
        None
    } else {
        Some(out)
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
    if safe_origin(&origin_id).is_none() {
        return v1_error(
            StatusCode::BAD_REQUEST,
            "BAD_ORIGIN_ID",
            "origin_id 不能为空或过长",
        );
    }
    let meta = PushMeta::from_headers(&headers);
    let Some(rel_zip) = write_body_to_tmp(&state, body).await else {
        return v1_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "写临时文件失败",
        );
    };
    let (tmp, sha) = rel_zip;

    let cleanup = |p: &PathBuf| {
        let _ = std::fs::remove_file(p);
    };
    if let Some(expected) = headers
        .get("x-content-sha256")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
    {
        if expected != sha {
            cleanup(&tmp);
            return v1_error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "CHECKSUM_MISMATCH",
                "X-Content-SHA256 与收到的内容不一致",
            );
        }
    }

    let state_bg = state.clone();
    let origin_bg = origin_id.clone();
    let sha_bg = sha.clone();
    let tmp_bg = tmp.clone();
    let result = tokio::task::spawn_blocking(move || {
        apply_push(&state_bg, &origin_bg, &sha_bg, &tmp_bg, &meta)
    })
    .await
    .unwrap_or_else(|e| {
        Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL".into(),
            format!("推送任务异常: {e}"),
        ))
    });
    cleanup(&tmp);

    match result {
        Ok((status, data, transcode)) => {
            if state.audio_aac {
                if let Some((id, pack)) = transcode {
                    super::audio::spawn_book(state.clone(), &id, &pack);
                }
            }
            // v43 备料中心: 推书成败都进 ingest_logs (只加一条记录, 不动推书逻辑)。
            let edition_id = data.get("id").and_then(|v| v.as_str()).unwrap_or("");
            crate::application::prep_hub_service::log_pack_success(
                &state.db,
                crate::store::prep_ops_repo::SOURCE_PREP_PUSH,
                &origin_id,
                edition_id,
                json!({ "unchanged": data.get("unchanged"), "replaced": data.get("replaced") }),
            );
            state.emit("library-changed", json!({}));
            (status, Json(json!({ "ok": true, "data": data }))).into_response()
        }
        Err((status, code, message)) => {
            crate::application::prep_hub_service::log_ingest(
                &state.db,
                crate::store::prep_ops_repo::SOURCE_PREP_PUSH,
                &origin_id,
                "",
                false,
                json!({ "code": code, "error": message }),
            );
            v1_error(status, &code, &message)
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
        let chunk: Bytes = match chunk {
            Ok(c) => c,
            Err(_) => {
                let _ = tokio::fs::remove_file(&tmp).await;
                return None;
            }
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

type PushError = (StatusCode, String, String);

/// 推书时可携带的多语种/标签声明 (G7)。请求头优先, bookpack.json 内声明兜底;
/// 都没有时保持 v1 兼容默认 (en / zh-CN / 无标签)。
#[derive(Debug, Clone, Default)]
pub struct PushMeta {
    pub source_language: Option<String>,
    pub target_language: Option<String>,
    pub tags: Vec<String>,
    pub author: Option<String>,
}

impl PushMeta {
    fn from_headers(headers: &HeaderMap) -> Self {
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
        Self {
            source_language: pick("x-source-language").map(|s| s.to_lowercase()),
            target_language: pick("x-target-language"),
            tags,
            author: pick("x-book-author"),
        }
    }

    /// 合并 bookpack.json 里的可选声明 (包内声明弱于请求头, 只在缺项时补)。
    /// P2-3: 与网页上传共用 `PackDeclared` 的键名/去空白规则, 两条入库路径不再各解析一套。
    fn merge_pack(&mut self, text: &str) {
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let d = crate::application::book_ingest_service::PackDeclared::from_bookpack(&v);
        if self.source_language.is_none() {
            self.source_language = d.source_language;
        }
        if self.target_language.is_none() {
            self.target_language = d.target_language;
        }
        if self.author.is_none() {
            self.author = d.author;
        }
        if self.tags.is_empty() {
            self.tags = d.tags;
        }
    }

    fn source(&self) -> String {
        self.source_language.clone().unwrap_or_else(|| "en".into())
    }

    fn target(&self) -> String {
        self.target_language
            .clone()
            .unwrap_or_else(|| "zh-CN".into())
    }
}

fn dir_size(path: &Path) -> i64 {
    let Ok(rd) = std::fs::read_dir(path) else {
        return 0;
    };
    rd.flatten()
        .map(|e| {
            let p = e.path();
            match e.metadata() {
                Ok(m) if m.is_dir() => dir_size(&p),
                Ok(m) => m.len() as i64,
                Err(_) => 0,
            }
        })
        .sum()
}

fn apply_push(
    state: &ServerState,
    origin_id: &str,
    sha: &str,
    zip: &Path,
    meta: &PushMeta,
) -> Result<(StatusCode, Value, Option<(String, PathBuf)>), PushError> {
    let repo = crate::store::editions_repo::EditionsRepo::new(&state.db);
    let existing = repo.find_by_origin(origin_id);

    if let Some(ed) = existing {
        return replace_existing_push(state, ed, origin_id, sha, zip, meta);
    }
    apply_new_push(state, origin_id, sha, zip, meta)
}

/// 已有书包的原地替换 (保留服务端 edition_id, 进度/笔记出处不丢)。
fn replace_existing_push(
    state: &ServerState,
    ed: crate::store::editions_repo::Edition,
    origin_id: &str,
    sha: &str,
    zip: &Path,
    meta: &PushMeta,
) -> Result<(StatusCode, Value, Option<(String, PathBuf)>), PushError> {
    let repo = crate::store::editions_repo::EditionsRepo::new(&state.db);
    let now = crate::store::now_ms_for_store();
    // 内容没变 → 零写入 (重推同一本不该产生任何 IO)
    if ed.content_sha256.as_deref() == Some(sha) {
        return Ok((
            StatusCode::OK,
            json!({
                "id": ed.id, "origin_id": origin_id, "unchanged": true,
                "replaced": false, "layout_changed": false,
            }),
            None,
        ));
    }
    let pack = PathBuf::from(&ed.pack_dir);
    let old_layout = crate::application::book_transfer_service::bookpack_layout(&pack);
    let new_pack = match crate::application::book_transfer_service::replace_book_zip(zip, &pack) {
        Ok(p) => p,
        Err(e) => {
            let code = if e.contains("高于") {
                "UNSUPPORTED_BOOKPACK_VERSION"
            } else {
                "BAD_BOOKPACK"
            };
            return Err((StatusCode::UNPROCESSABLE_ENTITY, code.into(), e));
        }
    };
    // 旧目录延迟清理: 转码/播放可能还开着文件, Windows 上直接删会失败
    let old_pack = pack.clone();
    std::thread::spawn(move || {
        crate::application::book_transfer_service::cleanup_old_pack(&old_pack);
    });
    let new_layout = crate::application::book_transfer_service::bookpack_layout(&new_pack);
    let text = std::fs::read_to_string(new_pack.join("bookpack.json")).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            "BAD_BOOKPACK".into(),
            e.to_string(),
        )
    })?;
    let (title, chapters, failed) = crate::application::library_service::parse_bookpack_meta(&text)
        .ok_or((
            StatusCode::BAD_REQUEST,
            "BAD_BOOKPACK".into(),
            "bookpack.json 缺少必要字段".into(),
        ))?;
    let profile_id = bookpack_profile(&text);
    let mut meta = meta.clone();
    meta.merge_pack(&text);
    let pack_size = dir_size(&new_pack);
    let mut updated = ed;
    updated.title = title;
    updated.profile_id = profile_id;
    updated.pack_dir = new_pack.to_string_lossy().to_string();
    updated.chapter_count = chapters;
    updated.failed_count = failed;
    updated.status = if failed > 0 { "partial" } else { "ready" }.into();
    updated.origin_id = Some(origin_id.to_string());
    updated.content_sha256 = Some(sha.to_string());
    updated.source_language = meta.source();
    updated.target_language = meta.target();
    if !meta.author.clone().unwrap_or_default().is_empty() {
        updated.author = meta.author.clone().unwrap_or_default();
    }
    // 管理台手工打的标签在同书重推时自动保留并合并。
    for tag in &meta.tags {
        if !updated.tags.iter().any(|t| t == tag) {
            updated.tags.push(tag.clone());
        }
    }
    updated.pack_size_bytes = pack_size;
    updated.updated_at = now;
    repo.upsert(&updated)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL".into(), e))?;
    // 书包内容变了, 旧 AAC 缓存作废; 由异步侧重新排预转
    crate::application::audio_transcode_service::remove_edition_cache(
        &state.paths.data_dir,
        &updated.id,
    );
    let layout_changed = old_layout.0 != new_layout.0 || old_layout.1 != new_layout.1;
    let data = json!({
        "id": updated.id, "origin_id": origin_id, "unchanged": false,
        "replaced": true, "layout_changed": layout_changed,
    });
    return Ok((StatusCode::OK, data, Some((updated.id.clone(), new_pack))));
}

/// 新书包入库 (无 origin 冲突时的首次推送)。
fn apply_new_push(
    state: &ServerState,
    origin_id: &str,
    sha: &str,
    zip: &Path,
    meta: &PushMeta,
) -> Result<(StatusCode, Value, Option<(String, PathBuf)>), PushError> {
    let repo = crate::store::editions_repo::EditionsRepo::new(&state.db);
    let now = crate::store::now_ms_for_store();
    let new_id = format!(
        "push-{}",
        safe_origin(origin_id).unwrap_or_else(|| "book".into())
    );
    if repo.get(&new_id).is_some() {
        return Err((
            StatusCode::CONFLICT,
            "ID_CONFLICT".into(),
            "服务端已有同名 push 书包".into(),
        ));
    }
    let pack = crate::application::book_transfer_service::import_book_zip(
        zip,
        &state.cfg.out_dir,
        &new_id,
    )
    .map_err(|e| {
        let code = if e.contains("高于") {
            "UNSUPPORTED_BOOKPACK_VERSION"
        } else {
            "BAD_BOOKPACK"
        };
        (StatusCode::UNPROCESSABLE_ENTITY, code.into(), e)
    })?;
    let text = std::fs::read_to_string(pack.join("bookpack.json")).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            "BAD_BOOKPACK".into(),
            e.to_string(),
        )
    })?;
    let profile_id = bookpack_profile(&text);
    let mut meta = meta.clone();
    meta.merge_pack(&text);
    if crate::application::library_service::register_book(
        &state.db,
        new_id.clone(),
        &pack.to_string_lossy(),
        String::new(),
        new_id.clone(),
        profile_id,
        meta.source(),
        meta.target(),
        None,
        None,
        None,
    )
    .is_none()
    {
        let _ = std::fs::remove_dir_all(&pack);
        return Err((
            StatusCode::BAD_REQUEST,
            "BAD_BOOKPACK".into(),
            "bookpack.json 缺少必要字段".into(),
        ));
    }
    repo.set_origin_sha(&new_id, origin_id, sha, now)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL".into(), e))?;
    // 标签/作者/体积 (register_book 不带这些 v41 新字段)。
    if !meta.tags.is_empty() {
        let _ = repo.set_tags(&new_id, &meta.tags);
    }
    if let Some(a) = meta.author.clone().filter(|a| !a.is_empty()) {
        if let Some(mut e) = repo.get(&new_id) {
            e.author = a;
            let _ = repo.upsert(&e);
        }
    }
    let _ = repo.set_pack_size(&new_id, dir_size(&pack));
    Ok((
        StatusCode::CREATED,
        json!({
            "id": new_id, "origin_id": origin_id, "unchanged": false,
            "replaced": false, "layout_changed": false,
        }),
        Some((new_id.clone(), pack.clone())),
    ))
}

fn bookpack_profile(text: &str) -> String {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| {
            v.get("profile")
                .and_then(|p| p.get("id"))
                .and_then(|i| i.as_str())
                .map(String::from)
        })
        .unwrap_or_else(|| "default".into())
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
