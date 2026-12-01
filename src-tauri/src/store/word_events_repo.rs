//! store/word_events_repo.rs —— 词库点击/听读/复习事件账本唯一写者 (v43, 2026-12-01)
//!
//! 为什么要有这张表 (docs/03 第一节): 2.0 的 `vocab` 只存 SRS 状态, 背词顺序与
//! "我现在在读哪本书、刚点了哪些词"完全脱节。事件账本是 Append-Only 的事实源,
//! `vocab` 上的 click_count / play_count / last_clicked_at 只是它的**物化汇总**,
//! 用于列表毫秒级读取 —— 两者在同一条事务里由 `bump_counters` 保持一致。
//!
//! 幂等铁律 (CR-02): `event_id` 主键 + `INSERT OR IGNORE`, 只有真的插入成功
//! (`rows_affected == 1`) 时才允许递增汇总列。离线设备重传同一批事件因此不会双计。

use crate::infrastructure::lock::MutexExt;
use crate::store::Db;
use rusqlite::params;
use serde::{Deserialize, Serialize};

/// 事件类型 (docs/03 §3.1)。未知类型一律按"只记事件、不动物化列"处理。
pub const EVENT_LOOKUP: &str = "lookup";
pub const EVENT_AUDIO_PLAY: &str = "audio_play";
pub const EVENT_SHADOW_READ: &str = "shadow_read";
pub const EVENT_MANUAL_ADD: &str = "manual_add";
pub const EVENT_REVIEW_AGAIN: &str = "review_again";
pub const EVENT_REVIEW_HARD: &str = "review_hard";
pub const EVENT_REVIEW_GOOD: &str = "review_good";
pub const EVENT_REVIEW_EASY: &str = "review_easy";

pub const EVENT_TYPES: [&str; 8] = [
    EVENT_LOOKUP,
    EVENT_AUDIO_PLAY,
    EVENT_SHADOW_READ,
    EVENT_MANUAL_ADD,
    EVENT_REVIEW_AGAIN,
    EVENT_REVIEW_HARD,
    EVENT_REVIEW_GOOD,
    EVENT_REVIEW_EASY,
];

