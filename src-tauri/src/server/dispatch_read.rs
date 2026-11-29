//! server/dispatch_read.rs —— 书库、阅读器、时间轴、书签、摘录与标签命令转发
//!
//! 2.0 (v41): 所有个人数据命令的身份都来自 `Ctx` (服务端会话推出), 请求参数里的
//! `userId` 不再被读取。阅读行为也不再写 `editions.last_opened_at` (改为
//! `reading_state.last_opened_at`, 每人各自一份, G1)。

use base64::Engine;
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::auth::Ctx;
use super::{arg_bool, arg_i64, arg_opt_str, arg_str, arg_u64, ServerState};
use crate::{application, infrastructure, store};

pub fn try_dispatch(
    state: &ServerState,
    cmd: &str,
    args: &Value,
    ctx: &Ctx,
) -> Option<Result<Value, String>> {
    let user = ctx.user_id.as_str();
    match cmd {
        "library_list" => Some(handle_library_list(state, args, user)),
        "library_open" => Some(handle_library_open(state, args, user)),
        "library_remove" => Some(handle_library_remove(state, args)),
        "library_book_set_profile" => Some(handle_set_profile(state, args)),
        "edition_lookup" => Some(handle_edition_lookup(state, args)),
        "load_bookpack" => Some(handle_load_bookpack(state, args)),
        "load_bookpack_chapter" => Some(handle_load_bookpack_chapter(state, args)),
        "read_audio" => Some(handle_read_audio(args)),
        "read_audio_range" => Some(handle_read_audio_range(args)),
        "read_image" => Some(handle_read_image(args)),
        "bookmarks_list" => Some(handle_bookmarks_list(state, args, user)),
        "reading_save" => Some(handle_reading_save(state, args, user)),
        "reading_get" => Some(handle_reading_get(state, args, user)),
        "reading_stats" => Some(handle_reading_stats(state, args, user)),
        "highlights_list" => Some(handle_highlights_list(state, args, user)),
        "highlights_all" => Some(handle_highlights_all(state, user)),
        "highlights_save" => Some(handle_highlights_save(state, args, user, ctx)),
        "highlights_remove" => Some(handle_highlights_remove(state, args, user)),
        "highlight_tag_list" => Some(handle_highlight_tag_list(state, user)),
        "highlight_tag_create" => Some(handle_highlight_tag_create(state, args, user)),
        "highlight_tag_rename" => Some(handle_highlight_tag_rename(state, args, user)),
        "highlight_tag_delete" => Some(handle_highlight_tag_delete(state, args, user)),
        "timing_offsets_list" => Some(handle_timing_list(state, args)),
        "timing_offset_set" => Some(handle_timing_set(state, args)),
        "timing_offset_reset" => Some(handle_timing_reset(state, args)),
        _ => None,
    }
}

fn load_cached_bookpack(
    cache: &infrastructure::bookpack_cache::BookpackCache,
    pack_dir: &str,
) -> Result<Arc<Value>, String> {
    if let Some(cached) = cache.get(pack_dir) {
        return Ok(cached);
    }
    let text = std::fs::read_to_string(Path::new(pack_dir).join("bookpack.json"))
        .map_err(|e| format!("读 bookpack.json 失败: {e}"))?;
    let bp: Value =
        serde_json::from_str(&text).map_err(|e| format!("解析 bookpack.json 失败: {e}"))?;
    Ok(cache.put(pack_dir, bp))
}

fn handle_library_list(state: &ServerState, args: &Value, user_id: &str) -> Result<Value, String> {
    let kind = arg_opt_str(args, "kind");
    if kind.as_deref() == Some("original") {
        let list = store::books_repo::BooksRepo::new(&state.db).list_by_kind("original");
        return serde_json::to_value(list).map_err(|e| e.to_string());
    }
    edition_list_json(state, user_id)
}

