//! word_library_service/mutations.rs —— 词库写路径 (加词回填 / 改释义与阶段)

use serde_json::Value;

use super::{list_words, local_day, WordItem, WordQuery};
use crate::domain::vocab::{VocabEntry, VOCAB_PROFILE_ID};
use crate::store::vocab_repo::{normalize_lang, VocabRepo};
use crate::store::word_events_repo::{
    canonical_lemma, WordEvent, WordEventsRepo, EVENT_AUDIO_PLAY, EVENT_MANUAL_ADD,
};
use crate::store::Db;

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
    let entry = build_new_entry(&lang, &lemma, body, now_ms);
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
        lang,
        ..Default::default()
    };
    let item = list_words(db, user_id, &q, now_ms)
        .items
        .into_iter()
        .find(|i| i.lemma == lemma)
        .ok_or("写入后读取失败")?;
    Ok((item, !existed))
}

fn build_new_entry(lang: &str, lemma: &str, body: &Value, now_ms: i64) -> VocabEntry {
    let text = |k: &str, fallback: &str| {
        body.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or(fallback)
            .to_string()
    };
    VocabEntry {
        lang: lang.to_string(),
        word: text("word", lemma),
        lemma: lemma.to_string(),
        pos: text("pos", ""),
        meaning: text("brief_def", ""),
        sense_id: None,
        phonetic: text("phonetic", ""),
        context: text("example_sentence", ""),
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
    }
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
        lang,
        ..Default::default()
    };
    list_words(db, user_id, &q, now_ms)
        .items
        .into_iter()
        .find(|i| i.lemma.eq_ignore_ascii_case(lemma))
        .ok_or_else(|| "写入后读取失败".to_string())
}
