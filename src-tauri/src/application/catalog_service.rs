//! application/catalog_service.rs —— 书目可见性与 catalog 投影的单一策略 (P2-1 / P2-2)
//!
//! 为什么单独成模块: 可见性现在散落在 `server/v1_catalog.rs::book_visible` 一处,
//! 但同一条规则要服务 catalog、bundle、章节、媒体、invoke 等多个入口。每个入口
//! 自己写一遍语言/标签判断, 迟早出现"catalog 看不到、直接拿 ID 却能读"的漏洞。
//! 这里只做纯策略 + 只读查询, 不写任何表。
//!
//! 规则 (与 contracts/README 里的账户语义一致):
//!  1. `languages` 为空 = 不限语种; 否则必须命中 `source_language` (大小写不敏感)。
//!  2. `allowed_tags` 为空 = 该语种全部可见; 否则书的 tags 与白名单有交集。
//!  3. 管理员读取路径默认可见全部 (书库归管理员维护), 这条以显式 `admin_bypass`
//!     表达, 管理端点仍然用 `require_admin` 而不是复用这里绕过鉴权。
//!  4. 不知道 ID / 不可见, 对读者一律是"不存在"(404), 不区分"存在但没权限",
//!     避免通过状态码枚举别人的书单。

use crate::store::editions_repo::{Edition, EditionsRepo};
use crate::store::users_repo::{UsersRepo, ROLE_ADMIN};
use crate::store::Db;

