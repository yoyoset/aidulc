//! application/word_library_service.rs —— 纯词库 (无歌单) 的列表 / 增删改 / 事件采集 (v43)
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

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::domain::vocab::{VocabEntry, VOCAB_PROFILE_ID};
use crate::infrastructure::lock::MutexExt;
use crate::store::vocab_repo::{normalize_lang, VocabRepo, WordRow};
use crate::store::word_events_repo::{
    canonical_lemma, WordEvent, WordEventsRepo, EVENT_AUDIO_PLAY, EVENT_MANUAL_ADD,
};
use crate::store::Db;

pub const SORT_READING_PRIORITY: &str = "reading_priority";
pub const SORT_CLICK_DESC: &str = "click_desc";
pub const SORT_ADDED_DESC: &str = "added_desc";
pub const SORT_DUE_ASC: &str = "due_asc";
pub const FILTER_ALL: &str = "all";
pub const FILTER_CURRENT_BOOK: &str = "current_book";
pub const FILTER_TODAY: &str = "today";
pub const FILTER_STUBBORN: &str = "stubborn";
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

/// 排序分 (docs/03 §2.2)。整数运算, 溢出边界已被 clamp 夹住。
pub fn priority_score(
    in_current_book: bool,
    recent_clicks_7d: i64,
    click_count: i64,
    is_due: bool,
) -> i64 {
    let cb = if in_current_book { 1000 } else { 0 };
    let recent = recent_clicks_7d.clamp(0, 50) * 100;
    let total = click_count.clamp(0, 500) * 10;
    let due = if is_due { 50 } else { 0 };
    cb + recent + total + due
}

pub fn is_due(stage: &str, next_review: i64, now_ms: i64) -> bool {
    stage == "new" || (next_review > 0 && next_review <= now_ms)
}

pub fn is_stubborn(item: &WordItem) -> bool {
    item.click_count >= 3
        && (item.srs_stage == "new" || item.srs_stage == "learning" || item.ease_factor < 2.0)
}

/// 4 级 Tie-Breaker (docs/03 §2.2), 分页稳定: 同分同时间也要靠 lemma 兜底。
pub fn sort_items(items: &mut [WordItem], sort: &str, now_ms: i64) {
    match sort {
        SORT_CLICK_DESC => items.sort_by(|a, b| {
            b.click_count
                .cmp(&a.click_count)
                .then(b.last_clicked_at.cmp(&a.last_clicked_at))
                .then(a.lemma.cmp(&b.lemma))
        }),
        SORT_ADDED_DESC => items.sort_by(|a, b| {
            b.added_day
                .cmp(&a.added_day)
                .then(b.created_at.cmp(&a.created_at))
                .then(a.lemma.cmp(&b.lemma))
        }),
        SORT_DUE_ASC => items.sort_by(|a, b| {
            let due_a = is_due(&a.srs_stage, a.next_review, now_ms);
            let due_b = is_due(&b.srs_stage, b.next_review, now_ms);
            due_b
                .cmp(&due_a)
                .then(a.next_review.cmp(&b.next_review))
                .then(a.lemma.cmp(&b.lemma))
        }),
        _ => items.sort_by(|a, b| {
            b.priority_score
                .cmp(&a.priority_score)
                .then(b.last_clicked_at.cmp(&a.last_clicked_at))
                .then(b.created_at.cmp(&a.created_at))
                .then(a.lemma.cmp(&b.lemma))
        }),
    }
}

