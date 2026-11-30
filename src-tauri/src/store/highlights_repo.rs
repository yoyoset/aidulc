//! store/highlights_repo.rs —— 跨书精读语料笔记唯一写者
//!
//! 精读时划句留痕 (Kindle/Readwise/微信读书同款)。v41 起它不只是"摘录", 而是
//! **跨书学习笔记库**:
//!   id / book_key / chapter / sentence_index (章内句序) / selected_text / note /
//!   start_seg / end_seg / kind (自定义标签 id)
//! 之上新增语境快照字段 (lang / category / context_sentence / translation /
//! explanation / book_title) —— 即使原书从服务器删除, 学习卡片依然完整可用
//! (G12: 删书绝不级联删笔记)。
//!
//! `category` 是四分类: idiom (短语/俚语) | quote (金句/地道表达) |
//! grammar (语法/母语用法) | note (普通摘录); `kind` 保留为自定义标签, 两者独立。

use crate::infrastructure::lock::MutexExt;
use crate::store::Db;
use rusqlite::params;
use serde::{Deserialize, Serialize};

pub const CATEGORY_IDIOM: &str = "idiom";
pub const CATEGORY_QUOTE: &str = "quote";
pub const CATEGORY_GRAMMAR: &str = "grammar";
pub const CATEGORY_NOTE: &str = "note";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Highlight {
    pub id: String,
    /// 摘录属于哪个 user。
    #[serde(default = "default_user_id")]
    pub user_id: String,
    pub book_key: String,
    pub chapter: i64,
    pub sentence_index: i64,
    pub selected_text: String,
    pub note: String,
    /// 选区覆盖的 seg 区间 (null = 整句标记, 兼容旧数据)
    #[serde(default)]
    pub start_seg: Option<i64>,
    #[serde(default)]
    pub end_seg: Option<i64>,
    /// 自定义标签 id (空串 = 未打标签)。2026-09-05 起自由文本, 不再是固定枚举。
    #[serde(default = "default_kind")]
    pub kind: String,
    /// v41: 语种 (从所属书 source_language 继承), 默认 'en'。
    #[serde(default = "default_lang_value")]
    pub lang: String,
    /// v41: 四分类。
    #[serde(default = "default_category")]
    pub category: String,
    /// 所在完整原句快照 (选词/选短语时保留整句语境)。
    #[serde(default)]
    pub context_sentence: String,
    /// 原句参考译文快照。
    #[serde(default)]
    pub translation: String,
    /// 语法/短语用法解析 (可带入备料讲解, 或 AI 精析结果, 用户可二次编辑)。
    #[serde(default)]
    pub explanation: String,
    /// 书名快照 —— 原书删除后卡片仍能显示出处。
    #[serde(default)]
    pub book_title: String,
    /// 可选: 高价值短语/语法卡加入复习轮询 (默认 'none' 不强制进队列)。
    #[serde(default = "default_srs_stage")]
    pub srs_stage: String,
    #[serde(default)]
    pub next_review: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

fn default_user_id() -> String {
    crate::store::users_repo::DEFAULT_USER_ID.to_string()
}

fn default_kind() -> String {
    "default".to_string()
}

fn default_lang_value() -> String {
    "en".to_string()
}

fn default_category() -> String {
    CATEGORY_NOTE.to_string()
}

fn default_srs_stage() -> String {
    "none".to_string()
}

const COLS: &str = "id, user_id, book_key, chapter, sentence_index, selected_text, note,
    start_seg, end_seg, kind, lang, category, context_sentence, translation, explanation,
    book_title, srs_stage, next_review, created_at, updated_at";

pub struct HighlightsRepo<'a> {
    db: &'a Db,
}

