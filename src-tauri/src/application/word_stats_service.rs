//! application/word_stats_service.rs —— 词库频次统计 (GET /api/v1/word-stats/overview)
//!
//! 口径唯一权威: docs/03 §4。所有数字都从两处取, 不重复计算:
//! - 词表侧 (词数 / 今日新加 / 待复习 / 掌握数 / 顽固词 / 按书分布) 来自
//!   `word_library_service::all_items` 的同一份内存集合;
//! - 事件侧 (今日点击 / 每日趋势 / 今日分模式时长) 来自 `word_events` 与
//!   `reading_sessions` 的账本。
//!
//! 这不是一个"预聚合表": 词库规模在几千词量级, 一次全量读 + 整数聚合是毫秒级;
//! 造物化统计表反而会引入第二套失效逻辑。上量后再按实测决定, 不提前设计。

use serde_json::{json, Value};

use crate::application::word_library_service::{
    all_items, is_due, is_stubborn, local_day, WordItem,
};
use crate::store::reading_sessions_repo::ReadingSessionsRepo;
use crate::store::vocab_repo::normalize_lang;
use crate::store::word_events_repo::WordEventsRepo;
use crate::store::Db;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Range {
    Days7,
    Days30,
    All,
}

impl Range {
    pub fn parse(raw: &str) -> Range {
        match raw.trim() {
            "7d" => Range::Days7,
            "all" => Range::All,
            _ => Range::Days30,
        }
    }

    fn days(&self) -> i64 {
        match self {
            Range::Days7 => 7,
            Range::Days30 => 30,
            Range::All => 365,
        }
    }
}