/// 服务端"可读成品"清单 —— invoke `library_list(kind=product)` 与 `/api/v1/books` 共用。
pub(crate) fn edition_list_json(state: &ServerState, user_id: &str) -> Result<Value, String> {
    let editions_repo = store::editions_repo::EditionsRepo::new(&state.db);
    let reading_repo = store::reading_repo::ReadingRepo::new(&state.db);
    let eds = editions_repo.list();
    let mut out = Vec::with_capacity(eds.len());
    for e in eds {
        let mut v = serde_json::to_value(&e).map_err(|err| err.to_string())?;
        if let Some(rs) = reading_repo.get(user_id, &e.id) {
            if let Some(obj) = v.as_object_mut() {
                obj.insert("reading_chapter".into(), json!(rs.chapter));
                obj.insert("reading_time_ms".into(), json!(rs.time_spent_ms));
                // G1: "继续阅读"按本账户最后一次打开时间排序, 不再借用 editions 表。
                obj.insert("last_opened_at".into(), json!(rs.last_opened_at));
                obj.insert("position_updated_at".into(), json!(rs.position_updated_at));
            }
        }
        // 书架只需要"能读的成品 + 封面 + 进度", 不再让前端为每张卡片单独 load_bookpack。
        if !e.pack_dir.is_empty() {
            let pd = std::path::Path::new(&e.pack_dir);
            let bp = pd.join("bookpack.json");
            if let Some(cover) = application::library_service::read_bookpack_cover(&bp) {
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("cover_file".into(), json!(cover));
                }
            }
            if let Ok(text) = std::fs::read_to_string(&bp) {
                let (sentences, audio_seconds) =
                    application::library_service::parse_bookpack_counts(&text);
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("sentence_count".into(), json!(sentences));
                    obj.insert("audio_seconds".into(), json!(audio_seconds));
                }
            }
            if pd.join("audio").is_dir() {
                let st = application::audio_transcode_service::aac_status(
                    &state.paths.data_dir,
                    &e.id,
                    pd,
                );
                if st == "bundled" || state.audio_aac {
                    if let Some(obj) = v.as_object_mut() {
                        obj.insert("aac_status".into(), json!(st));
                    }
                }
            }
        }
        out.push(v);
    }
    Ok(Value::Array(out))
}

fn handle_library_open(state: &ServerState, args: &Value, user_id: &str) -> Result<Value, String> {
    let id = arg_str(args, "id", "");
    let repo = store::editions_repo::EditionsRepo::new(&state.db);
    let ed = repo.get(&id).ok_or_else(|| "成品不存在".to_string())?;
    // G1: 打开行为只记在本人 reading_state 上; editions 表只由主控/推书流写。
    store::reading_repo::ReadingRepo::new(&state.db).touch_opened(user_id, &id)?;
    serde_json::to_value(&ed).map_err(|e| e.to_string())
}

fn handle_library_remove(state: &ServerState, args: &Value) -> Result<Value, String> {
    let id = arg_str(args, "id", "");
    let delete_files = arg_bool(args, "deleteFiles", false);
    let editions = store::editions_repo::EditionsRepo::new(&state.db);
    let is_edition = editions.get(&id).is_some();
    let packs = if is_edition {
        application::library_asset_service::delete_edition(&state.db, &id)?
    } else {
        application::library_asset_service::delete_source(&state.db, &id)?
    };
    for p in &packs {
        state.bookpack_cache.invalidate(p);
        if delete_files {
            let _ = std::fs::remove_dir_all(p);
        }
    }
    // 转码缓存是派生数据, 跟着 edition 一起清 (漏了也只是占空间, 不影响正确性)
    if is_edition {
        application::audio_transcode_service::remove_edition_cache(&state.paths.data_dir, &id);
    }
    state.emit("library-changed", json!({}));
    Ok(Value::Null)
}

fn handle_set_profile(state: &ServerState, args: &Value) -> Result<Value, String> {
    let book_id = arg_str(args, "bookId", "");
    let profile_id = arg_str(args, "profileId", "");
    let repo = store::books_repo::BooksRepo::new(&state.db);
    let mut book = repo
        .get(&book_id)
        .ok_or_else(|| format!("书不存在: {book_id}"))?;
    book.profile_id = profile_id;
    book.updated_at = store::now_ms_for_store();
    repo.upsert(&book)?;
    Ok(Value::Null)
}

fn handle_edition_lookup(state: &ServerState, args: &Value) -> Result<Value, String> {
    let id = arg_str(args, "editionId", "");
    let repo = store::editions_repo::EditionsRepo::new(&state.db);
    let e = repo.get(&id).ok_or_else(|| "译本不存在".to_string())?;
    Ok(json!({
        "id": e.id,
        "title": e.title,
        "chapter_count": e.chapter_count,
        "source_id": e.source_id,
        "source_language": e.source_language,
        "target_language": e.target_language,
        "tags": e.tags,
    }))
}

