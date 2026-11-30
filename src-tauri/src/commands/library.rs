//! commands/library.rs —— 书库/书包/音频命令 (G4: 从 main.rs 拆分)
//! 只做参数转换和调用 store/service, 不承载业务决策。

use crate::store;
use tauri::State;

// ---- R1 (UX5 #7, 2026-08-13) / E1 (2026-11-16): 内置样书 —— 向导完成页导入, 进书库即可阅读 ----
// 样书资产与导入逻辑在 application/sample_book.rs (带朗读的公版样书, 编进二进制)。

/// 导入内置样书 (幂等): 写入书包+音频并登记为译本 (original: sample-book)。
#[tauri::command]
pub fn sample_book_import(
    cfg: State<crate::PrepConfig>,
    db: State<store::Db>,
) -> Result<serde_json::Value, String> {
    crate::application::sample_book::import(&cfg, db.inner())
}

// M 系列: now_ms 统一走 store::now_ms_for_store (删除重复实现)
pub fn now_ms() -> i64 {
    store::now_ms_for_store()
}

pub fn book_id_from_path(path: &str, profile: &str) -> String {
    let name = std::path::Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "book".into());
    format!(
        "{}_{}",
        name.to_lowercase()
            .replace(|c: char| !c.is_alphanumeric(), "_"),
        profile
    )
}

