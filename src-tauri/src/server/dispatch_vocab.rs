//! server/dispatch_vocab.rs —— 生词本与 SRS 背单词调度命令转发

use serde_json::{json, Value};

use super::{arg_i64, arg_opt_str, arg_str, ServerState};
use crate::{application, domain, infrastructure, store};

pub fn try_dispatch(state: &ServerState, cmd: &str, args: &Value) -> Option<Result<Value, String>> {
    match cmd {
        "add_vocab" => Some(handle_add_vocab(state, args)),
        "vocab_all" => Some(handle_vocab_all(state, args)),
        "vocab_search" => Some(handle_vocab_search(state, args)),
        "vocab_remove" => Some(handle_vocab_remove(state, args)),
        "vocab_common_preview" => Some(handle_vocab_common_preview(state, args)),
        "vocab_remove_common" => Some(handle_vocab_remove_common(state, args)),
        "vocab_backlog_preview" => Some(handle_vocab_backlog_preview(state, args)),
        "vocab_backlog_spread" => Some(handle_vocab_backlog_spread(state, args)),
        "vocab_restore" => Some(handle_vocab_restore(state, args)),
        "srs_preview" => Some(handle_srs_preview(state, args)),
        "srs_grade" => Some(handle_srs_grade(state, args)),
        _ => None,
    }
}

fn handle_add_vocab(state: &ServerState, args: &Value) -> Result<Value, String> {
    let req_val = args.get("req").cloned().unwrap_or_else(|| args.clone());
    let user_id = arg_opt_str(&req_val, "userId")
        .or_else(|| arg_opt_str(&req_val, "user_id"))
        .unwrap_or_else(|| "me".into());
    let profile_id = arg_opt_str(&req_val, "profileId")
        .or_else(|| arg_opt_str(&req_val, "profile_id"))
        .unwrap_or_else(|| "default".into());
    let word = arg_str(&req_val, "word", "");
    let context = arg_opt_str(&req_val, "context");
    let loc = application::dictionary_service::SourceLocation {
        edition_id: arg_opt_str(&req_val, "editionId"),
        chapter_index: req_val.get("chapterIndex").and_then(|v| v.as_i64()),
        sentence_index: req_val.get("sentenceIndex").and_then(|v| v.as_i64()),
    };
    application::dictionary_service::add_to_vocab(
        &state.db,
        &user_id,
        &profile_id,
        &word,
        context,
        loc,
    )
}

