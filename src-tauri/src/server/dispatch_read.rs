//! server/dispatch_read.rs —— 书库、阅读器、时间轴、书签、摘录与标签命令转发

use base64::Engine;
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{arg_bool, arg_i64, arg_opt_str, arg_str, arg_u64, ServerState};
use crate::{application, infrastructure, store};

pub fn try_dispatch(state: &ServerState, cmd: &str, args: &Value) -> Option<Result<Value, String>> {
    match cmd {
        "library_list" => Some(handle_library_list(state, args)),
        "library_open" => Some(handle_library_open(state, args)),
        "library_remove" => Some(handle_library_remove(state, args)),
        "library_book_set_profile" => Some(handle_set_profile(state, args)),
        "edition_lookup" => Some(handle_edition_lookup(state, args)),
        "load_bookpack" => Some(handle_load_bookpack(state, args)),
        "load_bookpack_chapter" => Some(handle_load_bookpack_chapter(state, args)),
        "read_audio" => Some(handle_read_audio(args)),
        "read_audio_range" => Some(handle_read_audio_range(args)),
        "read_image" => Some(handle_read_image(args)),
        "bookmarks_list" => Some(handle_bookmarks_list(state, args)),
        "reading_save" => Some(handle_reading_save(state, args)),
        "reading_get" => Some(handle_reading_get(state, args)),
        "reading_stats" => Some(handle_reading_stats(state, args)),
        "highlights_list" => Some(handle_highlights_list(state, args)),
        "highlights_save" => Some(handle_highlights_save(state, args)),
        "highlights_remove" => Some(handle_highlights_remove(state, args)),
        "highlight_tag_list" => Some(handle_highlight_tag_list(state, args)),
        "highlight_tag_create" => Some(handle_highlight_tag_create(state, args)),
        "highlight_tag_rename" => Some(handle_highlight_tag_rename(state, args)),
        "highlight_tag_delete" => Some(handle_highlight_tag_delete(state, args)),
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

fn handle_library_list(state: &ServerState, args: &Value) -> Result<Value, String> {
    let kind = arg_opt_str(args, "kind");
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    if kind.as_deref() == Some("original") {
        let list = store::books_repo::BooksRepo::new(&state.db).list_by_kind("original");
        return serde_json::to_value(list).map_err(|e| e.to_string());
    }
    edition_list_json(state, &user_id)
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
            }
        }
        // 2026-11-29 (Rev.2 §3.2-2 纯净书架): 书架只需要"能读的成品 + 封面 + 进度",
        // 不再让前端为每张卡片单独做一次 load_bookpack。封面名/句数/音频时长都从
        // bookpack.json 头部解析 (read_bookpack_cover 只读文件头, 不整本读入)。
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
            // Rev.2 §3.2-3': 书架卡片据此显示 "iPhone 兼容音频准备中" (bundled/ready/pending)
            if pd.join("audio").is_dir() {
                let st = application::audio_transcode_service::aac_status(
                    &state.paths.data_dir,
                    &e.id,
                    pd,
                );
                // 没有 ffmpeg 时不谎报"准备中" —— 只有自带 AAC 的书才标 bundled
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

fn handle_library_open(state: &ServerState, args: &Value) -> Result<Value, String> {
    let id = arg_str(args, "id", "");
    let repo = store::editions_repo::EditionsRepo::new(&state.db);
    let mut ed = repo.get(&id).ok_or_else(|| "成品不存在".to_string())?;
    ed.last_opened_at = Some(store::now_ms_for_store());
    ed.updated_at = store::now_ms_for_store();
    repo.upsert(&ed)?;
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
    if let Some(obj) = meta.as_object_mut() {
        obj.insert("pack_dir".into(), json!(pack_dir));
    }
    Ok(meta)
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
        return Ok(json!({ "data": "", "total": total }));
    }
    let to_read = len.min(total - offset) as usize;
    let mut buf = vec![0u8; to_read];
    f.seek(SeekFrom::Start(offset))
        .and_then(|_| f.read_exact(&mut buf))
        .map_err(|e| format!("读音频块失败: {e}"))?;
    Ok(json!({
        "data": base64::engine::general_purpose::STANDARD.encode(buf),
        "total": total,
    }))
}

fn handle_read_image(args: &Value) -> Result<Value, String> {
    let base_path = arg_str(args, "basePath", "");
    let file = arg_str(args, "file", "");
    let target = safe_pack_file(&base_path, &file)?;
    let bytes = std::fs::read(&target).map_err(|e| format!("读图片失败: {e}"))?;
    Ok(json!(
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

fn handle_bookmarks_list(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let book_key = arg_str(args, "bookKey", "");
    let repo = store::reading_repo::ReadingRepo::new(&state.db);
    let bms = repo
        .get(&user_id, &book_key)
        .map(|s| s.bookmarks)
        .unwrap_or_default();
    serde_json::to_value(bms).map_err(|e| e.to_string())
}

fn handle_reading_save(state: &ServerState, args: &Value) -> Result<Value, String> {
    let s_val = args.get("state").cloned().ok_or("缺少 state")?;
    let rs: store::reading_repo::ReadingState =
        serde_json::from_value(s_val).map_err(|e| format!("解析 reading_state 失败: {e}"))?;
    store::reading_repo::ReadingRepo::new(&state.db).save_with_daily(&rs)?;
    Ok(Value::Null)
}

fn handle_reading_get(state: &ServerState, args: &Value) -> Result<Value, String> {
    let book_key = arg_str(args, "bookKey", "");
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let rs = store::reading_repo::ReadingRepo::new(&state.db).get(&user_id, &book_key);
    serde_json::to_value(rs).map_err(|e| e.to_string())
}

fn handle_reading_stats(state: &ServerState, args: &Value) -> Result<Value, String> {
    let book_key = arg_str(args, "bookKey", "");
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let n = arg_i64(args, "days", 7).clamp(1, 60);
    let today = store::now_ms_for_store() / 86_400_000;
    let from = today - (n - 1);
    let daily: Vec<Value> = store::reading_repo::ReadingRepo::new(&state.db)
        .daily_times(&user_id, &book_key, from, today)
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

fn handle_highlights_list(state: &ServerState, args: &Value) -> Result<Value, String> {
    let book_key = arg_str(args, "bookKey", "");
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let list =
        store::highlights_repo::HighlightsRepo::new(&state.db).list_by_book(&user_id, &book_key);
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_highlights_save(state: &ServerState, args: &Value) -> Result<Value, String> {
    let h_val = args.get("highlight").cloned().ok_or("缺少 highlight")?;
    let h: store::highlights_repo::Highlight =
        serde_json::from_value(h_val).map_err(|e| format!("解析 highlight 失败: {e}"))?;
    store::highlights_repo::HighlightsRepo::new(&state.db).upsert(&h)?;
    Ok(Value::Null)
}

fn handle_highlights_remove(state: &ServerState, args: &Value) -> Result<Value, String> {
    let id = arg_str(args, "id", "");
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    store::highlights_repo::HighlightsRepo::new(&state.db).remove(&user_id, &id)?;
    Ok(Value::Null)
}

fn handle_highlight_tag_list(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let list = store::highlight_tags_repo::HighlightTagsRepo::new(&state.db).list_by_user(&user_id);
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_highlight_tag_create(state: &ServerState, args: &Value) -> Result<Value, String> {
    let tag_val = args.get("tag").cloned().ok_or("缺少 tag")?;
    let tag: store::highlight_tags_repo::HighlightTag =
        serde_json::from_value(tag_val).map_err(|e| format!("解析 tag 失败: {e}"))?;
    store::highlight_tags_repo::HighlightTagsRepo::new(&state.db).create(&tag)?;
    serde_json::to_value(tag).map_err(|e| e.to_string())
}

fn handle_highlight_tag_rename(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let id = arg_str(args, "id", "");
    let label = arg_str(args, "label", "");
    store::highlight_tags_repo::HighlightTagsRepo::new(&state.db).rename(&user_id, &id, &label)?;
    Ok(Value::Null)
}

fn handle_highlight_tag_delete(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let id = arg_str(args, "id", "");
    store::highlights_repo::HighlightsRepo::new(&state.db).clear_kind_for_tag(&user_id, &id)?;
    store::highlight_tags_repo::HighlightTagsRepo::new(&state.db).remove(&user_id, &id)?;
    Ok(Value::Null)
}

fn handle_timing_list(state: &ServerState, args: &Value) -> Result<Value, String> {
    let book_key = arg_str(args, "bookId", "");
    let map = store::timing_repo::TimingRepo::new(&state.db).list_for_edition(&book_key)?;
    serde_json::to_value(map).map_err(|e| e.to_string())
}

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