fn resolve_pack_dir(state: &ServerState, book_id: &str) -> Result<String, String> {
    let ed_repo = store::editions_repo::EditionsRepo::new(&state.db);
    if let Some(e) = ed_repo.get(book_id) {
        if !e.pack_dir.is_empty() {
            return Ok(e.pack_dir);
        }
    }
    Err(format!("找不到书包: {book_id}"))
}

fn handle_load_bookpack(state: &ServerState, args: &Value) -> Result<Value, String> {
    let book_id = arg_str(args, "bookId", "");
    let pack_dir = resolve_pack_dir(state, &book_id)?;
    let bp = load_cached_bookpack(&state.bookpack_cache, &pack_dir)?;
    let mut meta: Value = (*bp).clone();
    if let Some(chapters) = meta.get_mut("chapters").and_then(|c| c.as_array_mut()) {
        for ch in chapters {
            if let Some(obj) = ch.as_object_mut() {
                obj.remove("sentences");
            }
        }
    }
    // 与桌面端 `load_bookpack` 同一契约: {bookpack, basePath, bookId}。
    // 之前直接把 bookpack 顶层返回, 阅读器读 `res.data.bookpack.chapters` 直接崩
    // ("Cannot read properties of undefined (reading 'chapters')")。
    Ok(json!({
        "bookpack": meta,
        "basePath": pack_dir,
        "bookId": book_id,
    }))
}

fn handle_load_bookpack_chapter(state: &ServerState, args: &Value) -> Result<Value, String> {
    let book_id = arg_str(args, "bookId", "");
    let idx = arg_u64(args, "chapterIndex", 0) as usize;
    let pack_dir = resolve_pack_dir(state, &book_id)?;
    let bp = load_cached_bookpack(&state.bookpack_cache, &pack_dir)?;
    bp.get("chapters")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.get(idx))
        .cloned()
        .ok_or_else(|| format!("章节不存在: {idx}"))
}

fn safe_pack_file(base_path: &str, rel: &str) -> Result<PathBuf, String> {
    let base = Path::new(base_path)
        .canonicalize()
        .map_err(|e| format!("书包目录不可访问: {e}"))?;
    let target = base
        .join(rel)
        .canonicalize()
        .map_err(|e| format!("媒体文件不存在: {e}"))?;
    if !target.starts_with(&base) {
        return Err("非法路径".into());
    }
    Ok(target)
}