/// 4 种筛选。`day` 只在 filter=today 时用 (0 = 未知日期)。
pub fn filter_items(items: Vec<WordItem>, filter: &str, day: i64, q: &str) -> Vec<WordItem> {
    let needle = q.trim().to_lowercase();
    items
        .into_iter()
        .filter(|it| match filter {
            FILTER_CURRENT_BOOK => it.in_current_book,
            FILTER_TODAY => day > 0 && it.added_day == day,
            FILTER_STUBBORN => is_stubborn(it),
            _ => true,
        })
        .filter(|it| {
            needle.is_empty()
                || it.lemma.to_lowercase().contains(&needle)
                || it.brief_def.to_lowercase().contains(&needle)
        })
        .collect()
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

/// POST /words: 新增或更新内容。自动回填历史点击 + 记一条 manual_add。
pub fn add_word(
    db: &Db,
    user_id: &str,
    body: &Value,
    now_ms: i64,
) -> Result<(WordItem, bool), String> {
    let lang = normalize_lang(body.get("lang").and_then(|v| v.as_str()).unwrap_or("en"));
    let raw = body
        .get("lemma")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if raw.is_empty() {
        return Err("lemma 不能为空".into());
    }
    let lemma = canonical_lemma(&raw, raw.as_str());
    let repo = VocabRepo::new(db).in_lang(&lang);
    let existed = repo.get(user_id, VOCAB_PROFILE_ID, &lemma).is_some();
    let today = local_day(db, now_ms);
    let entry = VocabEntry {
        lang: lang.clone(),
        word: body
            .get("word")
            .and_then(|v| v.as_str())
            .unwrap_or(&lemma)
            .to_string(),
        lemma: lemma.clone(),
        pos: body
            .get("pos")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        meaning: body
            .get("brief_def")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        sense_id: None,
        phonetic: body
            .get("phonetic")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        context: body
            .get("example_sentence")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        level: String::new(),
        collocations: vec![],
        deep_data: Value::Null,
        stage: "new".into(),
        interval: 0.0,
        interval_ms: 0,
        ease_factor: 2.5,
        next_review: None,
        reviews: 0,
        last_review: None,
        last_grade: None,
        added_at: now_ms,
        updated_at: now_ms,
        edition_id: body
            .get("source_book_key")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string()),
        chapter_index: None,
        sentence_index: None,
    };
    repo.upsert_content(entry, user_id, VOCAB_PROFILE_ID)?;
    // 回填该词历史点击 (加入词库不丢频次) + 记 manual_add。
    let events = WordEventsRepo::new(db);
    let clicks = events.count_clicks_since(user_id, &lang, &lemma, 0);
    let plays = events.count_type_since(user_id, &lang, &lemma, EVENT_AUDIO_PLAY, 0);
    repo.backfill_counters(
        user_id,
        VOCAB_PROFILE_ID,
        &lemma,
        &crate::store::vocab_repo::CounterSnapshot {
            click_count: clicks,
            play_count: plays,
            last_clicked_at: now_ms,
            added_day: today,
        },
    )?;
    let ev = WordEvent {
        event_id: format!("manual-{now_ms}-{lemma}"),
        lang: lang.clone(),
        lemma: lemma.clone(),
        event_type: EVENT_MANUAL_ADD.into(),
        surface_form: raw,
        context_sentence: String::new(),
        book_key: String::new(),
        chapter: -1,
        day: today,
        created_at: now_ms,
        user_id: String::new(),
    };
    if events.insert_ignore(user_id, &ev)? {
        repo.bump_counters(user_id, VOCAB_PROFILE_ID, &lemma, EVENT_MANUAL_ADD, now_ms)?;
    }
    let q = WordQuery {
        lang: lang.clone(),
        ..Default::default()
    };
    let items = list_words(db, user_id, &q, now_ms).items;
    let item = items
        .into_iter()
        .find(|i| i.lemma == lemma)
        .ok_or("写入后读取失败")?;
    Ok((item, !existed))
}