fn day_minus(day: i64, n: i64) -> i64 {
    // YYYYMMDD → 日期差: 只在"最近 N 天"上使用, 逐日回退比引入日历库更直白。
    let mut y = day / 10_000;
    let mut m = (day / 100) % 100;
    let mut d = day % 100;
    for _ in 0..n {
        d -= 1;
        if d > 0 {
            continue;
        }
        m -= 1;
        if m > 0 {
            d = days_in_month(y, m);
            continue;
        }
        m = 12;
        y -= 1;
        d = 31;
    }
    y * 10_000 + m * 100 + d
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

/// 连续学习天数: 从今天 (或昨天, 允许"今天还没读") 往前数连续有阅读时长的天。
pub fn streak_days(active_desc: &[i64], today: i64) -> i64 {
    let mut expect = if active_desc.first() == Some(&today) {
        today
    } else {
        day_minus(today, 1)
    };
    let mut n = 0;
    for &day in active_desc {
        if day == expect {
            n += 1;
            expect = day_minus(expect, 1);
        } else if day < expect {
            break;
        }
    }
    n
}

fn top_by_click(items: &[WordItem], limit: usize) -> Vec<Value> {
    let mut v: Vec<&WordItem> = items.iter().filter(|i| i.click_count > 0).collect();
    v.sort_by(|a, b| {
        b.click_count
            .cmp(&a.click_count)
            .then(b.last_clicked_at.cmp(&a.last_clicked_at))
            .then(a.lemma.cmp(&b.lemma))
    });
    v.into_iter().take(limit).map(|i| i.to_json()).collect()
}

fn stubborn(items: &[WordItem], limit: usize) -> Vec<Value> {
    let mut v: Vec<&WordItem> = items.iter().filter(|i| is_stubborn(i)).collect();
    v.sort_by(|a, b| {
        b.click_count
            .cmp(&a.click_count)
            .then(a.lemma.cmp(&b.lemma))
    });
    v.into_iter().take(limit).map(|i| i.to_json()).collect()
}

fn by_book(items: &[WordItem]) -> Vec<Value> {
    use std::collections::BTreeMap;
    let mut map: BTreeMap<String, (String, i64, i64)> = BTreeMap::new();
    for it in items {
        if it.source_book_key.is_empty() {
            continue;
        }
        let e = map
            .entry(it.source_book_key.clone())
            .or_insert_with(|| (it.source_book_title.clone(), 0, 0));
        e.1 += 1;
        e.2 += it.click_count;
    }
    let mut rows: Vec<Value> = map
        .into_iter()
        .map(|(key, (title, words, clicks))| {
            json!({
                "book_key": key,
                "book_title": title,
                "word_count": words,
                "click_count": clicks,
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        b["click_count"]
            .as_i64()
            .cmp(&a["click_count"].as_i64())
            .then(a["book_key"].as_str().cmp(&b["book_key"].as_str()))
    });
    rows
}

/// 每日趋势: 事件账本给 clicks/plays/reviews, 词表给 added, 按 day 合并。
fn daily_series(
    items: &[WordItem],
    events: &[(i64, i64, i64, i64)],
    days: i64,
    today: i64,
) -> Vec<Value> {
    use std::collections::BTreeMap;
    let mut map: BTreeMap<i64, (i64, i64, i64, i64)> = BTreeMap::new();
    for &(day, clicks, plays, reviews) in events {
        let e = map.entry(day).or_insert((0, 0, 0, 0));
        e.1 += clicks;
        e.2 += plays;
        e.3 += reviews;
    }
    for it in items {
        if it.added_day > 0 {
            map.entry(it.added_day).or_insert((0, 0, 0, 0)).0 += 1;
        }
    }
    let first = day_minus(today, days - 1);
    map.into_iter()
        .filter(|(day, _)| *day >= first && *day <= today)
        .map(|(day, (added, clicks, plays, reviews))| {
            json!({
                "day": day,
                "added": added,
                "clicks": clicks,
                "plays": plays,
                "reviews": reviews,
            })
        })
        .collect()
}

pub fn overview(db: &Db, user_id: &str, lang: &str, range: Range, now_ms: i64) -> Value {
    let lang = normalize_lang(lang);
    let (items, current_key, current_title) = all_items(db, user_id, &lang, "", now_ms);
    let today = local_day(db, now_ms);
    let since_day = day_minus(today, range.days() - 1);
    let events = WordEventsRepo::new(db);
    let daily = events.daily_counts(user_id, &lang, since_day);
    let clicks_today = daily
        .iter()
        .find(|(day, _, _, _)| *day == today)
        .map(|(_, c, _, _)| *c)
        .unwrap_or(0);
    let total_words = items.len() as i64;
    let added_today = items.iter().filter(|i| i.added_day == today).count() as i64;
    let due_count = items
        .iter()
        .filter(|i| is_due(&i.srs_stage, i.next_review, now_ms))
        .count() as i64;
    let mastered_count = items.iter().filter(|i| i.srs_stage == "mastered").count() as i64;
    let (read_ms, shadow_ms, listen_ms) =
        ReadingSessionsRepo::new(db).mode_totals_day(user_id, today);
    let active = ReadingSessionsRepo::new(db).active_days(user_id, 400);

    json!({
        "current_book_key": current_key,
        "current_book_title": current_title,
        "total_words": total_words,
        "added_today": added_today,
        "clicks_today": clicks_today,
        "due_count": due_count,
        "mastered_count": mastered_count,
        "daily_series": daily_series(&items, &daily, range.days(), today),
        "top_clicked": top_by_click(&items, 20),
        "stubborn_words": stubborn(&items, 20),
        "by_book": by_book(&items),
        "study_time_today_ms": {
            "read": read_ms,
            "shadow": shadow_ms,
            "listen": listen_ms,
        },
        "streak_days": streak_days(&active, today),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_arithmetic_crosses_month_and_year() {
        assert_eq!(day_minus(20261201, 1), 20261130);
        assert_eq!(day_minus(20261101, 1), 20261031);
        assert_eq!(day_minus(20260101, 1), 20251231);
        assert_eq!(day_minus(20240301, 1), 20240229, "闰年 2 月 29 天");
        assert_eq!(day_minus(20261201, 7), 20261124);
    }

    #[test]
    fn streak_counts_consecutive_days_ending_today_or_yesterday() {
        assert_eq!(streak_days(&[20261201, 20261130, 20261129], 20261201), 3);
        // 今天还没读, 从昨天算 —— 不该把用户昨天之前的努力清零
        assert_eq!(streak_days(&[20261130, 20261129], 20261201), 2);
        // 断一天就停
        assert_eq!(streak_days(&[20261201, 20261129], 20261201), 1);
        assert_eq!(streak_days(&[], 20261201), 0);
    }

    #[test]
    fn range_parsing_defaults_to_30d() {
        assert_eq!(Range::parse("7d"), Range::Days7);
        assert_eq!(Range::parse("all"), Range::All);
        assert_eq!(Range::parse("30d"), Range::Days30);
        assert_eq!(Range::parse("nonsense"), Range::Days30);
    }
}
