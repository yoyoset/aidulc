//! application/word_library_service/mod.rs —— 纯词库 (无歌单) 的列表 / 增删改 / 事件采集 (v43)
//!
//! 唯一权威: docs/03_WORD_LIBRARY_AND_STATS_V2_1.md。
//!
//! 排序公式是**纯整数**的 (CR-06): 前后端必须给出同一个顺序, 否则断网切回在线时
//! 词表会自己跳动。前端镜像在 `reader/core/word_sort_core.js`, 两者由
//! `contracts/fixtures/word_sort_cases.json` 的同一组 golden 用例锁住。
//!
//! 这张服务不建歌单、不碰 SRS 算法本身 (评分仍走 domain/srs), 只做:
//! 读 (vocab 物化汇总 + word_events 最近点击) → 算分 → 排序 → 分页;
//! 写 (加词回填历史点击 / 改释义 / 删词 + 墓碑 / 记事件 + 同事务递增汇总)。

mod mutations;
mod scoring;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use serde_json::{json, Value};

pub use mutations::{add_word, update_word};
pub use scoring::{
    filter_items, is_due, is_stubborn, priority_score, sort_items, FILTER_ALL, FILTER_CURRENT_BOOK,
    FILTER_STUBBORN, FILTER_TODAY, SORT_ADDED_DESC, SORT_CLICK_DESC, SORT_DUE_ASC,
    SORT_READING_PRIORITY,
};

use crate::domain::vocab::VOCAB_PROFILE_ID;
use crate::infrastructure::lock::MutexExt;
use crate::store::vocab_repo::{normalize_lang, VocabRepo, WordRow};
use crate::store::word_events_repo::WordEventsRepo;
use crate::store::Db;

/// 3 次查词触发"一键加入词库"提示的窗口 (docs/03 §3.2)。
pub const NUDGE_WINDOW_MS: i64 = 14 * 86_400_000;
pub const NUDGE_THRESHOLD: i64 = 3;
const DAY_MS: i64 = 86_400_000;
const WEEK_MS: i64 = 7 * DAY_MS;

/// 列表行。字段名与 docs/02 的 WordItemDTO 对齐 (snake_case, 前端直接用)。
#[derive(Debug, Clone, PartialEq)]
pub struct WordItem {
    pub lemma: String,
    pub lang: String,
    pub phonetic: String,
    pub brief_def: String,
    pub example_sentence: String,
    pub source_book_key: String,
    pub source_book_title: String,
    pub added_day: i64,
    pub created_at: i64,
    pub click_count: i64,
    pub recent_clicks_7d: i64,
    pub play_count: i64,
    pub last_clicked_at: i64,
    pub in_current_book: bool,
    pub priority_score: i64,
    pub srs_stage: String,
    pub next_review: i64,
    pub ease_factor: f64,
    pub note: String,
}

impl WordItem {
    pub fn to_json(&self) -> Value {
        json!({
            "lemma": self.lemma,
            "lang": self.lang,
            "phonetic": self.phonetic,
            "brief_def": self.brief_def,
            "example_sentence": self.example_sentence,
            "source_book_key": self.source_book_key,
            "source_book_title": self.source_book_title,
            "added_day": self.added_day,
            "created_at": self.created_at,
            "click_count": self.click_count,
            "recent_clicks_7d": self.recent_clicks_7d,
            "play_count": self.play_count,
            "last_clicked_at": self.last_clicked_at,
            "in_current_book": self.in_current_book,
            "priority_score": self.priority_score,
            "srs_stage": self.srs_stage,
            "next_review": self.next_review,
            "ease_factor": self.ease_factor,
            "note": self.note,
        })
    }
}