/// 目录递归体积 (供 catalog 统计/管理台存储用量共用)。
pub fn dir_size(path: &std::path::Path) -> i64 {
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

/// P2-2b: catalog 列表的元数据解析。已物化 (`meta_updated_at` 非空) 就直接用列;
/// 首次访问解析一次 bookpack 并写回, 之后稳态列表不再读整本包。
/// AAC 状态不物化: 它会随转码进度变化, 每次按目录实时判定 (只 stat, 不读包)。
pub fn resolve_meta(
    db: &Db,
    data_dir: &std::path::Path,
    can_transcode: bool,
    e: &Edition,
) -> CatalogMeta {
    let pack = std::path::Path::new(&e.pack_dir);
    let mut meta = if e.meta_updated_at.is_some() {
        CatalogMeta {
            cover_file: e.cover_file.clone(),
            sentence_count: e.sentence_count,
            audio_seconds: e.audio_seconds,
            aac_status: None,
        }
    } else {
        let bp = pack.join("bookpack.json");
        let cover = crate::application::library_service::read_bookpack_cover(&bp);
        let counts = std::fs::read_to_string(&bp)
            .ok()
            .map(|text| crate::application::library_service::parse_bookpack_counts(&text));
        let m = CatalogMeta {
            cover_file: cover.clone(),
            sentence_count: counts.map(|(s, _)| s),
            audio_seconds: counts.map(|(_, a)| a),
            aac_status: None,
        };
        // 回填失败只影响性能, 不影响本次响应。
        let _ = EditionsRepo::new(db).set_meta(
            &e.id,
            m.cover_file.as_deref(),
            m.sentence_count,
            m.audio_seconds,
            None,
        );
        m
    };
    if pack.join("audio").is_dir() {
        meta.aac_status = Some(aac_state(e, data_dir, can_transcode).to_string());
    }
    meta
}

/// 读者可见性 (纯函数): 不涉及角色, 只看账户的语言白名单与标签白名单。
pub fn reader_can_view(edition: &Edition, languages: &[String], allowed_tags: &[String]) -> bool {
    let lang_ok = languages.is_empty()
        || languages
            .iter()
            .any(|l| l.eq_ignore_ascii_case(&edition.source_language));
    if !lang_ok {
        return false;
    }
    if allowed_tags.is_empty() {
        return true;
    }
    edition
        .tags
        .iter()
        .any(|t| allowed_tags.iter().any(|a| a.eq_ignore_ascii_case(t)))
}

/// 一个账户的读取视角。`admin_bypass` 必须显式构造, 不允许调用方"顺便"传 true。
#[derive(Debug, Clone)]
pub struct Viewer {
    pub user_id: String,
    pub languages: Vec<String>,
    pub allowed_tags: Vec<String>,
    pub admin_bypass: bool,
}

impl Viewer {
    /// 读者视角: 严格按账户语言/标签; 管理员也不例外 —— 管理员可以把书加进自己的
    /// 语言/标签白名单, 但 reader 路径不做角色旁路 (与 catalog 的口径一致)。
    pub fn for_user(db: &Db, user_id: &str) -> Option<Viewer> {
        let u = UsersRepo::new(db).get(user_id)?;
        Some(Viewer {
            user_id: u.id.clone(),
            languages: u.languages.clone(),
            allowed_tags: u.allowed_tags.clone(),
            admin_bypass: false,
        })
    }

    /// 管理视角: 书库控制台/管理端点显式要求"全库可见"。调用方必须自己先
    /// `require_admin`, 这个构造函数不代替鉴权。
    pub fn for_management(db: &Db, user_id: &str) -> Option<Viewer> {
        let mut v = Viewer::for_user(db, user_id)?;
        let u = UsersRepo::new(db).get(user_id)?;
        v.admin_bypass = u.role == ROLE_ADMIN;
        Some(v)
    }

    pub fn can_view(&self, edition: &Edition) -> bool {
        self.admin_bypass || reader_can_view(edition, &self.languages, &self.allowed_tags)
    }
}

/// 读者视角下按 ID 取书; 不可见/不存在都返回 None, 调用方统一映射成 404。
pub fn visible_edition(db: &Db, user_id: &str, edition_id: &str) -> Option<Edition> {
    let viewer = Viewer::for_user(db, user_id)?;
    let e = EditionsRepo::new(db).get(edition_id)?;
    if viewer.can_view(&e) {
        Some(e)
    } else {
        None
    }
}

/// 读者视角的整份书单 (catalog / library_list / offline bundle 共用同一顺序)。
pub fn visible_editions(db: &Db, user_id: &str) -> Vec<Edition> {
    let Some(viewer) = Viewer::for_user(db, user_id) else {
        return Vec::new();
    };
    EditionsRepo::new(db)
        .list()
        .into_iter()
        .filter(|e| viewer.can_view(e))
        .collect()
}

/// 媒体/章节读取的兜底: 这个 pack_dir 是否属于当前读者可见的某本书。
/// 旧前端仍传 basePath, 在调用方切到 edition ID 之前, 用这一层把"任意路径"关掉。
pub fn pack_dir_visible(db: &Db, user_id: &str, pack_dir: &str) -> bool {
    if pack_dir.trim().is_empty() {
        return false;
    }
    let want = std::path::Path::new(pack_dir);
    visible_editions(db, user_id)
        .iter()
        .any(|e| !e.pack_dir.is_empty() && std::path::Path::new(&e.pack_dir) == want)
}

/// 详情/列表共用的显式 catalog DTO。
///
/// 为什么不再 `serde_json::to_value(&Edition)`: 整行序列化会把 `pack_dir`(服务器
/// 绝对路径)、`source_id`、`profile_id`、`origin_id` 等内部字段直接下发, 客户端
/// 一旦依赖就再也收不回来, 也是信息泄漏面。这里逐字段列出, 新增字段必须显式加。
#[derive(Debug, Clone, Default)]
pub struct CatalogMeta {
    pub cover_file: Option<String>,
    pub sentence_count: Option<i64>,
    pub audio_seconds: Option<i64>,
    /// `bundled/ready/pending/unavailable/not_applicable`; None = 不下发该字段。
    pub aac_status: Option<String>,
}

pub fn catalog_dto(
    e: &Edition,
    reading: Option<&crate::store::reading_repo::ReadingState>,
    meta: CatalogMeta,
) -> serde_json::Value {
    use serde_json::json;
    // 无阅读记录时 last_opened_at=0 (契约值), 不再"缺字段"让客户端各自猜。
    let (chapter, position_ms, time_spent_ms, last_opened_at, position_updated_at) = match reading {
        Some(rs) => (
            rs.chapter,
            rs.position_ms,
            rs.time_spent_ms,
            rs.last_opened_at,
            rs.position_updated_at,
        ),
        None => (0, 0, 0, 0, 0),
    };
    let mut v = json!({
        "id": e.id,
        "title": e.title,
        "author": e.author,
        "source_language": e.source_language,
        "target_language": e.target_language,
        "tags": e.tags,
        "status": e.status,
        "chapter_count": e.chapter_count,
        "pack_size_bytes": e.pack_size_bytes,
        "content_sha256": e.content_sha256,
        "reading_chapter": chapter,
        "reading_position_ms": position_ms,
        "reading_time_ms": time_spent_ms,
        "last_opened_at": last_opened_at,
        "position_updated_at": position_updated_at,
        "created_at": e.created_at,
        "updated_at": e.updated_at,
    });
    let obj = v.as_object_mut().expect("catalog_dto is object");
    if let Some(c) = meta.cover_file {
        obj.insert("cover_file".into(), json!(c));
    }
    if let Some(n) = meta.sentence_count {
        obj.insert("sentence_count".into(), json!(n));
    }
    if let Some(s) = meta.audio_seconds {
        obj.insert("audio_seconds".into(), json!(s));
    }
    if let Some(a) = meta.aac_status {
        obj.insert("aac_status".into(), json!(a));
    }
    v
}

/// AAC 六态里的可判定部分: 没有 audio/ = not_applicable, 已带 aac = bundled,
/// 服务端没有 ffmpeg = unavailable, 全部转好 = ready, 其余 = pending。
/// `failed` 需要转码失败账本, 当前 transcode 只写 .tmp 不留失败记录, 所以这里
/// 不伪造 failed —— 契约保留该值, 等账本落地后再产出 (docs/V2_EXECUTION_LOG.md 记录)。
pub fn aac_state(e: &Edition, data_dir: &std::path::Path, can_transcode: bool) -> &'static str {
    let pack = std::path::Path::new(&e.pack_dir);
    if !pack.join("audio").is_dir() {
        return "not_applicable";
    }
    let st = crate::application::audio_transcode_service::aac_status(data_dir, &e.id, pack);
    if st == "bundled" {
        return "bundled";
    }
    if !can_transcode {
        return "unavailable";
    }
    st
}