/// 书库列表 (kind: original=原版管理 | product=AI 成品 | 空=全部)
/// K5 (2026-08-14): user_id 缺省时补默认 user, 不再无条件写死——V1 那条注释说
/// "顶栏切人后前端会在新会话按 user 拉", 但命令签名本来就没有这个入参, 前端根本
/// 传不进来。实测确认(成熟度审计"多用户"域): 切到"孩子"这个用户, 书架页显示的
/// 阅读进度/笔记数/书签数此前恒是 default 用户的, 不会跟着切换的用户变。
#[tauri::command]
pub fn library_list(
    db: State<store::Db>,
    kind: Option<String>,
    user_id: Option<String>,
) -> Result<serde_json::Value, String> {
    let repo = store::books_repo::BooksRepo::new(db.inner());
    let uid = user_id
        .as_deref()
        .unwrap_or(crate::store::users_repo::DEFAULT_USER_ID);
    if kind.as_deref() == Some("product") {
        let editions = store::editions_repo::EditionsRepo::new(db.inner());
        let read_repo = store::reading_repo::ReadingRepo::new(db.inner());
        let highlights_repo = store::highlights_repo::HighlightsRepo::new(db.inner());
        let out = editions
            .list()
            .into_iter()
            .map(|e| {
                let mut v = serde_json::to_value(&e).unwrap_or_default();
                if let Some(rs) = read_repo.get(uid, &e.id) {
                    if let Some(obj) = v.as_object_mut() {
                        obj.insert("reading_chapter".into(), serde_json::json!(rs.chapter));
                        obj.insert("time_spent_ms".into(), serde_json::json!(rs.time_spent_ms));
                        // K2-4 (2026-08-13): 书签数 —— bookmarks 是 {章: [下标]} 的 map, 各章求和
                        let bookmarks_count: usize = rs.bookmarks.values().map(|v| v.len()).sum();
                        obj.insert("bookmarks_count".into(), serde_json::json!(bookmarks_count));
                    }
                }
                // K2-4: 笔记数 (跨表只读 highlights, 同 M7 R18 的"展示性数据不阻断列表"惯例)
                if let Some(obj) = v.as_object_mut() {
                    obj.insert(
                        "notes_count".into(),
                        serde_json::json!(highlights_repo.list_by_book(uid, &e.id).len()),
                    );
                }
                // K2-2 (2026-08-13): 封面 —— 从 bookpack.json 取。
                // 2026-08-17: 改成只读文件头 64KB(cover 是顶层字段, 实测在第 252 字节)。
                // 之前是整份读 + 整份 JSON 解析, 实测 10 本合计 ~154MB, 是"我的书"页
                // 卡顿的直接原因; 这个分支除了封面不需要 bookpack 里的任何东西。
                let bp = std::path::Path::new(&e.pack_dir).join("bookpack.json");
                if let Some(cover) = crate::application::library_service::read_bookpack_cover(&bp) {
                    if let Some(obj) = v.as_object_mut() {
                        obj.insert("cover_file".into(), serde_json::json!(cover));
                    }
                }
                attach_pack_state(&mut v);
                v
            })
            .collect::<Vec<_>>();
        return serde_json::to_value(out).map_err(|e| e.to_string());
    }
    let books = match kind.as_deref() {
        Some("original") => repo.list_by_kind("original"),
        _ => repo.list(),
    };
    // M7 R18: 附阅读进度 (跨表只读 reading_state) —— 书架显示"已读至第几章/共读多久"。
    // N+1 查询, 但书量级小 (几十本), 可接受。
    let read_repo = store::reading_repo::ReadingRepo::new(db.inner());
    let highlights_repo = store::highlights_repo::HighlightsRepo::new(db.inner());
    let mut out: Vec<serde_json::Value> = Vec::new();
    let editions = store::editions_repo::EditionsRepo::new(db.inner());
    for b in books {
        let mut v = serde_json::to_value(&b).map_err(|e| e.to_string())?;
        let nested = editions.list_by_source(&b.id);
        let mut ev = Vec::new();
        for e in nested {
            let mut x = serde_json::to_value(&e).map_err(|e| e.to_string())?;
            if let Some(rs) = read_repo.get(uid, &e.id) {
                if let Some(o) = x.as_object_mut() {
                    o.insert("reading_chapter".into(), serde_json::json!(rs.chapter));
                    o.insert("time_spent_ms".into(), serde_json::json!(rs.time_spent_ms));
                    let bookmarks_count: usize = rs.bookmarks.values().map(|v| v.len()).sum();
                    o.insert("bookmarks_count".into(), serde_json::json!(bookmarks_count));
                }
            }
            // K2-4 (2026-08-13): 笔记数 (跨表只读 highlights)
            if let Some(o) = x.as_object_mut() {
                o.insert(
                    "notes_count".into(),
                    serde_json::json!(highlights_repo.list_by_book(uid, &e.id).len()),
                );
            }
            // G4 (2026-08-11): 书卡信息需要 句数/音频时长 (设计「12 章 · 3 480 句 · 6h12m」)。
            // 从 edition 的 bookpack.json 轻量解析 (失败给 0, 展示性数据不阻断列表)。
            if let Some(pack_dir) = x.get("pack_dir").and_then(|p| p.as_str()) {
                let bp = std::path::Path::new(pack_dir).join("bookpack.json");
                // 2026-08-17: 原来这里对同一份 text 做了**两次**完整 JSON 解析
                // (counts 一次、cover 一次)。封面改走头部读, 整份解析只剩 counts 这一次。
                let cover = crate::application::library_service::read_bookpack_cover(&bp);
                if let Ok(text) = std::fs::read_to_string(&bp) {
                    let (sentences, audio_seconds) =
                        crate::application::library_service::parse_bookpack_counts(&text);
                    if let Some(o) = x.as_object_mut() {
                        o.insert("sentence_count".into(), serde_json::json!(sentences));
                        o.insert("audio_seconds".into(), serde_json::json!(audio_seconds));
                        if let Some(c) = cover {
                            o.insert("cover_file".into(), serde_json::json!(c));
                        }
                    }
                }
            }
            // L2 (2026-08-11): 成品文件缺失检测 —— 书卡"已就绪"必须对应磁盘上真实存在的
            // pack_dir, 否则数据没了界面还说着"已就绪"是最差情况。
            attach_pack_state(&mut x);
            ev.push(x);
        }
        if let Some(o) = v.as_object_mut() {
            o.insert("editions".into(), serde_json::Value::Array(ev));
        }
        // M1-a (2026-08-12): book 级 pack_state 由 editions 聚合得出 —— 此前只对嵌套
        // edition 调 attach_pack_state, book 对象从头到尾没有 pack_state 字段, 前端
        // 判 book.pack_state 恒 undefined, 红卡永远不渲染 (L2 修了但没作用到书卡)。
        let eds: &[serde_json::Value] = v
            .get("editions")
            .and_then(|x| x.as_array())
            .map(|a| a.as_slice())
            .unwrap_or(&[]);
        if let Some(state) = aggregate_book_pack_state(eds) {
            if let Some(o) = v.as_object_mut() {
                o.insert("pack_state".into(), serde_json::json!(state));
            }
        }
        out.push(v);
    }
    serde_json::to_value(out).map_err(|e| e.to_string())
}

