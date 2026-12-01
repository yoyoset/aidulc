//! word_library_service/tests.rs —— 排序公式、筛选与 golden fixture 一致性测试

use super::*;

fn item(lemma: &str, in_book: bool, recent: i64, clicks: i64, last: i64, created: i64) -> WordItem {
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
    let raw = include_str!("../../../../contracts/fixtures/word_sort_cases.json");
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