fn handle_read_audio(args: &Value) -> Result<Value, String> {
    let base_path = arg_str(args, "basePath", "");
    let file = arg_str(args, "file", "");
    let target = safe_pack_file(&base_path, &file)?;
    let bytes = std::fs::read(&target).map_err(|e| format!("读音频失败: {e}"))?;
    Ok(json!(
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

fn handle_read_audio_range(args: &Value) -> Result<Value, String> {
    let base_path = arg_str(args, "basePath", "");
    let file = arg_str(args, "file", "");
    let offset = arg_u64(args, "offset", 0);
    let len = arg_u64(args, "len", 2 * 1024 * 1024);
    let target = safe_pack_file(&base_path, &file)?;
    let mut f = std::fs::File::open(&target).map_err(|e| format!("开音频失败: {e}"))?;
    let total = f.metadata().map(|m| m.len()).unwrap_or(0);
    if offset >= total {
        return Ok(
            json!({ "data_b64": "", "offset": offset, "read": 0, "total": total, "end": true }),
        );
    }
    let to_read = len.min(total - offset) as usize;
    let mut buf = vec![0u8; to_read];
    f.seek(SeekFrom::Start(offset))
        .and_then(|_| f.read_exact(&mut buf))
        .map_err(|e| format!("读音频块失败: {e}"))?;
    // 与桌面端 `read_audio_range` 同一契约: data_b64/offset/read/total/end。
    // (前端播放器按这几个键拼 blob; 之前这里叫 data, 网络模式下虽不走这条路, 但
    //  离线/降级路径会直接读不到音频。)
    let end = offset + to_read as u64 >= total;
    Ok(json!({
        "data_b64": base64::engine::general_purpose::STANDARD.encode(buf),
        "offset": offset,
        "read": to_read,
        "total": total,
        "end": end,
    }))
}

fn handle_read_image(args: &Value) -> Result<Value, String> {
    let base_path = arg_str(args, "basePath", "");
    let file = arg_str(args, "file", "");
    let target = safe_pack_file(&base_path, &file)?;
    let bytes = std::fs::read(&target).map_err(|e| format!("读图片失败: {e}"))?;
    // 与桌面端 `read_image` 同一契约 (封面加载读 data_b64; 之前返回裸字符串,
    // 服务端书架一直只显示占位块)。
    Ok(json!({
        "data_b64": base64::engine::general_purpose::STANDARD.encode(bytes),
    }))
}

fn handle_bookmarks_list(
    state: &ServerState,
    args: &Value,
    user_id: &str,
) -> Result<Value, String> {
    let book_key = arg_str(args, "bookKey", "");
    let repo = store::reading_repo::ReadingRepo::new(&state.db);
    let bms = repo
        .get(user_id, &book_key)
        .map(|s| s.bookmarks)
        .unwrap_or_default();
    serde_json::to_value(bms).map_err(|e| e.to_string())
}

fn handle_reading_save(state: &ServerState, args: &Value, user_id: &str) -> Result<Value, String> {
    let s_val = args.get("state").cloned().ok_or("缺少 state")?;
    let mut rs: store::reading_repo::ReadingState =
        serde_json::from_value(s_val).map_err(|e| format!("解析 reading_state 失败: {e}"))?;
    // 身份以会话为准 (请求体里的 user_id 被忽略)。
    rs.user_id = user_id.to_string();
    store::reading_repo::ReadingRepo::new(&state.db).save_with_daily(&rs)?;
    Ok(Value::Null)
}

fn handle_reading_get(state: &ServerState, args: &Value, user_id: &str) -> Result<Value, String> {
    let book_key = arg_str(args, "bookKey", "");
    let rs = store::reading_repo::ReadingRepo::new(&state.db).get(user_id, &book_key);
    serde_json::to_value(rs).map_err(|e| e.to_string())
}

fn handle_reading_stats(state: &ServerState, args: &Value, user_id: &str) -> Result<Value, String> {
    let book_key = arg_str(args, "bookKey", "");
    let n = arg_i64(args, "days", 7).clamp(1, 60);
    let today = store::now_ms_for_store() / 86_400_000;
    let from = today - (n - 1);
    let daily: Vec<Value> = store::reading_repo::ReadingRepo::new(&state.db)
        .daily_times(user_id, &book_key, from, today)
        .into_iter()
        .map(|(day, ms)| json!({ "day": day, "ms": ms }))
        .collect();
    let today_ms = daily
        .iter()
        .find(|d| d["day"].as_i64() == Some(today))
        .and_then(|d| d["ms"].as_i64())
        .unwrap_or(0);
    let total_ms: i64 = daily.iter().filter_map(|d| d["ms"].as_i64()).sum();
    Ok(json!({ "today_ms": today_ms, "total_ms": total_ms, "daily": daily }))
}

fn handle_highlights_list(
    state: &ServerState,
    args: &Value,
    user_id: &str,
) -> Result<Value, String> {
    let book_key = arg_str(args, "bookKey", "");
    let list =
        store::highlights_repo::HighlightsRepo::new(&state.db).list_by_book(user_id, &book_key);
    serde_json::to_value(list).map_err(|e| e.to_string())
}

/// 独立学习中心: 跨书语料笔记 (可按 category / lang / book 过滤由前端做)。
fn handle_highlights_all(state: &ServerState, user_id: &str) -> Result<Value, String> {
    let list = store::highlights_repo::HighlightsRepo::new(&state.db).list_by_user(user_id);
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_highlights_save(
    state: &ServerState,
    args: &Value,
    user_id: &str,
    ctx: &Ctx,
) -> Result<Value, String> {
    let h_val = args.get("highlight").cloned().ok_or("缺少 highlight")?;
    let mut h: store::highlights_repo::Highlight =
        serde_json::from_value(h_val).map_err(|e| format!("解析 highlight 失败: {e}"))?;
    // 身份以会话为准; 语种缺省取当前书/账户语种。
    h.user_id = user_id.to_string();
    if h.lang.trim().is_empty() {
        h.lang = ctx.lang.clone();
    }
    if h.category.trim().is_empty() {
        h.category = store::highlights_repo::CATEGORY_NOTE.to_string();
    }
    let repo = store::highlights_repo::HighlightsRepo::new(&state.db);
    let mut h = h;
    if h.created_at <= 0 {
        h.created_at = store::now_ms_for_store();
    }
    if h.updated_at <= 0 {
        h.updated_at = h.created_at;
    }
    repo.upsert(&h)?;
    serde_json::to_value(h).map_err(|e| e.to_string())
}

fn handle_highlights_remove(
    state: &ServerState,
    args: &Value,
    user_id: &str,
) -> Result<Value, String> {
    let id = arg_str(args, "id", "");
    store::highlights_repo::HighlightsRepo::new(&state.db).remove(user_id, &id)?;
    // G9: 记删除墓碑, 离线设备下次同步才知道要删 (否则旧笔记会"诈尸"回来)。
    let now = store::now_ms_for_store();
    store::sync_tombstones_repo::SyncTombstonesRepo::new(&state.db).record(
        user_id,
        store::sync_tombstones_repo::ENTITY_HIGHLIGHT,
        &id,
        now,
    )?;
    Ok(Value::Null)
}

fn handle_highlight_tag_list(state: &ServerState, user_id: &str) -> Result<Value, String> {
    let list = store::highlight_tags_repo::HighlightTagsRepo::new(&state.db).list_by_user(user_id);
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_highlight_tag_create(
    state: &ServerState,
    args: &Value,
    user_id: &str,
) -> Result<Value, String> {
    let tag_val = args.get("tag").cloned().ok_or("缺少 tag")?;
    let mut tag: store::highlight_tags_repo::HighlightTag =
        serde_json::from_value(tag_val).map_err(|e| format!("解析 tag 失败: {e}"))?;
    tag.user_id = user_id.to_string();
    store::highlight_tags_repo::HighlightTagsRepo::new(&state.db).create(&tag)?;
    serde_json::to_value(tag).map_err(|e| e.to_string())
}

fn handle_highlight_tag_rename(
    state: &ServerState,
    args: &Value,
    user_id: &str,
) -> Result<Value, String> {
    let id = arg_str(args, "id", "");
    let label = arg_str(args, "label", "");
    store::highlight_tags_repo::HighlightTagsRepo::new(&state.db).rename(user_id, &id, &label)?;
    Ok(Value::Null)
}

fn handle_highlight_tag_delete(
    state: &ServerState,
    args: &Value,
    user_id: &str,
) -> Result<Value, String> {
    let id = arg_str(args, "id", "");
    store::highlights_repo::HighlightsRepo::new(&state.db).clear_kind_for_tag(user_id, &id)?;
    store::highlight_tags_repo::HighlightTagsRepo::new(&state.db).remove(user_id, &id)?;
    Ok(Value::Null)
}

fn handle_timing_list(state: &ServerState, args: &Value) -> Result<Value, String> {
    let book_key = arg_str(args, "bookId", "");
    let map = store::timing_repo::TimingRepo::new(&state.db).list_for_edition(&book_key)?;
    serde_json::to_value(map).map_err(|e| e.to_string())
}

/// G3: 书包内在偏差 (只影响这本书本身, 例如某章音频切片起点错位) 是全局资产,
/// 只有管理员能改 —— 见 acl.rs 的 timing_offset_set/reset 归 admin。
/// 设备/蓝牙耳机延迟存在客户端 localStorage, 不属于这里。
fn handle_timing_set(state: &ServerState, args: &Value) -> Result<Value, String> {
    let book_key = arg_str(args, "bookId", "");
    let chapter = arg_i64(args, "chapterIndex", 0);
    let from_sentence = arg_i64(args, "fromSentence", 0);
    let offset_ms = arg_i64(args, "offsetMs", 0);
    let anchors = store::timing_repo::TimingRepo::new(&state.db).set(
        &book_key,
        chapter,
        from_sentence,
        offset_ms,
    )?;
    serde_json::to_value(anchors).map_err(|e| e.to_string())
}

fn handle_timing_reset(state: &ServerState, args: &Value) -> Result<Value, String> {
    let book_key = arg_str(args, "bookId", "");
    let chapter = arg_i64(args, "chapterIndex", 0);
    let repo = store::timing_repo::TimingRepo::new(&state.db);
    repo.reset_chapter(&book_key, chapter)?;
    let anchors = repo.list_for_chapter(&book_key, chapter)?;
    serde_json::to_value(anchors).map_err(|e| e.to_string())
}