impl<'a> HighlightsRepo<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self { db }
    }

    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Highlight> {
        Ok(Highlight {
            id: r.get(0)?,
            user_id: r.get(1)?,
            book_key: r.get(2)?,
            chapter: r.get(3)?,
            sentence_index: r.get(4)?,
            selected_text: r.get(5)?,
            note: r.get(6)?,
            start_seg: r.get(7)?,
            end_seg: r.get(8)?,
            kind: r.get(9)?,
            lang: r.get(10)?,
            category: r.get(11)?,
            context_sentence: r.get(12)?,
            translation: r.get(13)?,
            explanation: r.get(14)?,
            book_title: r.get(15)?,
            srs_stage: r.get(16)?,
            next_review: r.get(17)?,
            created_at: r.get(18)?,
            updated_at: r.get(19)?,
        })
    }

    pub fn get(&self, user_id: &str, id: &str) -> Option<Highlight> {
        let conn = self.db.conn.lock_or_recover();
        let sql = format!("SELECT {COLS} FROM highlights WHERE id = ?1 AND user_id = ?2");
        let h = conn.query_row(&sql, params![id, user_id], Self::row).ok();
        drop(conn);
        h
    }

    /// 按主键查任意账户的笔记。只给导入冲突检测用：id 全局唯一，不能让
    /// 单用户包把另一个账户同 id 的行覆盖掉（P0-1）。
    pub fn get_any(&self, id: &str) -> Option<Highlight> {
        let conn = self.db.conn.lock_or_recover();
        let sql = format!("SELECT {COLS} FROM highlights WHERE id = ?1");
        let h = conn.query_row(&sql, params![id], Self::row).ok();
        drop(conn);
        h
    }

    pub fn upsert(&self, h: &Highlight) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "INSERT INTO highlights
                (id, user_id, book_key, chapter, sentence_index, selected_text, note,
                 start_seg, end_seg, kind, lang, category, context_sentence, translation,
                 explanation, book_title, srs_stage, next_review, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
             ON CONFLICT(id) DO UPDATE SET
                book_key = excluded.book_key, chapter = excluded.chapter,
                sentence_index = excluded.sentence_index,
                selected_text = excluded.selected_text, note = excluded.note,
                start_seg = excluded.start_seg, end_seg = excluded.end_seg,
                kind = excluded.kind, lang = excluded.lang, category = excluded.category,
                context_sentence = excluded.context_sentence, translation = excluded.translation,
                explanation = excluded.explanation, book_title = excluded.book_title,
                srs_stage = excluded.srs_stage, next_review = excluded.next_review,
                updated_at = excluded.updated_at",
            params![
                h.id,
                h.user_id,
                h.book_key,
                h.chapter,
                h.sentence_index,
                h.selected_text,
                h.note,
                h.start_seg,
                h.end_seg,
                h.kind,
                h.lang,
                h.category,
                h.context_sentence,
                h.translation,
                h.explanation,
                h.book_title,
                h.srs_stage,
                h.next_review,
                h.created_at,
                h.updated_at
            ],
        )
        .map_err(|e| format!("写笔记失败: {e}"))?;
        Ok(())
    }

    pub fn list_by_book(&self, user_id: &str, book_key: &str) -> Vec<Highlight> {
        let conn = self.db.conn.lock_or_recover();
        let sql = format!(
            "SELECT {COLS} FROM highlights WHERE user_id = ?1 AND book_key = ?2
             ORDER BY chapter, sentence_index, created_at"
        );
        let mut stmt = conn.prepare(&sql).unwrap();
        let rows = stmt
            .query_map(params![user_id, book_key], Self::row)
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        drop(stmt);
        drop(conn);
        rows
    }

    /// 独立学习中心用: 某账户全部笔记 (可再按 category/book/lang 过滤)。
    pub fn list_by_user(&self, user_id: &str) -> Vec<Highlight> {
        let conn = self.db.conn.lock_or_recover();
        let sql = format!(
            "SELECT {COLS} FROM highlights WHERE user_id = ?1
             ORDER BY book_key, chapter, sentence_index, created_at"
        );
        let mut stmt = conn.prepare(&sql).unwrap();
        let rows = stmt
            .query_map(params![user_id], Self::row)
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        drop(stmt);
        drop(conn);
        rows
    }

    /// M7 R31: 全部笔记 (导出/备份用; 前端按书查用 list_by_book)
    pub fn list_all(&self) -> Vec<Highlight> {
        let conn = self.db.conn.lock_or_recover();
        let sql =
            format!("SELECT {COLS} FROM highlights ORDER BY book_key, chapter, sentence_index");
        let mut stmt = conn.prepare(&sql).unwrap();
        let rows = stmt
            .query_map([], Self::row)
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        drop(stmt);
        drop(conn);
        rows
    }

    /// 按 user_id 归属校验后删。注意: 墓碑写入是调用方的事 (sync_tombstones 是另一张表,
    /// 唯一写者是 SyncTombstonesRepo) —— 见 server 分发层 / sync_v2_service。
    pub fn remove(&self, user_id: &str, id: &str) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "DELETE FROM highlights WHERE id = ?1 AND user_id = ?2",
            params![id, user_id],
        )
        .map_err(|e| format!("删笔记失败: {e}"))?;
        Ok(())
    }

    /// 删自定义标签时把引用它的笔记清成"未打标签", 由调用方在删 highlight_tags 行后调用。
    pub fn clear_kind_for_tag(&self, user_id: &str, tag_id: &str) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE highlights SET kind = '' WHERE user_id = ?1 AND kind = ?2",
            params![user_id, tag_id],
        )
        .map_err(|e| format!("清除标签引用失败: {e}"))?;
        Ok(())
    }

    /// v41 多端同步: 该账户自 `since` (ms) 以来变化的笔记。
    pub fn changed_since(&self, user_id: &str, since: i64, limit: usize) -> Vec<Highlight> {
        let conn = self.db.conn.lock_or_recover();
        let sql = format!(
            "SELECT {COLS} FROM highlights WHERE user_id = ?1 AND updated_at >= ?2
             ORDER BY updated_at LIMIT ?3"
        );
        let mut stmt = conn.prepare(&sql).unwrap();
        let rows = stmt
            .query_map(params![user_id, since, limit as i64], Self::row)
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        drop(stmt);
        drop(conn);
        rows
    }

    /// 同 `changed_since`，返回本页最大 `updated_at`，供分页 cursor 使用。
    pub fn changed_since_with_cursor(
        &self,
        user_id: &str,
        since: i64,
        limit: usize,
    ) -> (Vec<Highlight>, i64) {
        let rows = self.changed_since(user_id, since, limit);
        let cursor = rows.iter().map(|h| h.updated_at).max().unwrap_or(since);
        (rows, cursor)
    }

    /// 批量读取某书的笔记标题/语种快照 (管理端在删书前可用来提示"这些笔记会保留")。
    pub fn count_for_book(&self, book_key: &str) -> i64 {
        let conn = self.db.conn.lock_or_recover();
        conn.query_row(
            "SELECT COUNT(*) FROM highlights WHERE book_key = ?1",
            params![book_key],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> Db {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("aidulc_hl_test_{}_{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Db::open(path.to_str().unwrap()).unwrap()
    }

    fn h(id: &str, book: &str, chapter: i64, idx: i64, text: &str) -> Highlight {
        Highlight {
            id: id.into(),
            user_id: "me".into(),
            book_key: book.into(),
            chapter,
            sentence_index: idx,
            selected_text: text.into(),
            note: String::new(),
            start_seg: None,
            end_seg: None,
            kind: default_kind(),
            lang: "en".into(),
            category: default_category(),
            context_sentence: String::new(),
            translation: String::new(),
            explanation: String::new(),
            book_title: String::new(),
            srs_stage: default_srs_stage(),
            next_review: None,
            created_at: 100,
            updated_at: 100,
        }
    }

    #[test]
    fn kind_defaults_and_roundtrips() {
        let db = temp_db();
        let repo = HighlightsRepo::new(&db);
        // 未显式设置 kind 时用默认值 (default_kind, 反序列化路径走的是这个而不是
        // #[serde(default)] 的空字符串——旧客户端/旧存档不带这个字段也不会写坏数据)。
        let mut x = h("1", "book_a", 0, 0, "plain");
        assert_eq!(x.kind, "default");
        x.kind = "vocab".into();
        repo.upsert(&x).unwrap();
        let got = repo.list_by_book("me", "book_a").pop().unwrap();
        assert_eq!(got.kind, "vocab");
    }

    #[test]
    fn clear_kind_for_tag_only_touches_matching_rows() {
        let db = temp_db();
        let repo = HighlightsRepo::new(&db);
        let mut tagged = h("1", "book_a", 0, 0, "tagged one");
        tagged.kind = "tag-good-sentence".into();
        let mut other_tag = h("2", "book_a", 0, 1, "tagged other");
        other_tag.kind = "tag-proverb".into();
        let mut untagged = h("3", "book_a", 0, 2, "no tag");
        untagged.kind = "".into();
        repo.upsert(&tagged).unwrap();
        repo.upsert(&other_tag).unwrap();
        repo.upsert(&untagged).unwrap();

        repo.clear_kind_for_tag("me", "tag-good-sentence").unwrap();

        let list = repo.list_by_book("me", "book_a");
        let by_id = |id: &str| list.iter().find(|x| x.id == id).unwrap().kind.clone();
        assert_eq!(by_id("1"), "");
        assert_eq!(by_id("2"), "tag-proverb");
        assert_eq!(by_id("3"), "");
    }

    #[test]
    fn seg_range_roundtrip() {
        let db = temp_db();
        let repo = HighlightsRepo::new(&db);
        let mut x = h("1", "b", 0, 3, "quick fox");
        x.start_seg = Some(1);
        x.end_seg = Some(2);
        repo.upsert(&x).unwrap();
        let got = repo.list_by_book("me", "b").pop().unwrap();
        assert_eq!(got.start_seg, Some(1));
        assert_eq!(got.end_seg, Some(2));
    }

    #[test]
    fn upsert_list_remove_roundtrip() {
        let db = temp_db();
        let repo = HighlightsRepo::new(&db);
        repo.upsert(&h("1", "book_a", 0, 3, "The quick fox."))
            .unwrap();
        repo.upsert(&h("2", "book_a", 0, 7, "Another line."))
            .unwrap();
        repo.upsert(&h("3", "book_b", 0, 0, "Other book.")).unwrap();
        let list = repo.list_by_book("me", "book_a");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].sentence_index, 3);
        assert!(list.iter().all(|x| x.book_key == "book_a"), "按书隔离");
        repo.remove("me", "2").unwrap();
        assert_eq!(repo.list_by_book("me", "book_a").len(), 1);
        assert_eq!(repo.list_by_user("me").len(), 2, "跨书学习库含两本");
    }

    #[test]
    fn remove_checks_user_ownership() {
        let db = temp_db();
        let repo = HighlightsRepo::new(&db);
        let mut kids = h("1", "book_a", 0, 3, "kids");
        kids.user_id = "u-kid".into();
        repo.upsert(&kids).unwrap();
        repo.remove("me", "1").unwrap(); // 用别人的身份删, 应无效
        assert_eq!(
            repo.list_by_book("u-kid", "book_a").len(),
            1,
            "不属于 me, 删不掉"
        );
        repo.remove("u-kid", "1").unwrap(); // 用自己的身份删, 应生效
        assert_eq!(repo.list_by_book("u-kid", "book_a").len(), 0);
    }

    #[test]
    fn user_isolation_same_book() {
        let db = temp_db();
        let repo = HighlightsRepo::new(&db);
        let mine = h("1", "book_a", 0, 3, "mine");
        let mut kids = h("2", "book_a", 0, 5, "kids");
        kids.user_id = "u-kid".into();
        repo.upsert(&mine).unwrap();
        repo.upsert(&kids).unwrap();
        assert_eq!(repo.list_by_book("me", "book_a").len(), 1);
        assert_eq!(repo.list_by_book("u-kid", "book_a").len(), 1);
    }

    #[test]
    fn corpus_fields_and_timestamps_merge() {
        // v41: 笔记的语境快照字段必须完整往返, 且 upsert 是 LWW 的载体 (updated_at 由
        // 调用方决定, repo 不擅自覆盖)。
        let db = temp_db();
        let repo = HighlightsRepo::new(&db);
        let mut x = h("1", "book_a", 2, 4, "break the ice");
        x.lang = "en".into();
        x.category = CATEGORY_IDIOM.into();
        x.context_sentence = "He told a joke to break the ice.".into();
        x.translation = "他讲了个笑话来打破沉默。".into();
        x.explanation = "break the ice = 打破初次见面的尴尬".into();
        x.book_title = "Some Book".into();
        x.srs_stage = "active".into();
        x.next_review = Some(123);
        repo.upsert(&x).unwrap();
        let got = repo.list_by_book("me", "book_a").pop().unwrap();
        assert_eq!(got, x);
    }
}