/// 本地日期 YYYYMMDD。走 SQLite 的 localtime, 与 v43 迁移的回填口径完全一致
/// (Rust 侧不引 chrono, 也就不会出现两套时区算法)。
pub fn local_day(db: &Db, now_ms: i64) -> i64 {
    let conn = db.conn.lock_or_recover();
    conn.query_row(
        "SELECT CAST(strftime('%Y%m%d', ?1, 'unixepoch', 'localtime') AS INTEGER)",
        [now_ms / 1000],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

/// 当前在读书: reading_state 里 last_opened_at 最新的一条 (docs/03 §2.1)。
pub fn current_book_key(db: &Db, user_id: &str) -> String {
    let conn = db.conn.lock_or_recover();
    conn.query_row(
        "SELECT book_key FROM reading_state WHERE user_id = ?1 AND book_key <> ''
         ORDER BY COALESCE(last_opened_at, position_updated_at, updated_at) DESC LIMIT 1",
        [user_id],
        |r| r.get(0),
    )
    .unwrap_or_default()
}

fn book_titles(db: &Db) -> HashMap<String, String> {
    crate::store::editions_repo::EditionsRepo::new(db)
        .list()
        .into_iter()
        .map(|e| (e.id, e.title))
        .collect()
}

fn build_item(
    row: WordRow,
    current_book: &str,
    recent: i64,
    clicked_in_book: bool,
    now_ms: i64,
    titles: &HashMap<String, String>,
) -> WordItem {
    let e = row.entry;
    let book_key = e.edition_id.clone().unwrap_or_default();
    let in_book = !current_book.is_empty() && (book_key == current_book || clicked_in_book);
    let due = is_due(&e.stage, e.next_review.unwrap_or(0), now_ms);
    WordItem {
        lemma: e.lemma.clone(),
        lang: normalize_lang(&e.lang),
        phonetic: e.phonetic.clone(),
        brief_def: e.meaning.clone(),
        example_sentence: e.context.clone(),
        source_book_title: titles.get(&book_key).cloned().unwrap_or_default(),
        source_book_key: book_key,
        added_day: row.added_day,
        created_at: e.added_at,
        click_count: row.click_count,
        recent_clicks_7d: recent,
        play_count: row.play_count,
        last_clicked_at: row.last_clicked_at,
        in_current_book: in_book,
        priority_score: priority_score(in_book, recent, row.click_count, due),
        srs_stage: e.stage.clone(),
        next_review: e.next_review.unwrap_or(0),
        ease_factor: e.ease_factor,
        note: String::new(),
    }
}

/// 列表查询参数 (对应 GET /api/v1/words 的 query)。
#[derive(Debug, Clone, Default)]
pub struct WordQuery {
    pub lang: String,
    pub sort: String,
    pub filter: String,
    pub book_key: String,
    /// 仅 filter=today 用; 0 = 由服务端按本地日期补。
    pub day: i64,
    pub q: String,
    pub offset: usize,
    pub limit: usize,
}

pub struct WordList {
    pub current_book_key: String,
    pub current_book_title: String,
    pub total: i64,
    pub items: Vec<WordItem>,
}

/// 列表主路径: 读一次 vocab (含汇总列) + 两次事件聚合 → 算分排序分页。
pub fn list_words(db: &Db, user_id: &str, q: &WordQuery, now_ms: i64) -> WordList {
    let (items, current, title) = all_items(db, user_id, &q.lang, &q.book_key, now_ms);
    let today = if q.day > 0 {
        q.day
    } else {
        local_day(db, now_ms)
    };
    let mut items = filter_items(items, &q.filter, today, &q.q);
    sort_items(&mut items, &q.sort, now_ms);
    let total = items.len() as i64;
    let offset = q.offset.min(items.len());
    let limit = if q.limit == 0 { 50 } else { q.limit.min(500) };
    let items = items.into_iter().skip(offset).take(limit).collect();
    WordList {
        current_book_title: title,
        current_book_key: current,
        total,
        items,
    }
}

/// 全量词库 (不分页)。统计页与"按日分组"需要完整集合。
pub fn all_items(
    db: &Db,
    user_id: &str,
    lang: &str,
    book_key: &str,
    now_ms: i64,
) -> (Vec<WordItem>, String, String) {
    let lang = normalize_lang(lang);
    let repo = VocabRepo::new(db).in_lang(&lang);
    let current = if book_key.trim().is_empty() {
        current_book_key(db, user_id)
    } else {
        book_key.trim().to_string()
    };
    let titles = book_titles(db);
    let events = WordEventsRepo::new(db);
    let recent = events.recent_click_counts(user_id, &lang, now_ms - WEEK_MS);
    let in_book = events.lemmas_clicked_in_book_since(user_id, &lang, &current, now_ms - WEEK_MS);
    let rows = repo.word_rows(user_id, VOCAB_PROFILE_ID);
    let items = rows
        .into_iter()
        .map(|row| {
            let lemma = row.entry.lemma.to_lowercase();
            let r = *recent.get(&lemma).unwrap_or(&0);
            let hit = in_book.contains(&lemma);
            build_item(row, &current, r, hit, now_ms, &titles)
        })
        .collect();
    let title = titles.get(&current).cloned().unwrap_or_default();
    (items, current, title)
}
