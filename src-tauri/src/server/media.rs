//! server/media.rs —— 书包媒体流式直出 (Range)、书包 zip 导入与 .aidu-data 导入导出

use axum::{
    body::Body,
    extract::{Multipart, Path as AxumPath, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use super::ServerState;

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

fn parse_range(header_val: &str, total: u64) -> Option<(u64, u64)> {
    let spec = header_val.strip_prefix("bytes=")?;
    let (s, e) = spec.split_once('-')?;
    let start: u64 = s.parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if e.is_empty() {
        total - 1
    } else {
        e.parse::<u64>().ok()?.min(total - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

pub async fn serve_book_media(
    State(state): State<Arc<ServerState>>,
    AxumPath((edition_id, rel_path)): AxumPath<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let editions = crate::store::editions_repo::EditionsRepo::new(&state.db);
    let Some(ed) = editions.get(&edition_id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let pack_dir = PathBuf::from(&ed.pack_dir);
    let target = match safe_join(&pack_dir, &rel_path) {
        Ok(p) => p,
        Err(code) => return code.into_response(),
    };
    let Ok(mut file) = std::fs::File::open(&target) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    let ctype = guess_content_type(&target);

    if let Some(range_str) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        if let Some((start, end)) = parse_range(range_str, total) {
            let len = end - start + 1;
            let mut buf = vec![0u8; len as usize];
            if file.seek(SeekFrom::Start(start)).is_err() || file.read_exact(&mut buf).is_err() {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
            let mut resp_headers = HeaderMap::new();
            resp_headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(ctype));
            resp_headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            if let Ok(cr) = HeaderValue::from_str(&format!("bytes {start}-{end}/{total}")) {
                resp_headers.insert(header::CONTENT_RANGE, cr);
            }
            return (StatusCode::PARTIAL_CONTENT, resp_headers, Body::from(buf)).into_response();
        }
    }

    let Ok(bytes) = std::fs::read(&target) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(ctype));
    resp_headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    (StatusCode::OK, resp_headers, Body::from(bytes)).into_response()
}

pub async fn import_book_zip(
    State(state): State<Arc<ServerState>>,
    mut multipart: Multipart,
) -> Response {
    let mut tmp_zip: Option<PathBuf> = None;
    let mut orig_name = String::from("book.zip");

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("");
        if name != "file" {
            continue;
        }
        if let Some(fn_str) = field.file_name() {
            orig_name = fn_str.to_string();
        }
        let Ok(bytes) = field.bytes().await else {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "ok": false, "error": "读取上传文件失败" })),
            )
                .into_response();
        };
        let ts = crate::store::now_ms_for_store();
        let tmp = state.paths.data_dir.join(format!("upload-{ts}.zip"));
        if let Err(e) = std::fs::write(&tmp, &bytes) {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "ok": false, "error": format!("写临时文件失败: {e}") })),
            )
                .into_response();
        }
        tmp_zip = Some(tmp);
        break;
    }

    let Some(zip_path) = tmp_zip else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": "缺少 file 字段" })),
        )
            .into_response();
    };

    let result = register_uploaded_zip(&state, &zip_path, &orig_name);
    let _ = std::fs::remove_file(&zip_path);
    match result {
        Ok(val) => Json(serde_json::json!({ "ok": true, "data": val })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": e })),
        )
            .into_response(),
    }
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

    crate::application::library_service::register_book(
        &state.db,
        format!("synthetic-source-{new_id}"),
        &pack_dir.to_string_lossy(),
        String::new(),
        new_id.clone(),
        profile_id,
        "en".into(),
        "zh-CN".into(),
        None,
        None,
        None,
    )
    .ok_or("登记书失败(bookpack.json 缺少必要字段)")?;

    Ok(serde_json::json!({
        "cancelled": false,
        "id": new_id,
        "pack_dir": pack_dir.to_string_lossy(),
    }))
}

pub async fn export_transfer(State(state): State<Arc<ServerState>>) -> Response {
    let data = match crate::application::transfer_service::export_aidu_data(&state.db) {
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
    mut multipart: Multipart,
) -> Response {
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
        return match crate::application::transfer_service::import_aidu_data(&state.db, &backup) {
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