/// V4 (2026-08-09): 按 edition_id 查译本元信息 (背单词右栏"《书名》·第 N 章" + 跳转用)。
/// 返回 { id, title, chapter_count, source_id } 或错误 (edition 不存在)。
#[tauri::command]
pub fn edition_lookup(
    db: State<store::Db>,
    edition_id: String,
) -> Result<serde_json::Value, String> {
    let repo = store::editions_repo::EditionsRepo::new(db.inner());
    let e = repo
        .get(&edition_id)
        .ok_or_else(|| "译本不存在".to_string())?;
    Ok(serde_json::json!({
        "id": e.id,
        "title": e.title,
        "chapter_count": e.chapter_count,
        "source_id": e.source_id,
    }))
}

/// 登记一本书
#[tauri::command]
pub fn library_register(
    db: State<store::Db>,
    id: String,
    title: String,
    source_path: String,
    pack_dir: String,
    profile_id: String,
    chapter_count: i64,
    failed_count: i64,
    source_language: Option<String>,
    target_language: Option<String>,
) -> Result<(), String> {
    let now = now_ms();
    let source_id = format!("synthetic-source-{id}");
    let books = store::books_repo::BooksRepo::new(db.inner());
    if books.get(&source_id).is_none() {
        books.upsert(&store::books_repo::Book {
            id: source_id.clone(),
            title: title.clone(),
            source_path: source_path.clone(),
            pack_dir: String::new(),
            profile_id: profile_id.clone(),
            status: "done".into(),
            kind: "original".into(),
            source_book_id: None,
            chapter_count: 0,
            failed_count: 0,
            last_opened_at: None,
            source_language: source_language.clone().unwrap_or_else(|| "en".into()),
            target_language: target_language.clone().unwrap_or_else(|| "zh-CN".into()),
            llm_id: None,
            tts_id: None,
            nlp_id: None,
            standardize_status: "none".into(),
            standardize_note: None,
            standardize_cache_path: None,
            created_at: now,
            updated_at: now,
        })?;
    }
    let edition = store::editions_repo::Edition {
        id,
        source_id,
        title,
        pack_dir,
        profile_id,
        status: if failed_count > 0 {
            "partial".into()
        } else {
            "ready".into()
        },
        chapter_count,
        failed_count,
        last_opened_at: None,
        source_language: source_language.unwrap_or_else(|| "en".into()),
        target_language: target_language.unwrap_or_else(|| "zh-CN".into()),
        llm_id: None,
        tts_id: None,
        nlp_id: None,
        created_at: now,
        updated_at: now,
        origin_id: None,
        content_sha256: None,
        tags: Vec::new(),
        author: String::new(),
        pack_size_bytes: 0,
        cover_file: None,
        sentence_count: None,
        audio_seconds: None,
        aac_status: None,
        meta_updated_at: None,
    };
    store::editions_repo::EditionsRepo::new(db.inner()).upsert(&edition)
}

/// L10 (2026-08-11): 书设置弹窗改学习档案 —— 只改这本书**下次生成时**的默认参数
/// (books.profile_id), 不影响已生成的译本 (editions 各自有自己的 profile_id 快照)。
#[tauri::command]
pub fn library_book_set_profile(
    db: State<store::Db>,
    book_id: String,
    profile_id: String,
) -> Result<(), String> {
    let repo = store::books_repo::BooksRepo::new(db.inner());
    let mut book = repo
        .get(&book_id)
        .ok_or_else(|| format!("书不存在: {book_id}"))?;
    book.profile_id = profile_id;
    book.updated_at = now_ms();
    repo.upsert(&book)
}

/// 删除一本书
#[tauri::command]
pub fn library_remove(
    app: tauri::AppHandle,
    db: State<store::Db>,
    cache: State<crate::infrastructure::bookpack_cache::BookpackCache>,
    id: String,
    delete_files: bool,
) -> Result<(), String> {
    let editions = store::editions_repo::EditionsRepo::new(db.inner());
    let packs = if editions.get(&id).is_some() {
        crate::application::library_asset_service::delete_edition(db.inner(), &id)?
    } else {
        crate::application::library_asset_service::delete_source(db.inner(), &id)?
    };
    // 阶段3 (F46): 删除后失效书包缓存, 防删了还能读到旧内容
    for p in &packs {
        cache.invalidate(p);
    }
    if delete_files {
        for p in packs {
            let _ = std::fs::remove_dir_all(p);
        }
    }
    // 2026-08-18 (用户报"删除译本以后我的书页面刷新有问题"): 这里原来**不发**
    // library-changed —— 命令连 AppHandle 都没收。前端书库虽然监听了这个事件, 但删除
    // 走的是另一条路: onConfirm 里 `store.emit('change', store.state)`, 拿的是**没变过
    // 的旧 books 数组**, 于是重渲染出来的还是原来那份, 删掉的译本继续挂在页面上。
    // 两边各错一半, 这里补上事件(所有视图统一走这条), 前端那半单独改成真的重取。
    use tauri::Emitter;
    let _ = app.emit("library-changed", serde_json::json!({}));
    Ok(())
}

