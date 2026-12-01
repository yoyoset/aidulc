//! server/media.rs —— 书包媒体流式直出 (Range)、书包 zip 导入与 .aidu-data 导入导出

use axum::{
    body::Body,
    extract::{Multipart, Path as AxumPath, Query, State},
    http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode},
    response::{IntoResponse, Response},
    Extension, Json,
};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;

use super::ServerState;
use crate::application::audio_transcode_service as ats;
use crate::server::auth::Principal;

const MAX_UPLOAD_BYTES: u64 = 1024 * 1024 * 1024; // 1 GB (与反代 client_max_body_size 一致)

fn guess_content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "opus" => "audio/ogg; codecs=opus",
        "ogg" => "audio/ogg",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

fn safe_join(base: &Path, rel: &str) -> Result<PathBuf, StatusCode> {
    let rel_path = Path::new(rel);
    for comp in rel_path.components() {
        match comp {
            Component::Normal(_) => {}
            _ => return Err(StatusCode::BAD_REQUEST),
        }
    }
    let joined = base.join(rel_path);
    let canon_base = base.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;
    let canon_target = joined.canonicalize().map_err(|_| StatusCode::NOT_FOUND)?;
    if !canon_target.starts_with(&canon_base) || !canon_target.is_file() {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(canon_target)
}

pub async fn serve_book_media(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath((edition_id, rel_path)): AxumPath<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    // P2-1b/c: 媒体按账户可见性放行; 不可见/不存在一律 404, 推书密钥不能读媒体。
    let Ok(user_id) = p.require_user() else {
        return StatusCode::FORBIDDEN.into_response();
    };
    let Some(ed) =
        crate::application::catalog_service::visible_edition(&state.db, user_id, &edition_id)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let pack_dir = PathBuf::from(&ed.pack_dir);
    let source = match safe_join(&pack_dir, &rel_path) {
        Ok(p) => p,
        Err(code) => return code.into_response(),
    };

    // Rev.2 §3.2-3' / §3.4-6: `?fmt=aac` 时服务 opus 的 AAC 缓存; 没转好就插队并回 202,
    // 前端显示"朗读正在转换"后自动重试, 绝不静默无声。
    let wants_aac = query.get("fmt").map(|v| v == "aac").unwrap_or(false);
    let (target, ctype) = if wants_aac {
        let Some(cache) = ats::cache_path(&state.paths.data_dir, &edition_id, &rel_path) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "ok": false,
                    "error": "只有 audio/*.opus 支持 fmt=aac",
                    "error_code": "BAD_REQUEST",
                })),
            )
                .into_response();
        };
        if cache.is_file() {
            (cache, "audio/mp4")
        } else if !state.audio_aac {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(serde_json::json!({
                    "ok": false,
                    "error": "服务端没有可用的 ffmpeg, 无法生成 iPhone 兼容音频",
                    "error_code": "AAC_UNAVAILABLE",
                })),
            )
                .into_response();
        } else {
            super::audio::spawn_file(state.clone(), &edition_id, source, cache);
            return (
                StatusCode::ACCEPTED,
                Json(serde_json::json!({
                    "ok": false,
                    "error": "朗读正在转换, 请稍候",
                    "error_code": "TRANSCODE_PENDING",
                    "retry_after_ms": 1500,
                })),
            )
                .into_response();
        }
    } else {
        (source, guess_content_type(Path::new(&rel_path)))
    };

    // Rev.2 §3.4-4 / R3: 不再手写 Range + `std::fs::read` 整段读入内存。
    // `Range: bytes=0-` 是浏览器播放音频的默认请求 —— 旧实现对 100 MB 音频会把
    // 整个文件塞进内存, 且在 async 线程里做阻塞 IO。ServeFile 用 tokio::fs 流式
    // 返回, 自带 Range / If-Modified-Since / 416。
    let service = tower_http::services::ServeFile::new(&target);
    let mut builder = Request::builder().method(Method::GET).uri("/");
    for (name, value) in headers.iter() {
        if name == header::HOST || name == header::COOKIE || name == header::AUTHORIZATION {
            continue;
        }
        builder = builder.header(name, value);
    }
    let req = match builder.body(Body::empty()) {
        Ok(r) => r,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let resp = match tower::ServiceExt::oneshot(service, req).await {
        Ok(r) => r,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let (mut parts, body) = resp.into_parts();
    // 浏览器按扩展名播放; opus 需要显式 `audio/ogg; codecs=opus` 才能被识别成音频。
    if parts.status == StatusCode::OK || parts.status == StatusCode::PARTIAL_CONTENT {
        if let Ok(v) = HeaderValue::from_str(ctype) {
            parts.headers.insert(header::CONTENT_TYPE, v);
        }
        parts.headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, max-age=31536000, immutable"),
        );
    }
    Response::from_parts(parts, Body::new(body))
}