/// 计入"最近点击"的事件类型 (排序公式的 recent_clicks_7d 口径)。
pub const CLICK_TYPES: [&str; 4] = [
    EVENT_LOOKUP,
    EVENT_AUDIO_PLAY,
    EVENT_SHADOW_READ,
    EVENT_REVIEW_AGAIN,
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WordEvent {
    pub event_id: String,
    pub lang: String,
    pub lemma: String,
    pub event_type: String,
    #[serde(default)]
    pub surface_form: String,
    #[serde(default)]
    pub context_sentence: String,
    #[serde(default)]
    pub book_key: String,
    #[serde(default = "minus_one")]
    pub chapter: i64,
    #[serde(default)]
    pub day: i64,
    #[serde(default)]
    pub created_at: i64,
    /// 只用于 JSON 往返; 落库时永远以会话里的 user_id 为准。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user_id: String,
}

fn minus_one() -> i64 {
    -1
}

/// 词形归一化 (docs/02 §5.3 B4)。
///
/// 只在**客户端没有给出规范 lemma**时生效 —— 判断依据是 `surface_form` 与 `lemma`
/// 相同 (离线兜底时前端只能传 `surface_form.toLowerCase()`)。服务端词典已经给出
/// lemma 的词直接信客户端, 避免把 `better` 这类合法词元改坏。
///
/// 覆盖范围刻意克制: 规则表 + 少量不规则动词。它只保证"同一词元的点击不分裂"
/// 这个下限, 不冒充完整 lemmatizer —— 真正的词形还原仍由查词链 (M5) 负责。
pub fn normalize_lemma(raw: &str) -> String {
    let w = raw.trim().to_lowercase();
    if w.is_empty() {
        return w;
    }
    if let Some(base) = IRREGULAR.iter().find(|(form, _)| *form == w) {
        return base.1.to_string();
    }
    if let Some(stem) = w.strip_suffix("ies") {
        if stem.len() >= 2 {
            return format!("{stem}y");
        }
    }
    if let Some(stem) = w.strip_suffix("ing") {
        if stem.len() >= 3 {
            return collapse_double(stem);
        }
    }
    if let Some(stem) = w.strip_suffix("ed") {
        if stem.len() >= 3 {
            return collapse_double(stem);
        }
    }
    if let Some(stem) = w.strip_suffix("es") {
        // watches -> watch, boxes -> box; 但 buses -> buse 这类误伤不可完全避免,
        // 因此只处理 s/x/z/ch/sh 结尾 (这些词的第二人称单数一定是 +es)。
        if stem.ends_with('s')
            || stem.ends_with('x')
            || stem.ends_with('z')
            || stem.ends_with("ch")
            || stem.ends_with("sh")
        {
            return stem.to_string();
        }
    }
    if let Some(stem) = w.strip_suffix('s') {
        if stem.len() >= 3 && !w.ends_with("ss") && !w.ends_with("us") && !w.ends_with("is") {
            return stem.to_string();
        }
    }
    w
}

/// running -> runn -> run (双写辅音收敛)
fn collapse_double(stem: &str) -> String {
    let bytes = stem.as_bytes();
    if bytes.len() >= 2 && bytes[bytes.len() - 1] == bytes[bytes.len() - 2] {
        return stem[..stem.len() - 1].to_string();
    }
    stem.to_string()
}

const IRREGULAR: [(&str, &str); 26] = [
    ("ran", "run"),
    ("runs", "run"),
    ("running", "run"),
    ("went", "go"),
    ("gone", "go"),
    ("goes", "go"),
    ("going", "go"),
    ("was", "be"),
    ("were", "be"),
    ("been", "be"),
    ("being", "be"),
    ("has", "have"),
    ("had", "have"),
    ("having", "have"),
    ("did", "do"),
    ("done", "do"),
    ("doing", "do"),
    ("said", "say"),
    ("says", "say"),
    ("took", "take"),
    ("taken", "take"),
    ("came", "come"),
    ("saw", "see"),
    ("seen", "see"),
    ("made", "make"),
    ("children", "child"),
];

/// 事件入库前的归一化: 只有"表面词形 = lemma"的离线兜底事件才做映射。
pub fn canonical_lemma(lemma: &str, surface_form: &str) -> String {
    let l = lemma.trim().to_lowercase();
    let s = surface_form.trim().to_lowercase();
    if !s.is_empty() && (l.is_empty() || l == s) {
        normalize_lemma(&s)
    } else {
        l
    }
}

pub struct WordEventsRepo<'a> {
    db: &'a Db,
}