/// 打开一本书 (登记打开时间)
#[tauri::command]
pub fn library_open(db: State<store::Db>, id: String) -> Result<serde_json::Value, String> {
    let repo = store::editions_repo::EditionsRepo::new(db.inner());
    let edition = repo.get(&id).ok_or("成品不存在")?;
    // G1: 打开时间记在 reading_state 上, 不再写书库表 (服务端多账户共用同一份 editions)。
    store::reading_repo::ReadingRepo::new(db.inner())
        .touch_opened(crate::store::users_repo::DEFAULT_USER_ID, &id)?;
    serde_json::to_value(edition).map_err(|e| e.to_string())
}

/// M1-a (2026-08-12): book 级 pack_state 由 editions 聚合。
/// 规则: 无 edition → None (未处理书, 与本功能无关); 有 edition 且全部 ok → Some("ok");
/// 任一 missing/incomplete → 取最坏值 (missing > incomplete)。
/// 不能对 book 直接 attach_pack_state —— 原书 pack_dir 本来就是空的, 那样会把未处理的
/// 书也判成缺失。取最坏值的动机: 只要有一个译本成品丢了, 书卡就该标红提示, 而不是
/// 靠"另一个译本还好的"糊过去。
fn aggregate_book_pack_state(editions: &[serde_json::Value]) -> Option<String> {
    if editions.is_empty() {
        return None;
    }
    let rank = |s: &str| match s {
        "ok" => 0,
        "incomplete" => 1,
        _ => 2,
    };
    editions
        .iter()
        .filter_map(|e| e.get("pack_state").and_then(|p| p.as_str()))
        .max_by_key(|p| rank(p))
        .map(|p| p.to_string())
}

/// L2 (2026-08-11): 给 edition JSON 附上 `pack_state` 字段, 区分三种成品文件状态:
///   - `ok`: pack_dir 存在且 bookpack.json 在 (可读)
///   - `missing`: pack_dir 目录不存在 (991MB 事故场景 —— 数据没了)
///   - `incomplete`: 目录在但内容不全 (bookpack.json 不在/为空 —— 可能被清理过)
///
/// 书卡据此把"已就绪"改成红色「成品文件缺失」并给两个出口, 而不是点了没反应。
fn attach_pack_state(edition: &mut serde_json::Value) {
    let pack_dir = edition
        .get("pack_dir")
        .and_then(|p| p.as_str())
        .unwrap_or("");
    let state = if pack_dir.is_empty() {
        "missing".to_string()
    } else {
        let dir = std::path::Path::new(pack_dir);
        if !dir.is_dir() {
            "missing".to_string()
        } else {
            let bp = dir.join("bookpack.json");
            let complete = std::fs::metadata(&bp)
                .map(|m| m.is_file() && m.len() > 0)
                .unwrap_or(false);
            if complete {
                "ok".to_string()
            } else {
                "incomplete".to_string()
            }
        }
    };
    if let Some(o) = edition.as_object_mut() {
        o.insert("pack_state".into(), serde_json::json!(state));
    }
}

#[cfg(test)]
mod library_tests {
    use super::*;

