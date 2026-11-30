//! server/v1_catalog.rs —— 按账户下发的书单与整书离线包清单 (2.0)
//!
//! `GET /api/v1/catalog`
//!   按当前账户的 `languages` + `allowed_tags` 过滤, 带封面/体积/`content_sha256`/
//!   `aac_status` 与该账户自己的阅读进度 (G1: 进度/上次打开时间都来自 reading_state)。
//!
//! `GET /api/v1/books/:id/bundle`
//!   客户端"离线下载"用: 内联 bookpack.json + 音频/封面文件清单 (URL + 字节数)。
//!   `?audio=aac` 时音频 URL 走服务端转码缓存 (`?fmt=aac`) —— iOS Safari 18.4 以下
//!   不解 Opus (G11)。

use axum::{
    extract::{Path as AxumPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use super::auth::Principal;
use super::ServerState;
use crate::store::editions_repo::Edition;
use crate::store::reading_repo::ReadingRepo;
use crate::store::users_repo::UsersRepo;

fn err(status: StatusCode, code: &str, msg: &str) -> Response {
    (
        status,
        Json(json!({ "ok": false, "error": { "code": code, "message": msg } })),
    )
        .into_response()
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

/// 账户能看到这本书吗: 语种命中 + 标签白名单 (空白名单 = 该语种全部可见)。
/// 2026-11-30 (P2-1a): 统一到 `application::catalog_service::reader_can_view`,
/// 这里保留薄包装, 避免各入口各写一份规则。
pub fn book_visible(e: &Edition, languages: &[String], allowed_tags: &[String]) -> bool {
    crate::application::catalog_service::reader_can_view(e, languages, allowed_tags)
}

fn catalog_entry(state: &ServerState, e: &Edition, user_id: &str) -> Value {
    use crate::application::catalog_service::{catalog_dto, resolve_meta};
    let meta = resolve_meta(&state.db, &state.paths.data_dir, state.audio_aac, e);
    let reading = ReadingRepo::new(&state.db).get(user_id, &e.id);
    catalog_dto(e, reading.as_ref(), meta)
}

pub async fn get_catalog(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
) -> Response {
    let Ok(user_id) = p.require_user() else {
        return err(StatusCode::FORBIDDEN, "FORBIDDEN", "推书密钥不能读书单");
    };
    let Some(user) = UsersRepo::new(&state.db).get(user_id) else {
        return err(StatusCode::UNAUTHORIZED, "AUTH_REQUIRED", "账户不存在");
    };
    let editions = crate::store::editions_repo::EditionsRepo::new(&state.db).list();
    // 体积缺值的书顺手补一次 (存量书 v41 迁移已补; 这里兜底新写入路径漏掉的)。
    let books: Vec<Value> = editions
        .iter()
        .filter(|e| book_visible(e, &user.languages, &user.allowed_tags))
        .map(|e| catalog_entry(&state, e, user_id))
        .collect();
    let _ = dir_size; // 体型计算保留给管理面板/离线包清单复用
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "data": {
                "languages": user.languages,
                "target_lang": user.target_lang,
                "allowed_tags": user.allowed_tags,
                "books": books,
            }
        })),
    )
        .into_response()
}

fn rel_files(base: &Path, sub: &str) -> Vec<(String, i64)> {
    let dir = base.join(sub);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, i64)> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            if !m.is_file() {
                return None;
            }
            Some((
                format!("{sub}/{}", e.file_name().to_string_lossy()),
                m.len() as i64,
            ))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub async fn get_bundle(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let Ok(user_id) = p.require_user() else {
        return err(StatusCode::FORBIDDEN, "FORBIDDEN", "推书密钥不能读离线包");
    };
    let Some(user) = UsersRepo::new(&state.db).get(user_id) else {
        return err(StatusCode::UNAUTHORIZED, "AUTH_REQUIRED", "账户不存在");
    };
    let Some(e) = crate::store::editions_repo::EditionsRepo::new(&state.db).get(&id) else {
        return err(StatusCode::NOT_FOUND, "NOT_FOUND", "书包不存在");
    };
    if !book_visible(&e, &user.languages, &user.allowed_tags) {
        // P2-1b: 隐藏书对外表现为“不存在”, 不再用 403 泄露“这本书存在”。
        return err(StatusCode::NOT_FOUND, "NOT_FOUND", "书包不存在");
    }
    let pack = Path::new(&e.pack_dir);
    let Ok(text) = std::fs::read_to_string(pack.join("bookpack.json")) else {
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "读 bookpack.json 失败",
        );
    };
    let bookpack: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let wants_aac = q.get("audio").map(|v| v == "aac").unwrap_or(false);
    let aac_status =
        crate::application::audio_transcode_service::aac_status(&state.paths.data_dir, &e.id, pack);
    let use_aac =
        wants_aac && (aac_status == "ready" || aac_status == "bundled") && state.audio_aac;
    let mut files: Vec<Value> = Vec::new();
    for sub in ["images", "covers", "assets"] {
        for (rel, bytes) in rel_files(pack, sub) {
            files.push(json!({
                "path": rel,
                "url": format!("/api/books/{}/media/{}", e.id, rel),
                "bytes": bytes,
                "required": true,
            }));
        }
    }
    for (rel, bytes) in rel_files(pack, "audio") {
        let url = if use_aac {
            format!("/api/books/{}/media/{}?fmt=aac", e.id, rel)
        } else {
            format!("/api/books/{}/media/{}", e.id, rel)
        };
        files.push(
            json!({ "path": rel, "url": url, "bytes": bytes, "audio": true, "required": true }),
        );
    }
    // P2-5: 根目录封面 (cover.jpg/png/webp) 与 audio_aac (若打包内自带) 也要进清单,
    // 否则离线书架只能显示占位块 / AAC-only 设备离线无声。
    if let Ok(rd) = std::fs::read_dir(pack) {
        for entry in rd.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let is_cover = name.to_lowercase().starts_with("cover")
                && matches!(
                    p.extension()
                        .and_then(|x| x.to_str())
                        .unwrap_or("")
                        .to_lowercase()
                        .as_str(),
                    "jpg" | "jpeg" | "png" | "webp"
                );
            let Ok(m) = entry.metadata() else { continue };
            if is_cover && m.is_file() {
                files.push(json!({
                    "path": name,
                    "url": format!("/api/books/{}/media/{}", e.id, name),
                    "bytes": m.len() as i64,
                    "required": true,
                }));
            }
        }
    }
    let has_bundled_aac = pack.join("audio_aac").is_dir();
    if has_bundled_aac {
        for (rel, bytes) in rel_files(pack, "audio_aac") {
            files.push(json!({
                "path": rel,
                "url": format!("/api/books/{}/media/{}", e.id, rel),
                "bytes": bytes,
                "audio": true,
                "aac": true,
                "required": true,
            }));
        }
    }
    let total: i64 = files
        .iter()
        .filter_map(|f| f.get("bytes").and_then(|b| b.as_i64()))
        .sum();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "data": {
                "id": e.id,
                "content_sha256": e.content_sha256,
                "hash": e.content_sha256,
                "source_language": e.source_language,
                "target_language": e.target_language,
                "tags": e.tags,
                "aac_status": aac_status,
                "audio_variant": if use_aac { "aac" } else { "opus" },
                "has_bundled_aac": has_bundled_aac,
                "bookpack": bookpack,
                "files": files,
                "total_bytes": total,
            }
        })),
    )
        .into_response()
}
