//! commands/bookpack.rs —— 书包内容与媒体读取命令 (拆分自 commands/library.rs)

use crate::store;
use tauri::State;

/// book_id → 书包所在目录(登记过的书查 DB; 否则按路径/兜底目录猜)。
/// 从 load_bookpack 提取, load_bookpack_chapter 复用同一套解析规则(两个命令必须
/// 找到同一个目录, 不能一个走 DB、一个走猜测导致"元信息"和"章节内容"不是同一本书)。
pub(crate) fn resolve_book_pack_dir(
    db: &store::Db,
    cfg: &crate::PrepConfig,
    book_id: &str,
) -> std::path::PathBuf {
    let editions = store::editions_repo::EditionsRepo::new(db);
    if let Some(e) = editions.get(book_id) {
        std::path::PathBuf::from(&e.pack_dir)
    } else {
        let p = std::path::PathBuf::from(book_id);
        if p.is_dir() && p.join("bookpack.json").exists() {
            p
        } else {
            // 兜底: book_id 当作书库根目录下的直接子目录名(未登记进 DB 的场景)。
            // 沿用此前 library_dir 分支的相对语义, 只是指向的根换成了合并后的 out_dir。
            cfg.out_dir.join(book_id)
        }
    }
}

/// 把书包里每章的 sentences 换成只含 original_text 的轻量占位(供全文搜索/章节列表用)。
///
/// 修复(2026-08-07 用真实书撞见): `load_bookpack` 曾经把整本书(含每句的译文/讲解/
/// 逐词时间轴)一次性通过 IPC 传给前端。真实的《The Ultimate Hitchhiker's Guide》
/// bookpack.json 有 92MB, 92MB 字符串在前端 JS 侧 `JSON.parse` 是同步的, 会把界面主
/// 线程整个卡死好几秒甚至更久, 表现就是"点开始阅读没反应/渲染不出来"。现在只回元信息,
/// 具体某一章的完整内容(译文/讲解/时间轴)按需另调 `load_bookpack_chapter`。
///
/// N7 (2026-08-10): 这里保留的每句 `original_text` 是**有意为之**, 不是漏删 —— 它喂的是
/// 前端"全书搜索"的跨章索引 (`reader/views/reader/search.js` → `core/search_index.js`,
/// 打开书时 `ReaderSearch.build(chapters)` 一次构建)。代价: Wolf 21 实测全书 original_text
/// ≈1.3MB 随每次打开走一次 IPC。若哪天要把搜索改成按章惰性建索引(会失去跨章搜索),
/// 才能省掉这部分; 在那之前别删。
fn strip_chapters_to_meta(bookpack: &mut serde_json::Value) {
    let Some(chapters) = bookpack.get_mut("chapters").and_then(|c| c.as_array_mut()) else {
        return;
    };
    for chapter in chapters.iter_mut() {
        let Some(sentences) = chapter.get_mut("sentences").and_then(|s| s.as_array_mut()) else {
            continue;
        };
        for sentence in sentences.iter_mut() {
            let text = sentence
                .get("original_text")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            *sentence = serde_json::json!({ "original_text": text });
        }
    }
}