pub async fn import_book_zip(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    mut multipart: Multipart,
) -> Response {
    // P2-1c: 上传书包是管理动作; 读者与推书密钥都不能写书库。
    if !p.is_admin() {
        return json_error(StatusCode::FORBIDDEN, "上传书包需要管理员账户");
    }
    let tmp_dir = state.paths.data_dir.join("tmp");
    if let Err(e) = tokio::fs::create_dir_all(&tmp_dir).await {
        return json_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("建临时目录失败: {e}"),
        );
    }
    let ts = crate::store::now_ms_for_store();
    let tmp = tmp_dir.join(format!("upload-{ts}.zip"));
    let mut orig_name = String::from("book.zip");
    let mut written = false;

    while let Ok(Some(mut field)) = multipart.next_field().await {
        if field.name() != Some("file") {
            continue;
        }
        if let Some(fn_str) = field.file_name() {
            orig_name = fn_str.to_string();
        }
        // Rev.2 §3.5-2 / R3: 边收边落盘, 不再 `field.bytes()` 整包进内存。
        let mut file = match tokio::fs::File::create(&tmp).await {
            Ok(f) => f,
            Err(e) => {
                return json_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("建临时文件失败: {e}"),
                )
            }
        };
        let mut total: u64 = 0;
        loop {
            match field.chunk().await {
                Ok(Some(chunk)) => {
                    total += chunk.len() as u64;
                    if total > MAX_UPLOAD_BYTES {
                        drop(file);
                        let _ = tokio::fs::remove_file(&tmp).await;
                        return json_error(
                            StatusCode::PAYLOAD_TOO_LARGE,
                            "书包超过 1 GB 上限; 请确认推的是瘦身书包 (不含 audio_raw/checkpoints)",
                        );
                    }
                    if let Err(e) = file.write_all(&chunk).await {
                        drop(file);
                        let _ = tokio::fs::remove_file(&tmp).await;
                        return json_error(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            &format!("写临时文件失败: {e}"),
                        );
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    drop(file);
                    let _ = tokio::fs::remove_file(&tmp).await;
                    return json_error(StatusCode::BAD_REQUEST, &format!("读取上传流失败: {e}"));
                }
            }
        }
        if let Err(e) = file.flush().await {
            drop(file);
            let _ = tokio::fs::remove_file(&tmp).await;
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, &format!("落盘失败: {e}"));
        }
        drop(file);
        written = true;
        break;
    }

    if !written {
        return json_error(StatusCode::BAD_REQUEST, "缺少 file 字段");
    }

    let state_bg = state.clone();
    let zip_bg = tmp.clone();
    let name_bg = orig_name.clone();
    let result =
        tokio::task::spawn_blocking(move || register_uploaded_zip(&state_bg, &zip_bg, &name_bg))
            .await
            .unwrap_or_else(|e| Err(format!("导入任务异常: {e}")));
    let _ = tokio::fs::remove_file(&tmp).await;

    match result {
        Ok(val) => {
            // 导入完成后预转 AAC (Rev.2 §3.4-6): 低优先级单并发, 不阻塞本次响应
            if state.audio_aac {
                if let (Some(eid), Some(pd)) = (
                    val.get("edition_id").and_then(|v| v.as_str()),
                    val.get("pack_dir").and_then(|v| v.as_str()),
                ) {
                    super::audio::spawn_book(state.clone(), eid, Path::new(pd));
                }
            }
            // v43 备料中心: 网页上传同样进流水 (source=web_upload)。
            let edition_id = val.get("edition_id").and_then(|v| v.as_str()).unwrap_or("");
            crate::application::prep_hub_service::log_pack_success(
                &state.db,
                crate::store::prep_ops_repo::SOURCE_WEB_UPLOAD,
                edition_id,
                edition_id,
                serde_json::json!({ "filename": orig_name }),
            );
            Json(serde_json::json!({ "ok": true, "data": val })).into_response()
        }
        Err(e) => {
            crate::application::prep_hub_service::log_ingest(
                &state.db,
                crate::store::prep_ops_repo::SOURCE_WEB_UPLOAD,
                "",
                &orig_name,
                false,
                serde_json::json!({ "filename": orig_name, "error": e }),
            );
            json_error(StatusCode::BAD_REQUEST, &e)
        }
    }
}

fn json_error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(serde_json::json!({ "ok": false, "error": message })),
    )
        .into_response()
}