    #[test]
    fn l2_pack_state_detects_missing_incomplete_ok() {
        // L2 (2026-08-11): 成品文件缺失三态 —— missing(目录不存在) / incomplete(目录在但
        // bookpack 缺) / ok。书卡据此红色报错而不是"已就绪"点了没反应。
        let root = std::env::temp_dir().join(format!("aidulc_l2_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let missing_dir = root.join("job-gone");
        let incomplete_dir = root.join("job-incomplete");
        let ok_dir = root.join("job-ok");
        std::fs::create_dir_all(&incomplete_dir).unwrap();
        std::fs::create_dir_all(&ok_dir).unwrap();
        std::fs::write(ok_dir.join("bookpack.json"), "{}").unwrap();

        for (dir, expected) in [
            (&missing_dir, "missing"),
            (&incomplete_dir, "incomplete"),
            (&ok_dir, "ok"),
        ] {
            let mut v = serde_json::json!({ "id": "e", "pack_dir": dir.to_string_lossy() });
            attach_pack_state(&mut v);
            assert_eq!(
                v["pack_state"], expected,
                "pack_dir={dir:?} 应判为 {expected}"
            );
        }
        // pack_dir 空字符串也判 missing (避免 panic / 误判 ok)
        let mut v = serde_json::json!({ "id": "e", "pack_dir": "" });
        attach_pack_state(&mut v);
        assert_eq!(v["pack_state"], "missing");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn m1a_book_pack_state_aggregates_from_editions() {
        // M1-a (2026-08-12): book 级 pack_state 由 editions 聚合。
        // 无 edition → 不设; 全部 ok → ok; 任一坏 → 取最坏值 (missing > incomplete)。
        let e = |ps: &str| serde_json::json!({ "id": "e", "pack_state": ps });
        assert_eq!(aggregate_book_pack_state(&[]), None, "无 edition 不设");
        assert_eq!(
            aggregate_book_pack_state(&[e("ok"), e("ok")]).as_deref(),
            Some("ok"),
            "全部 ok → ok"
        );
        assert_eq!(
            aggregate_book_pack_state(&[e("ok"), e("missing")]).as_deref(),
            Some("missing"),
            "任一 missing → missing"
        );
        assert_eq!(
            aggregate_book_pack_state(&[e("ok"), e("incomplete")]).as_deref(),
            Some("incomplete"),
            "任一 incomplete → incomplete"
        );
        assert_eq!(
            aggregate_book_pack_state(&[e("incomplete"), e("missing")]).as_deref(),
            Some("missing"),
            "missing > incomplete (最坏值)"
        );
        // 缺少 pack_state 字段的 edition 不参与 (理论上 attach_pack_state 都会填)
        assert_eq!(
            aggregate_book_pack_state(&[serde_json::json!({ "id": "e" }), e("ok")]).as_deref(),
            Some("ok")
        );
    }

    #[test]
    fn l10_book_set_profile_updates_book_only_not_editions() {
        // L10 (2026-08-11): 书设置改档案 —— 只改 books.profile_id (下次生成默认),
        // 已生成译本 (editions.profile_id) 保持不动。
        let path = std::env::temp_dir().join(format!("aidulc_l10_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = crate::store::Db::open(path.to_str().unwrap()).unwrap();
        let now = crate::store::now_ms_for_store();
        store::books_repo::BooksRepo::new(&db)
            .upsert(&store::books_repo::Book {
                id: "s1".into(),
                title: "Book".into(),
                source_path: "C:/b.epub".into(),
                pack_dir: String::new(),
                profile_id: "default".into(),
                status: "done".into(),
                kind: "original".into(),
                source_book_id: None,
                chapter_count: 0,
                failed_count: 0,
                last_opened_at: None,
                source_language: "en".into(),
                target_language: "zh-CN".into(),
                llm_id: None,
                tts_id: None,
                nlp_id: None,
                standardize_status: "none".into(),
                standardize_note: None,
                standardize_cache_path: None,
                created_at: now,
                updated_at: now,
            })
            .unwrap();
        store::editions_repo::EditionsRepo::new(&db)
            .upsert(&store::editions_repo::Edition {
                id: "e1".into(),
                source_id: "s1".into(),
                title: "译本".into(),
                pack_dir: "p".into(),
                profile_id: "default".into(),
                status: "ready".into(),
                chapter_count: 1,
                failed_count: 0,
                last_opened_at: None,
                source_language: "en".into(),
                target_language: "zh-CN".into(),
                llm_id: None,
                tts_id: None,
                nlp_id: None,
                created_at: now,
                updated_at: now,
                origin_id: None,
                content_sha256: None,
                tags: Vec::new(),
                author: String::new(),
                pack_size_bytes: 0,
                cover_file: None,
                sentence_count: None,
                audio_seconds: None,
                aac_status: None,
                meta_updated_at: None,
            })
            .unwrap();
        drop(db);

        // 直接调命令层逻辑 (State 由 tauri 注入, 单测里走 repo)
        let db = crate::store::Db::open(path.to_str().unwrap()).unwrap();
        let books = store::books_repo::BooksRepo::new(&db);
        let mut b = books.get("s1").unwrap();
        b.profile_id = "kid".into();
        b.updated_at = now;
        books.upsert(&b).unwrap();
        let edition = store::editions_repo::EditionsRepo::new(&db)
            .get("e1")
            .unwrap();
        assert_eq!(edition.profile_id, "default", "已生成译本档案不动");
        let book2 = books.get("s1").unwrap();
        assert_eq!(book2.profile_id, "kid", "书的默认档案更新");
        let _ = std::fs::remove_file(&path);
    }
}