/// 加载书包元信息 (book_id) —— 每章只带 original_text(供全文搜索), 不含译文/讲解/
/// 时间轴; 具体章节内容按需调 load_bookpack_chapter。
/// 阶段3 (F46): 解析一次后写入书包缓存, 章节加载复用, 不重复整文件读+全量解析。
#[tauri::command]
pub fn load_bookpack(
    app: tauri::AppHandle,
    db: State<store::Db>,
    cfg: State<crate::PrepConfig>,
    cache: State<crate::infrastructure::bookpack_cache::BookpackCache>,
    book_id: String,
) -> Result<serde_json::Value, String> {
    use tauri::Emitter;

    let repo = store::editions_repo::EditionsRepo::new(db.inner());
    let target = resolve_book_pack_dir(db.inner(), &cfg, &book_id);
    let key = target.to_string_lossy().to_string();

    let mut bookpack = match cache.get(&key) {
        Some(v) => (*v).clone(),
        None => {
            let bp_path = target.join("bookpack.json");
            let data = std::fs::read_to_string(&bp_path).map_err(|e| {
                format!(
                    "读书包失败: {e} (book_id={book_id}, target={})",
                    target.display()
                )
            })?;
            let v: serde_json::Value =
                serde_json::from_str(&data).map_err(|e| format!("书包 JSON 解析失败: {e}"))?;
            crate::domain::bookpack::check_version(&v)?;
            (*cache.put(&key, v)).clone()
        }
    };

    let profile_id = bookpack
        .get("profile")
        .and_then(|p| p.get("id"))
        .and_then(|i| i.as_str())
        .unwrap_or("default")
        .to_string();
    let auto_id = if repo.get(&book_id).is_some() {
        book_id.clone()
    } else {
        super::library::book_id_from_path(&target.to_string_lossy(), &profile_id)
    };
    if repo.get(&auto_id).is_none() {
        // M 系列: 复用共享登记 (读 bookpack.json → 构造 Book → upsert)
        if crate::application::library_service::register_book(
            db.inner(),
            auto_id.clone(),
            &target.to_string_lossy(),
            String::new(),
            format!("synthetic-source-{auto_id}"),
            profile_id,
            "en".into(),
            "zh-CN".into(),
            None,
            None,
            None,
        )
        .is_none()
        {
            crate::infrastructure::log::error(
                "library",
                &format!(
                    "登记书库失败: {} 的 bookpack.json 读取/解析出错",
                    target.to_string_lossy()
                ),
            );
        }
    }
    let _ = app.emit("library-changed", serde_json::json!({}));

    strip_chapters_to_meta(&mut bookpack);

    Ok(serde_json::json!({
        "bookpack": bookpack,
        "basePath": target.to_string_lossy(),
        "bookId": auto_id,
    }))
}

/// 按需加载单章完整内容(译文/讲解/segments/时间轴), 配合 load_bookpack 的元信息用。
/// 阶段3 (F46, 2026-08-09): 优先用书包缓存, 不再每章整文件重读重解析。
#[tauri::command]
pub fn load_bookpack_chapter(
    db: State<store::Db>,
    cfg: State<crate::PrepConfig>,
    cache: State<crate::infrastructure::bookpack_cache::BookpackCache>,
    book_id: String,
    chapter_index: usize,
) -> Result<serde_json::Value, String> {
    let target = resolve_book_pack_dir(db.inner(), &cfg, &book_id);
    let key = target.to_string_lossy().to_string();
    let bookpack = match cache.get(&key) {
        Some(v) => v,
        None => {
            let bp_path = target.join("bookpack.json");
            let data = std::fs::read_to_string(&bp_path)
                .map_err(|e| format!("读书包失败: {e} (book_id={book_id})"))?;
            let v: serde_json::Value =
                serde_json::from_str(&data).map_err(|e| format!("书包 JSON 解析失败: {e}"))?;
            crate::domain::bookpack::check_version(&v)?;
            cache.put(&key, v)
        }
    };
    bookpack
        .get("chapters")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.get(chapter_index))
        .cloned()
        .ok_or_else(|| format!("章节下标越界: {chapter_index}"))
}

#[cfg(test)]
mod meta_tests {
    use super::*;

    #[test]
    fn strips_heavy_fields_keeps_original_text() {
        let mut bp = serde_json::json!({
            "chapters": [{
                "title": "Ch1",
                "sentences": [
                    { "original_text": "Hello.", "translation": "你好。", "segments": [["Hello","INTJ","hello"]], "audio": {"start_ms": 0, "end_ms": 500} },
                    { "original_text": "Bye.", "translation": "再见。" }
                ]
            }]
        });
        strip_chapters_to_meta(&mut bp);
        let s0 = &bp["chapters"][0]["sentences"][0];
        assert_eq!(s0["original_text"], "Hello.");
        assert!(s0.get("translation").is_none(), "译文应被剥离");
        assert!(s0.get("segments").is_none(), "segments 应被剥离");
        assert!(s0.get("audio").is_none(), "audio 应被剥离");
        assert_eq!(bp["chapters"][0]["sentences"][1]["original_text"], "Bye.");
        assert_eq!(
            bp["chapters"][0]["title"], "Ch1",
            "非 sentences 字段不受影响"
        );
    }