fn register_uploaded_zip(
    state: &ServerState,
    zip_path: &Path,
    orig_name: &str,
) -> Result<serde_json::Value, String> {
    let base_id = Path::new(orig_name)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "book".into())
        .to_lowercase()
        .replace(|c: char| !c.is_alphanumeric(), "_");
    let base_id = if base_id.trim_matches('_').is_empty() {
        "book".to_string()
    } else {
        base_id
    };

    let repo = crate::store::books_repo::BooksRepo::new(&state.db);
    let mut new_id = base_id.clone();
    let mut n = 1;
    while state.cfg.out_dir.join(&new_id).exists() || repo.get(&new_id).is_some() {
        n += 1;
        new_id = format!("{base_id}_{n}");
    }

    let pack_dir = crate::application::book_transfer_service::import_book_zip(
        zip_path,
        &state.cfg.out_dir,
        &new_id,
    )?;
    let text = std::fs::read_to_string(pack_dir.join("bookpack.json"))
        .map_err(|e| format!("读 bookpack.json 失败: {e}"))?;
    let bookpack: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("bookpack.json JSON 解析失败: {e}"))?;
    crate::domain::bookpack::check_version(&bookpack)?;
    let profile_id = bookpack
        .get("profile")
        .and_then(|p| p.get("id"))
        .and_then(|i| i.as_str())
        .unwrap_or("default")
        .to_string();
    // P2-3: 网页上传与 PUT 推书读同一组 bookpack 声明 (语种/标签/作者), 不再硬编码 en/zh-CN。
    let declared = crate::application::book_ingest_service::PackDeclared::from_bookpack(&bookpack);
    let edition_id = format!("synthetic-source-{new_id}");

    let registered = crate::application::library_service::register_book(
        &state.db,
        edition_id.clone(),
        &pack_dir.to_string_lossy(),
        String::new(),
        new_id.clone(),
        profile_id,
        declared.source_language(),
        declared.target_language(),
        None,
        None,
        None,
    )
    .is_some();
    if !registered {
        // P2-3: 登记失败不能把解压出来的半成品留在磁盘上。
        let _ = std::fs::remove_dir_all(&pack_dir);
        return Err("登记书失败(bookpack.json 缺少必要字段)".into());
    }
    // 元数据/体积写失败只影响展示字段, 书本身已可用; 不回滚整本书, 但错误要能被日志看到。
    if let Err(e) =
        crate::application::book_ingest_service::apply_declared(&state.db, &edition_id, &declared)
    {
        eprintln!("[ingest] 写书包元数据失败 ({edition_id}): {e}");
    }
    let size = crate::application::catalog_service::dir_size(&pack_dir);
    if let Err(e) =
        crate::store::editions_repo::EditionsRepo::new(&state.db).set_pack_size(&edition_id, size)
    {
        eprintln!("[ingest] 记录书包体积失败 ({edition_id}): {e}");
    }

    Ok(serde_json::json!({
        "cancelled": false,
        // 展示用 id (文件名派生); 真正打开/媒体直出用的是 edition_id
        "id": new_id,
        "edition_id": edition_id,
        "pack_dir": pack_dir.to_string_lossy(),
    }))
}

pub async fn export_transfer(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<super::auth::Principal>,
) -> Response {
    // 2.0: 导出只导出**当前登录账户**的数据, 且仅管理员可用 (以前任何令牌都能导出
    // 全家数据, 且固定按 'me' 取数 —— 见 G2)。
    if !p.is_admin() {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "ok": false, "error": "导出需要管理员账户" })),
        )
            .into_response();
    }
    let Some(user) = p.user_id.clone() else {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "ok": false, "error": "推书密钥不能导出个人数据" })),
        )
            .into_response();
    };
    let data = match crate::application::transfer_service::export_aidu_data(&state.db, &user) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "ok": false, "error": e })),
            )
                .into_response();
        }
    };
    let body = serde_json::to_vec_pretty(&data).unwrap_or_default();
    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"aidulc-backup.aidu-data\""),
    );
    (StatusCode::OK, headers, Body::from(body)).into_response()
}

pub async fn import_transfer(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<super::auth::Principal>,
    mut multipart: Multipart,
) -> Response {
    if !p.is_admin() {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "ok": false, "error": "导入需要管理员账户" })),
        )
            .into_response();
    }
    let Some(user) = p.user_id.clone() else {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "ok": false, "error": "推书密钥不能导入个人数据" })),
        )
            .into_response();
    };
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name().unwrap_or("") != "file" {
            continue;
        }
        let Ok(bytes) = field.bytes().await else {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "ok": false, "error": "读取上传文件失败" })),
            )
                .into_response();
        };
        let Ok(backup) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "ok": false, "error": "备份文件不是有效 JSON" })),
            )
                .into_response();
        };
        return match crate::application::transfer_service::import_aidu_data(
            &state.db, &backup, &user,
        ) {
            Ok(summary) => Json(serde_json::json!({ "ok": true, "data": summary })).into_response(),
            Err(e) => (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "ok": false, "error": e })),
            )
                .into_response(),
        };
    }
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({ "ok": false, "error": "缺少 file 字段" })),
    )
        .into_response()
}
