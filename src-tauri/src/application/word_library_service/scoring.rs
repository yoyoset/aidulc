//! word_library_service/scoring.rs —— 纯整数排序与筛选公式 (无 DB 依赖)

use super::WordItem;

pub const SORT_READING_PRIORITY: &str = "reading_priority";
pub const SORT_CLICK_DESC: &str = "click_desc";
pub const SORT_ADDED_DESC: &str = "added_desc";
pub const SORT_DUE_ASC: &str = "due_asc";
pub const FILTER_ALL: &str = "all";
pub const FILTER_CURRENT_BOOK: &str = "current_book";
pub const FILTER_TODAY: &str = "today";
pub const FILTER_STUBBORN: &str = "stubborn";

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