fn handle_vocab_all(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let profile_id = arg_opt_str(args, "profileId").unwrap_or_else(|| "default".into());
    let list = store::vocab_repo::VocabRepo::new(&state.db).list(&user_id, &profile_id);
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_vocab_search(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let profile_id = arg_opt_str(args, "profileId").unwrap_or_else(|| "default".into());
    let q = arg_str(args, "q", "");
    let list = store::vocab_repo::VocabRepo::new(&state.db).search(&user_id, &profile_id, &q);
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_vocab_remove(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let profile_id = arg_opt_str(args, "profileId").unwrap_or_else(|| "default".into());
    let lemma = arg_str(args, "lemma", "");
    store::vocab_repo::VocabRepo::new(&state.db).remove(&user_id, &profile_id, &lemma)?;
    Ok(Value::Null)
}

fn handle_vocab_common_preview(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let profile_id = arg_opt_str(args, "profileId").unwrap_or_else(|| "default".into());
    let n = arg_i64(args, "topN", 2000).clamp(100, 10000) as usize;
    let common = infrastructure::frequency::top_n(n);
    let entries = store::vocab_repo::VocabRepo::new(&state.db).list(&user_id, &profile_id);
    let hits: Vec<String> = entries
        .into_iter()
        .filter(|e| common.contains(&e.lemma.to_lowercase()))
        .map(|e| e.lemma)
        .collect();
    Ok(json!({ "count": hits.len(), "words": hits }))
}

fn handle_vocab_remove_common(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let profile_id = arg_opt_str(args, "profileId").unwrap_or_else(|| "default".into());
    let n = arg_i64(args, "topN", 2000).clamp(100, 10000) as usize;
    let common = infrastructure::frequency::top_n(n);
    let repo = store::vocab_repo::VocabRepo::new(&state.db);
    let hits: Vec<String> = repo
        .list(&user_id, &profile_id)
        .into_iter()
        .filter(|e| common.contains(&e.lemma.to_lowercase()))
        .map(|e| e.lemma)
        .collect();
    let count = hits.len();
    repo.remove_many(&user_id, &profile_id, &hits)?;
    Ok(json!({ "removed": count }))
}

fn handle_vocab_backlog_preview(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let profile_id = arg_opt_str(args, "profileId").unwrap_or_else(|| "default".into());
    let now = store::now_ms_for_store();
    let due_count = store::vocab_repo::VocabRepo::new(&state.db)
        .list(&user_id, &profile_id)
        .into_iter()
        .filter(|e| domain::srs::is_due(&domain::srs::state_from_entry(e), now))
        .count();
    Ok(json!({ "due_count": due_count }))
}

fn handle_vocab_backlog_spread(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let profile_id = arg_opt_str(args, "profileId").unwrap_or_else(|| "default".into());
    let cap = arg_i64(args, "dailyCap", 30).clamp(1, 500) as usize;
    let now = store::now_ms_for_store();
    let repo = store::vocab_repo::VocabRepo::new(&state.db);
    let entries = repo.list(&user_id, &profile_id);
    let backlog: Vec<(&str, i64)> = entries
        .iter()
        .filter(|e| domain::srs::is_due(&domain::srs::state_from_entry(e), now))
        .map(|e| (e.lemma.as_str(), e.added_at))
        .collect();
    let plan = domain::srs::spread_backlog_dates(&backlog, cap, now);
    let count = plan.len();
    repo.spread_next_review(&user_id, &profile_id, &plan)?;
    Ok(json!({ "spread": count }))
}

fn handle_vocab_restore(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let profile_id = arg_opt_str(args, "profileId").unwrap_or_else(|| "default".into());
    let entry_val = args.get("entry").cloned().ok_or("缺少 entry")?;
    let e: domain::vocab::VocabEntry =
        serde_json::from_value(entry_val).map_err(|err| format!("撤销快照解析失败: {err}"))?;
    let saved =
        store::vocab_repo::VocabRepo::new(&state.db).upsert_sync(e, &user_id, &profile_id)?;
    serde_json::to_value(saved).map_err(|e| e.to_string())
}

fn handle_srs_preview(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let profile_id = arg_opt_str(args, "profileId").unwrap_or_else(|| "default".into());
    let lemma = arg_str(args, "lemma", "");
    let entry = store::vocab_repo::VocabRepo::new(&state.db)
        .get(&user_id, &profile_id, &lemma)
        .ok_or_else(|| "词条不存在".to_string())?;
    let now = store::now_ms_for_store();
    let st = domain::srs::state_from_entry(&entry);
    let opts: Vec<Value> = domain::srs::interval_options(&st, now)
        .iter()
        .map(|o| {
            json!({
                "grade": o.grade,
                "label": o.label,
                "human": o.human,
                "delta_ms": o.delta_ms,
                "next_review": o.next_review,
            })
        })
        .collect();
    Ok(json!({
        "word": entry.word,
        "stage": entry.stage,
        "due": domain::srs::is_due(&st, now),
        "options": opts,
    }))
}

fn handle_srs_grade(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let profile_id = arg_opt_str(args, "profileId").unwrap_or_else(|| "default".into());
    let lemma = arg_str(args, "lemma", "");
    let grade = arg_i64(args, "grade", 0);
    if !(1..=4).contains(&grade) {
        return Err("评分必须是 1-4".into());
    }
    let repo = store::vocab_repo::VocabRepo::new(&state.db);
    let entry = repo
        .get(&user_id, &profile_id, &lemma)
        .ok_or_else(|| "词条不存在".to_string())?;
    let now = store::now_ms_for_store();
    let st = domain::srs::state_from_entry(&entry);
    let outcome = domain::srs::apply_grade(&st, grade as u8, now);
    let updated = domain::srs::apply_outcome(entry, &outcome);
    let saved = repo.upsert_sync(updated, &user_id, &profile_id)?;
    serde_json::to_value(saved).map_err(|e| e.to_string())
}