    #[test]
    fn missing_chapters_or_sentences_is_noop() {
        let mut bp = serde_json::json!({ "title": "empty" });
        strip_chapters_to_meta(&mut bp); // 不 panic
        assert_eq!(bp["title"], "empty");

        let mut bp2 = serde_json::json!({ "chapters": [{ "title": "no sentences field" }] });
        strip_chapters_to_meta(&mut bp2); // 不 panic
        assert_eq!(bp2["chapters"][0]["title"], "no sentences field");
    }
}

/// 阶段3 (F46) 回归测试: 真实书包解析路径 —— 用磁盘上的真实 bookpack.json 验证
/// 元信息加载 + 按章取内容 + 缓存复用(读文件只发生一次)。
#[cfg(test)]
mod bookpack_path_tests {
    use std::io::Write;

    /// 按包目录解析书包并走缓存 —— 与 load_bookpack_chapter 同路径的独立可测函数。
    fn cached_bookpack_and_chapter(
        cache: &crate::infrastructure::bookpack_cache::BookpackCache,
        pack_dir: &std::path::Path,
        chapter_index: usize,
    ) -> Result<(String, serde_json::Value, serde_json::Value), String> {
        let key = pack_dir.to_string_lossy().to_string();
        let bookpack = match cache.get(&key) {
            Some(v) => (*v).clone(),
            None => {
                let bp_path = pack_dir.join("bookpack.json");
                let data =
                    std::fs::read_to_string(&bp_path).map_err(|e| format!("读书包失败: {e}"))?;
                let v: serde_json::Value =
                    serde_json::from_str(&data).map_err(|e| format!("书包 JSON 解析失败: {e}"))?;
                crate::domain::bookpack::check_version(&v)?;
                (*cache.put(&key, v)).clone()
            }
        };
        let chapter = bookpack
            .get("chapters")
            .and_then(|c| c.as_array())
            .and_then(|arr| arr.get(chapter_index))
            .cloned()
            .ok_or_else(|| format!("章节下标越界: {chapter_index}"))?;
        Ok((key, bookpack, chapter))
    }

    fn write_sample_pack(dir: &std::path::Path) {
        std::fs::create_dir_all(dir).unwrap();
        let bp = serde_json::json!({
            "schemaVersion": 1,
            "title": "Regr",
            "profile": {"id": "default", "name": "成人自读"},
            "generatedAt": "1700000000000",
            "prepVersion": "0.1.0",
            "chapters": [
                {
                    "index": 0, "title": "C0", "audioFile": "audio/ch_000.opus",
                    "sentences": [{ "original_text": "One.", "translation": "一。", "segments": [["One","NUM","one"]], "audio": {"chapter":0,"start_ms":0,"end_ms":500} }]
                },
                {
                    "index": 1, "title": "C1", "audioFile": "audio/ch_001.opus",
                    "sentences": [{ "original_text": "Two.", "translation": "二。", "segments": [["Two","NUM","two"]], "audio": {"chapter":1,"start_ms":500,"end_ms":1000} }]
                }
            ],
            "quality": {"stages": {}},
            "models": {}
        });
        let mut f = std::fs::File::create(dir.join("bookpack.json")).unwrap();
        f.write_all(serde_json::to_string(&bp).unwrap().as_bytes())
            .unwrap();
    }