/// PATCH /words/:lang/:lemma: 只改释义/笔记/SRS 阶段, 不动点击汇总。
pub fn update_word(
    db: &Db,
    user_id: &str,
    lang: &str,
    lemma: &str,
    body: &Value,
    now_ms: i64,
) -> Result<WordItem, String> {
    let lang = normalize_lang(lang);
    let repo = VocabRepo::new(db).in_lang(&lang);
    let mut entry = repo
        .get(user_id, VOCAB_PROFILE_ID, lemma)
        .ok_or("词条不存在")?;
    if let Some(def) = body.get("brief_def").and_then(|v| v.as_str()) {
        entry.meaning = def.to_string();
    }
    if let Some(stage) = body.get("srs_stage").and_then(|v| v.as_str()) {
        if matches!(stage, "new" | "learning" | "review" | "mastered") {
            entry.stage = stage.to_string();
        }
    }
    entry.updated_at = now_ms;
    repo.upsert_sync(entry, user_id, VOCAB_PROFILE_ID)?;
    let q = WordQuery {
        lang: lang.clone(),
        ..Default::default()
    };
    list_words(db, user_id, &q, now_ms)
        .items
        .into_iter()
        .find(|i| i.lemma.eq_ignore_ascii_case(lemma))
        .ok_or_else(|| "写入后读取失败".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(
        lemma: &str,
        in_book: bool,
        recent: i64,
        clicks: i64,
        last: i64,
        created: i64,
    ) -> WordItem {
        WordItem {
            lemma: lemma.into(),
            lang: "en".into(),
            phonetic: String::new(),
            brief_def: String::new(),
            example_sentence: String::new(),
            source_book_key: String::new(),
            source_book_title: String::new(),
            added_day: 20261201,
            created_at: created,
            click_count: clicks,
            recent_clicks_7d: recent,
            play_count: 0,
            last_clicked_at: last,
            in_current_book: in_book,
            priority_score: priority_score(in_book, recent, clicks, true),
            srs_stage: "learning".into(),
            next_review: 0,
            ease_factor: 2.5,
            note: String::new(),
        }
    }

    #[test]
    fn documented_score_examples() {
        // 刚在当前书点过 2 次: 1000 + 200 + 20 + 50 = 1270
        assert_eq!(priority_score(true, 2, 2, true), 1270);
        // 别的书累计 15 次、最近没看: 0 + 0 + 150 + 50 = 200
        assert_eq!(priority_score(false, 0, 15, true), 200);
    }

    #[test]
    fn caps_keep_score_in_integer_range() {
        assert_eq!(
            priority_score(true, 999, 999, true),
            1000 + 5000 + 5000 + 50
        );
    }

    #[test]
    fn reading_priority_puts_current_book_first_then_recency() {
        let mut items = vec![
            item("oldbook", false, 0, 15, 10, 10),
            item("fresh2", true, 2, 2, 500, 100),
            item("fresh1", true, 1, 3, 900, 50),
            item("never", false, 0, 0, 0, 0),
        ];
        sort_items(&mut items, SORT_READING_PRIORITY, 1_000_000);
        let order: Vec<&str> = items.iter().map(|i| i.lemma.as_str()).collect();
        // fresh2: 1000 + 200 + 20 + 50 = 1270; fresh1: 1000 + 100 + 30 + 50 = 1180
        assert_eq!(order, vec!["fresh2", "fresh1", "oldbook", "never"]);
    }

    #[test]
    fn tie_breakers_are_deterministic() {
        let mut a = item("b", false, 0, 0, 0, 0);
        let mut b = item("a", false, 0, 0, 0, 0);
        a.priority_score = 10;
        b.priority_score = 10;
        let mut items = vec![a, b];
        sort_items(&mut items, SORT_READING_PRIORITY, 0);
        assert_eq!(items[0].lemma, "a", "同分同时间用 lemma 字母序兜底");
    }

    #[test]
    fn filters_cover_current_book_today_and_stubborn() {
        let mut stubborn = item("stubborn", false, 0, 5, 0, 0);
        stubborn.ease_factor = 1.5;
        let items = vec![
            item("cur", true, 0, 0, 0, 0),
            stubborn,
            item("plain", false, 0, 0, 0, 0),
        ];
        let cur = filter_items(items.clone(), FILTER_CURRENT_BOOK, 20261201, "");
        assert_eq!(cur.len(), 1);
        let today = filter_items(items.clone(), FILTER_TODAY, 20261201, "");
        assert_eq!(today.len(), 3);
        let stub = filter_items(items, FILTER_STUBBORN, 20261201, "");
        assert_eq!(stub.len(), 1);
        assert_eq!(stub[0].lemma, "stubborn");
    }

    #[test]
    fn due_filter_orders_due_before_future() {
        let mut due = item("due", false, 0, 0, 0, 0);
        due.next_review = 500;
        let mut later = item("later", false, 0, 0, 0, 0);
        later.next_review = 9_000;
        let mut items = vec![later, due];
        sort_items(&mut items, SORT_DUE_ASC, 1_000);
        assert_eq!(items[0].lemma, "due");
    }

    /// 跨语言一致性 (CR-06): 同一份 golden fixture, 前端 `word_sort_core` 与本模块
    /// 必须得到完全相同的 lemma 顺序。fixture 的 `in_current_book` / `is_due` 是服务端
    /// 物化的 0/1, 这里不再重新推导 §2.1 的规则 (那是 `all_items` 的事)。
    #[test]
    fn rust_matches_shared_word_sort_fixture() {
        let raw = include_str!("../../../contracts/fixtures/word_sort_cases.json");
        let root: Value = serde_json::from_str(raw).expect("fixture 应是合法 JSON");
        let cases = root["cases"].as_array().expect("fixture.cases 应是数组");
        assert!(!cases.is_empty(), "fixture 不能是空集合");
        for case in cases {
            let name = case["name"].as_str().unwrap_or("?");
            let now = case["now"].as_i64().unwrap_or(0);
            let today = case["today"].as_i64().unwrap_or(0);
            let sort = case["sort"].as_str().unwrap_or(SORT_READING_PRIORITY);
            let filter = case["filter"].as_str().unwrap_or(FILTER_ALL);
            let items: Vec<WordItem> = case["items"]
                .as_array()
                .expect("case.items 应是数组")
                .iter()
                .map(|it| {
                    let in_book = it["in_current_book"].as_i64().unwrap_or(0) == 1
                        || it["in_current_book"].as_bool().unwrap_or(false);
                    let due = it["is_due"].as_i64().unwrap_or(0) == 1
                        || it["is_due"].as_bool().unwrap_or(false);
                    let clicks = it["click_count"].as_i64().unwrap_or(0);
                    let recent = it["recent_clicks_7d"].as_i64().unwrap_or(0);
                    let mut stage = it["srs_stage"].as_str().unwrap_or("new").to_string();
                    if !due && stage == "new" {
                        // fixture 的 is_due 是服务端物化值; "new 但未到期" 在域里不存在,
                        // 为了让 is_due() 与本条一致, 这里降到 learning (只影响测试构造)。
                        stage = "learning".into();
                    }
                    WordItem {
                        lemma: it["lemma"].as_str().unwrap_or("").to_string(),
                        lang: "en".into(),
                        phonetic: String::new(),
                        brief_def: it["brief_def"].as_str().unwrap_or("").to_string(),
                        example_sentence: String::new(),
                        source_book_key: String::new(),
                        source_book_title: String::new(),
                        added_day: it["added_day"].as_i64().unwrap_or(0),
                        created_at: it["created_at"].as_i64().unwrap_or(0),
                        click_count: clicks,
                        recent_clicks_7d: recent,
                        play_count: 0,
                        last_clicked_at: it["last_clicked_at"].as_i64().unwrap_or(0),
                        in_current_book: in_book,
                        priority_score: priority_score(in_book, recent, clicks, due),
                        srs_stage: stage,
                        // 让 is_due() 与本条物化的 due 一致: due=0 推到未来, due=1 置 0
                        next_review: if due { 0 } else { now + 86_400_000 },
                        ease_factor: it["ease_factor"].as_f64().unwrap_or(2.5),
                        note: String::new(),
                    }
                })
                .collect();
            let expected: Vec<String> = case["expected"]
                .as_array()
                .expect("case.expected 应是数组")
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect();
            let mut filtered = filter_items(items, filter, today, "");
            sort_items(&mut filtered, sort, now);
            let got: Vec<String> = filtered.into_iter().map(|i| i.lemma).collect();
            assert_eq!(got, expected, "fixture case 不一致: {name}");
        }
    }
}