impl<'a> WordEventsRepo<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self { db }
    }

    /// 幂等写入。返回 `true` = 新事件 (`rows_affected == 1`), 调用方据此决定
    /// 是否递增 vocab 汇总列 —— 重放同一 event_id 必须返回 false。
    pub fn insert_ignore(&self, user_id: &str, ev: &WordEvent) -> Result<bool, String> {
        if ev.event_id.trim().is_empty() {
            return Err("event_id 不能为空".into());
        }
        if ev.lemma.trim().is_empty() {
            return Err("lemma 不能为空".into());
        }
        if !EVENT_TYPES.contains(&ev.event_type.as_str()) {
            return Err(format!("未知事件类型: {}", ev.event_type));
        }
        let conn = self.db.conn.lock_or_recover();
        let n = conn
            .execute(
                "INSERT OR IGNORE INTO word_events
                    (event_id, user_id, lang, lemma, event_type, surface_form,
                     context_sentence, book_key, chapter, day, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    ev.event_id,
                    user_id,
                    crate::store::vocab_repo::normalize_lang(&ev.lang),
                    ev.lemma,
                    ev.event_type,
                    ev.surface_form,
                    ev.context_sentence,
                    ev.book_key,
                    ev.chapter,
                    ev.day,
                    ev.created_at,
                ],
            )
            .map_err(|e| format!("写 word_events 失败: {e}"))?;
        Ok(n > 0)
    }

    /// 最近 N 处**不同原句** (熟词僻义回溯, docs/02 第四节)。
    /// 同一句反复查只算一处; 没有原句快照的事件跳过。
    pub fn list_occurrences(
        &self,
        user_id: &str,
        lang: &str,
        lemma: &str,
        limit: usize,
    ) -> Vec<WordEvent> {
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = match conn.prepare(
            "SELECT event_id, lang, lemma, event_type, surface_form, context_sentence,
                    book_key, chapter, day, created_at
             FROM word_events
             WHERE user_id = ?1 AND lang = ?2 AND lemma = ?3 AND context_sentence <> ''
             ORDER BY created_at DESC
             LIMIT 200",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows: Vec<WordEvent> = stmt
            .query_map(
                params![
                    user_id,
                    crate::store::vocab_repo::normalize_lang(lang),
                    lemma.trim().to_lowercase()
                ],
                |r| {
                    Ok(WordEvent {
                        event_id: r.get(0)?,
                        lang: r.get(1)?,
                        lemma: r.get(2)?,
                        event_type: r.get(3)?,
                        surface_form: r.get(4)?,
                        context_sentence: r.get(5)?,
                        book_key: r.get(6)?,
                        chapter: r.get(7)?,
                        day: r.get(8)?,
                        created_at: r.get(9)?,
                        user_id: String::new(),
                    })
                },
            )
            .map(|it| it.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        drop(stmt);
        drop(conn);
        let mut seen = std::collections::HashSet::new();
        rows.into_iter()
            .filter(|e| seen.insert(e.context_sentence.clone()))
            .take(limit)
            .collect()
    }

    /// 近 `window_ms` 内某词元的 "点击" 次数 (lookup/audio_play/shadow_read/review_again)。
    pub fn count_clicks_since(&self, user_id: &str, lang: &str, lemma: &str, since_ms: i64) -> i64 {
        let conn = self.db.conn.lock_or_recover();
        conn.query_row(
            "SELECT COUNT(*) FROM word_events
             WHERE user_id = ?1 AND lang = ?2 AND lemma = ?3 AND created_at >= ?4
               AND event_type IN ('lookup','audio_play','shadow_read','review_again')",
            params![
                user_id,
                crate::store::vocab_repo::normalize_lang(lang),
                lemma.trim().to_lowercase(),
                since_ms
            ],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }

    /// 近 `window_ms` 内某词元指定类型的次数 (3 次晋升提示用)。
    pub fn count_type_since(
        &self,
        user_id: &str,
        lang: &str,
        lemma: &str,
        event_type: &str,
        since_ms: i64,
    ) -> i64 {
        let conn = self.db.conn.lock_or_recover();
        conn.query_row(
            "SELECT COUNT(*) FROM word_events
             WHERE user_id = ?1 AND lang = ?2 AND lemma = ?3 AND event_type = ?4
               AND created_at >= ?5",
            params![
                user_id,
                crate::store::vocab_repo::normalize_lang(lang),
                lemma.trim().to_lowercase(),
                event_type,
                since_ms
            ],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }

    /// 某本书内近 N 天是否点过某词 (in_current_book 的第二个条件)。
    pub fn clicked_in_book_since(
        &self,
        user_id: &str,
        lang: &str,
        lemma: &str,
        book_key: &str,
        since_ms: i64,
    ) -> bool {
        if book_key.is_empty() {
            return false;
        }
        let conn = self.db.conn.lock_or_recover();
        conn.query_row(
            "SELECT COUNT(*) FROM word_events
             WHERE user_id = ?1 AND lang = ?2 AND lemma = ?3 AND book_key = ?4
               AND created_at >= ?5",
            params![
                user_id,
                crate::store::vocab_repo::normalize_lang(lang),
                lemma.trim().to_lowercase(),
                book_key,
                since_ms
            ],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .unwrap_or(false)
    }

    /// 批量版 `count_clicks_since`: 一次查询拿整个词库的 7 天点击次数。
    /// 列表 500 词时逐词查询会变成 500 次 SQL (N+1), 这里按 lemma 聚合。
    pub fn recent_click_counts(
        &self,
        user_id: &str,
        lang: &str,
        since_ms: i64,
    ) -> std::collections::HashMap<String, i64> {
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = match conn.prepare(
            "SELECT lemma, COUNT(*) FROM word_events
             WHERE user_id = ?1 AND lang = ?2 AND created_at >= ?3
               AND event_type IN ('lookup','audio_play','shadow_read','review_again')
             GROUP BY lemma",
        ) {
            Ok(s) => s,
            Err(_) => return std::collections::HashMap::new(),
        };
        stmt.query_map(
            params![
                user_id,
                crate::store::vocab_repo::normalize_lang(lang),
                since_ms
            ],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )
        .map(|it| it.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
    }

    /// 近 N 天在某本书里点过的 lemma 集合 (in_current_book 的第二个条件)。
    pub fn lemmas_clicked_in_book_since(
        &self,
        user_id: &str,
        lang: &str,
        book_key: &str,
        since_ms: i64,
    ) -> std::collections::HashSet<String> {
        if book_key.is_empty() {
            return std::collections::HashSet::new();
        }
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = match conn.prepare(
            "SELECT DISTINCT lemma FROM word_events
             WHERE user_id = ?1 AND lang = ?2 AND book_key = ?3 AND created_at >= ?4
               AND event_type IN ('lookup','audio_play','shadow_read','review_again')",
        ) {
            Ok(s) => s,
            Err(_) => return std::collections::HashSet::new(),
        };
        stmt.query_map(
            params![
                user_id,
                crate::store::vocab_repo::normalize_lang(lang),
                book_key,
                since_ms
            ],
            |r| r.get::<_, String>(0),
        )
        .map(|it| it.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
    }

    /// 同步拉取: 30 天窗口由调用方通过 `since` 下限传入 (docs/02 §5.3 B2)。
    pub fn changed_since(&self, user_id: &str, since: i64, limit: usize) -> Vec<WordEvent> {
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = match conn.prepare(
            "SELECT event_id, lang, lemma, event_type, surface_form, context_sentence,
                    book_key, chapter, day, created_at
             FROM word_events WHERE user_id = ?1 AND created_at >= ?2
             ORDER BY created_at LIMIT ?3",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt
            .query_map(params![user_id, since, limit as i64], |r| {
                Ok(WordEvent {
                    event_id: r.get(0)?,
                    lang: r.get(1)?,
                    lemma: r.get(2)?,
                    event_type: r.get(3)?,
                    surface_form: r.get(4)?,
                    context_sentence: r.get(5)?,
                    book_key: r.get(6)?,
                    chapter: r.get(7)?,
                    day: r.get(8)?,
                    created_at: r.get(9)?,
                    user_id: String::new(),
                })
            })
            .map(|it| it.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        rows
    }

    pub fn changed_since_with_cursor(
        &self,
        user_id: &str,
        since: i64,
        limit: usize,
    ) -> (Vec<WordEvent>, i64) {
        let events = self.changed_since(user_id, since, limit);
        let cursor = events.iter().map(|e| e.created_at).max().unwrap_or(since);
        (events, cursor)
    }

    /// 日聚合 (统计条 daily_series): 返回 (day, added, clicks, plays, reviews)。
    /// added 取 vocab.added_day, 其余取事件表 —— 由 service 层合并, 这里只给事件侧。
    pub fn daily_counts(
        &self,
        user_id: &str,
        lang: &str,
        since_day: i64,
    ) -> Vec<(i64, i64, i64, i64)> {
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = match conn.prepare(
            "SELECT day,
                    SUM(CASE WHEN event_type IN ('lookup','audio_play','shadow_read','review_again')
                             THEN 1 ELSE 0 END) AS clicks,
                    SUM(CASE WHEN event_type IN ('audio_play','shadow_read') THEN 1 ELSE 0 END) AS plays,
                    SUM(CASE WHEN event_type IN ('review_again','review_hard','review_good','review_easy')
                             THEN 1 ELSE 0 END) AS reviews
             FROM word_events
             WHERE user_id = ?1 AND lang = ?2 AND day >= ?3
             GROUP BY day ORDER BY day",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        stmt.query_map(
            params![
                user_id,
                crate::store::vocab_repo::normalize_lang(lang),
                since_day
            ],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map(|it| it.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::users_repo::DEFAULT_USER_ID;

    fn temp_db() -> Db {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "aidulc_word_events_test_{}_{n}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        Db::open(path.to_str().unwrap()).unwrap()
    }

    fn ev(id: &str, lemma: &str, kind: &str) -> WordEvent {
        WordEvent {
            event_id: id.into(),
            lang: "en".into(),
            lemma: lemma.into(),
            event_type: kind.into(),
            surface_form: lemma.into(),
            context_sentence: "a sentence".into(),
            book_key: "bk".into(),
            chapter: 1,
            day: 20261201,
            created_at: 1000,
            user_id: String::new(),
        }
    }

    #[test]
    fn same_event_id_is_idempotent() {
        let db = temp_db();
        let repo = WordEventsRepo::new(&db);
        assert!(repo
            .insert_ignore("me", &ev("e1", "bank", EVENT_LOOKUP))
            .unwrap());
        assert!(!repo
            .insert_ignore("me", &ev("e1", "bank", EVENT_LOOKUP))
            .unwrap());
        assert_eq!(
            repo.count_type_since("me", "en", "bank", EVENT_LOOKUP, 0),
            1
        );
    }

    #[test]
    fn rejects_unknown_type_and_empty_id() {
        let db = temp_db();
        let repo = WordEventsRepo::new(&db);
        assert!(repo.insert_ignore("me", &ev("e2", "bank", "nope")).is_err());
        assert!(repo
            .insert_ignore("me", &ev("", "bank", EVENT_LOOKUP))
            .is_err());
    }

    #[test]
    fn occurrences_are_deduped_by_sentence_and_scoped_to_user() {
        let db = temp_db();
        let repo = WordEventsRepo::new(&db);
        let mut a = ev("e1", "address", EVENT_LOOKUP);
        a.context_sentence = "What is your address?".into();
        a.created_at = 10;
        let mut b = ev("e2", "address", EVENT_LOOKUP);
        b.context_sentence = "What is your address?".into();
        b.created_at = 20;
        let mut c = ev("e3", "address", EVENT_LOOKUP);
        c.context_sentence = "He addressed the crowd.".into();
        c.created_at = 30;
        for e in [&a, &b, &c] {
            repo.insert_ignore(DEFAULT_USER_ID, e).unwrap();
        }
        repo.insert_ignore("someone-else", &c).unwrap();
        let got = repo.list_occurrences(DEFAULT_USER_ID, "en", "address", 5);
        assert_eq!(got.len(), 2, "同句去重, 且只看自己的事件");
        assert_eq!(got[0].context_sentence, "He addressed the crowd.");
    }

    #[test]
    fn canonical_lemma_only_rewrites_offline_surface_forms() {
        assert_eq!(canonical_lemma("running", "running"), "run");
        assert_eq!(canonical_lemma("ran", "ran"), "run");
        assert_eq!(canonical_lemma("studies", "studies"), "study");
        // 词典已给规范 lemma 时不动 (better 不能被拆成 bett)
        assert_eq!(canonical_lemma("good", "better"), "good");
        assert_eq!(canonical_lemma("address", "addressed"), "address");
    }

    #[test]
    fn clicks_in_current_book_window() {
        let db = temp_db();
        let repo = WordEventsRepo::new(&db);
        let mut e = ev("e1", "bank", EVENT_LOOKUP);
        e.created_at = 5_000;
        repo.insert_ignore("me", &e).unwrap();
        assert!(repo.clicked_in_book_since("me", "en", "bank", "bk", 4_000));
        assert!(!repo.clicked_in_book_since("me", "en", "bank", "bk", 6_000));
        assert!(!repo.clicked_in_book_since("me", "en", "bank", "other", 0));
    }

    #[test]
    fn daily_counts_group_by_day_and_type() {
        let db = temp_db();
        let repo = WordEventsRepo::new(&db);
        let mut a = ev("e1", "bank", EVENT_LOOKUP);
        a.day = 20261201;
        let mut b = ev("e2", "bank", EVENT_AUDIO_PLAY);
        b.day = 20261201;
        let mut c = ev("e3", "bank", EVENT_REVIEW_GOOD);
        c.day = 20261202;
        for e in [&a, &b, &c] {
            repo.insert_ignore("me", e).unwrap();
        }
        let rows = repo.daily_counts("me", "en", 20261201);
        assert_eq!(rows, vec![(20261201, 2, 1, 0), (20261202, 0, 0, 1)]);
    }
}