#[cfg(test)]
mod dto_tests {
    use super::*;

    fn edition() -> Edition {
        Edition {
            id: "e1".into(),
            source_id: "s1".into(),
            title: "书名".into(),
            pack_dir: "/srv/books/e1".into(),
            profile_id: "default".into(),
            status: "ready".into(),
            chapter_count: 12,
            failed_count: 0,
            last_opened_at: Some(123),
            source_language: "en".into(),
            target_language: "zh-CN".into(),
            llm_id: None,
            tts_id: None,
            nlp_id: None,
            created_at: 1,
            updated_at: 2,
            origin_id: Some("origin".into()),
            content_sha256: Some("sha".into()),
            tags: vec!["kids".into()],
            author: "作者".into(),
            pack_size_bytes: 99,
            cover_file: None,
            sentence_count: None,
            audio_seconds: None,
            aac_status: None,
            meta_updated_at: None,
        }
    }

    #[test]
    fn catalog_dto_has_explicit_fields_and_no_internals() {
        let v = catalog_dto(&edition(), None, CatalogMeta::default());
        for leaked in ["pack_dir", "source_id", "profile_id", "origin_id"] {
            assert!(v.get(leaked).is_none(), "{leaked} 不应下发: {v}");
        }
        assert_eq!(v["last_opened_at"], 0, "无阅读记录必须是 0");
        assert_eq!(v["reading_chapter"], 0);
        assert_eq!(v["title"], "书名");
        assert_eq!(v["chapter_count"], 12);
        assert_eq!(v["content_sha256"], "sha");
    }

    #[test]
    fn catalog_dto_merges_reading_and_meta() {
        let rs = crate::store::reading_repo::ReadingState {
            user_id: "u".into(),
            book_key: "e1".into(),
            chapter: 3,
            position_ms: 5000,
            bookmarks: Default::default(),
            verified: Default::default(),
            time_spent_ms: 60000,
            position_updated_at: 700,
            last_opened_at: 800,
        };
        let v = catalog_dto(
            &edition(),
            Some(&rs),
            CatalogMeta {
                cover_file: Some("covers/a.jpg".into()),
                sentence_count: Some(120),
                audio_seconds: Some(3600),
                aac_status: Some("ready".into()),
            },
        );
        assert_eq!(v["reading_chapter"], 3);
        assert_eq!(v["last_opened_at"], 800);
        assert_eq!(v["cover_file"], "covers/a.jpg");
        assert_eq!(v["aac_status"], "ready");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edition(lang: &str, tags: &[&str]) -> Edition {
        let mut e = Edition {
            id: "e1".into(),
            source_id: "s1".into(),
            title: "t".into(),
            pack_dir: "/p".into(),
            profile_id: "default".into(),
            status: "ready".into(),
            chapter_count: 1,
            failed_count: 0,
            last_opened_at: None,
            source_language: lang.into(),
            target_language: "zh-CN".into(),
            llm_id: None,
            tts_id: None,
            nlp_id: None,
            created_at: 1,
            updated_at: 1,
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
        e.tags = tags.iter().map(|s| s.to_string()).collect();
        e
    }

    #[test]
    fn language_whitelist_blocks_other_languages() {
        let e = edition("ja", &[]);
        assert!(!reader_can_view(&e, &["en".to_string()], &[]));
        assert!(reader_can_view(&e, &["JA".to_string()], &[]));
        assert!(reader_can_view(&e, &[], &[]));
    }

    #[test]
    fn empty_allowed_tags_means_all_visible() {
        let e = edition("en", &["kids"]);
        assert!(reader_can_view(&e, &["en".to_string()], &[]));
    }

    #[test]
    fn tag_whitelist_needs_intersection_case_insensitive() {
        let e = edition("en", &["kids"]);
        assert!(reader_can_view(&e, &[], &["KIDS".to_string()]));
        assert!(!reader_can_view(&e, &[], &["adult".to_string()]));
    }

    #[test]
    fn admin_bypass_is_explicit_and_only_admin() {
        let e = edition("ja", &["restricted"]);
        let admin = Viewer {
            user_id: "a".into(),
            languages: vec!["en".into()],
            allowed_tags: vec![],
            admin_bypass: true,
        };
        let reader = Viewer {
            user_id: "r".into(),
            languages: vec!["en".into()],
            allowed_tags: vec![],
            admin_bypass: false,
        };
        assert!(admin.can_view(&e));
        assert!(!reader.can_view(&e));
    }
}