    #[test]
    fn chapter_load_uses_cache_and_returns_requested_chapter() {
        let dir = std::env::temp_dir().join(format!("aidulc_bpc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write_sample_pack(&dir);
        let cache = crate::infrastructure::bookpack_cache::BookpackCache::new();

        // 第一次: 从磁盘解析并入缓存
        let (key, bp, ch0) = cached_bookpack_and_chapter(&cache, &dir, 0).unwrap();
        assert_eq!(ch0["title"], "C0");
        assert_eq!(bp["chapters"].as_array().unwrap().len(), 2);
        assert!(cache.get(&key).is_some(), "解析后应写入缓存");
        assert_eq!(cache.len(), 1);

        // 第二次: 命中缓存 (若缓存失效会返回 Err"章节下标越界", 这里应正常返回)
        let (_k2, _bp2, ch1) = cached_bookpack_and_chapter(&cache, &dir, 1).unwrap();
        assert_eq!(ch1["title"], "C1");
        assert_eq!(cache.len(), 1, "缓存复用不应新增条目");

        // 越界章 → 明确错误而非 panic
        assert!(cached_bookpack_and_chapter(&cache, &dir, 99).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalidate_after_delete_prevents_stale_read() {
        let dir = std::env::temp_dir().join(format!("aidulc_bpd_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        write_sample_pack(&dir);
        let cache = crate::infrastructure::bookpack_cache::BookpackCache::new();
        cached_bookpack_and_chapter(&cache, &dir, 0).unwrap();
        assert!(cache.get(&dir.to_string_lossy().as_ref()).is_some());
        cache.invalidate(&dir.to_string_lossy().to_string());
        assert!(
            cache.get(&dir.to_string_lossy().as_ref()).is_none(),
            "删除后应失效缓存"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 读音频文件 (兼容单次整读)
#[tauri::command]
pub fn read_audio(base_path: String, file: String) -> Result<Vec<u8>, String> {
    let path = std::path::Path::new(&base_path).join(file);
    let canonical_base =
        std::fs::canonicalize(&base_path).map_err(|e| format!("书包根无效: {e}"))?;
    let canonical_path = std::fs::canonicalize(&path).map_err(|e| format!("文件不存在: {e}"))?;
    if !canonical_path.starts_with(&canonical_base) {
        return Err("路径越界".into());
    }
    std::fs::read(&canonical_path).map_err(|e| format!("读文件失败: {e}"))
}

/// 读原书插图 (R4, 2026-08-08): 复用 read_audio 的 canonicalize + 路径包含校验,
/// 不另写一份防越界逻辑。返回 base64 (与 read_audio_range 的二进制编码一致)。
#[tauri::command]
pub fn read_image(base_path: String, file: String) -> Result<serde_json::Value, String> {
    let path = std::path::Path::new(&base_path).join(file);
    let canonical_base =
        std::fs::canonicalize(&base_path).map_err(|e| format!("书包根无效: {e}"))?;
    let canonical_path = std::fs::canonicalize(&path).map_err(|e| format!("文件不存在: {e}"))?;
    if !canonical_path.starts_with(&canonical_base) {
        return Err("路径越界".into());
    }
    let data = std::fs::read(&canonical_path).map_err(|e| format!("读文件失败: {e}"))?;
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&data);
    Ok(serde_json::json!({ "data_b64": b64 }))
}

/// 分块读音频 (G3: 长章避免整文件跨 IPC)
#[tauri::command]
pub fn read_audio_range(
    base_path: String,
    file: String,
    offset: u64,
    length: usize,
) -> Result<serde_json::Value, String> {
    let path = std::path::Path::new(&base_path).join(file);
    let canonical_base =
        std::fs::canonicalize(&base_path).map_err(|e| format!("书包根无效: {e}"))?;
    let canonical_path = std::fs::canonicalize(&path).map_err(|e| format!("文件不存在: {e}"))?;
    if !canonical_path.starts_with(&canonical_base) {
        return Err("路径越界".into());
    }
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(&canonical_path).map_err(|e| format!("打开失败: {e}"))?;
    let total = f.metadata().map(|m| m.len()).unwrap_or(0);
    f.seek(SeekFrom::Start(offset))
        .map_err(|e| format!("seek 失败: {e}"))?;
    let mut buf = vec![0u8; length.min(4 * 1024 * 1024)];
    let n = f.read(&mut buf).map_err(|e| format!("读失败: {e}"))?;
    buf.truncate(n);
    let end = (offset as usize + n) >= total as usize;
    // 修复: 二进制用 base64 (JSON 数字数组 2MB → 序列化开销巨大且可能截断导致 blob 空)
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&buf);
    Ok(serde_json::json!({
        "data_b64": b64,
        "offset": offset,
        "read": n,
        "total": total,
        "end": end,
    }))
}
