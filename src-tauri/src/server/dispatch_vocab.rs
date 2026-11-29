//! server/dispatch_vocab.rs —— 生词本与 SRS 背单词调度命令转发
//!
//! 2.0 (v41): 身份来自服务端会话 (`Ctx`), 语种来自账户/当前书; 删除写墓碑 (G9)。

use serde_json::{json, Value};

use super::auth::Ctx;
use super::{arg_i64, arg_opt_str, arg_str, ServerState};
use crate::store::sync_tombstones_repo::{SyncTombstonesRepo, ENTITY_VOCAB};
use crate::{application, domain, infrastructure, store};

/// 生词本的用户固定 profile (K21: 不跟着阅读讲解档案分裂)。
const VOCAB_PROFILE: &str = crate::domain::vocab::VOCAB_PROFILE_ID;

pub fn try_dispatch(
    state: &ServerState,
    cmd: &str,
    args: &Value,
    ctx: &Ctx,
) -> Option<Result<Value, String>> {
    match cmd {
        "add_vocab" => Some(handle_add_vocab(state, args, ctx)),
        "vocab_all" => Some(handle_vocab_all(state, ctx)),
        "vocab_search" => Some(handle_vocab_search(state, args, ctx)),
        "vocab_remove" => Some(handle_vocab_remove(state, args, ctx)),
        "vocab_common_preview" => Some(handle_vocab_common_preview(state, args, ctx)),
        "vocab_remove_common" => Some(handle_vocab_remove_common(state, args, ctx)),
        "vocab_backlog_preview" => Some(handle_vocab_backlog_preview(state, ctx)),
        "vocab_backlog_spread" => Some(handle_vocab_backlog_spread(state, args, ctx)),
        "vocab_restore" => Some(handle_vocab_restore(state, args, ctx)),
        "srs_preview" => Some(handle_srs_preview(state, args, ctx)),
        "srs_grade" => Some(handle_srs_grade(state, args, ctx)),
        _ => None,
    }
}

fn repo_of<'a>(state: &'a ServerState, ctx: &Ctx) -> store::vocab_repo::VocabRepo<'a> {
    store::vocab_repo::VocabRepo::new(&state.db).in_lang(&ctx.lang)
}

fn record_tombstone(state: &ServerState, ctx: &Ctx, lemma: &str) {
    let key = format!("{}:{}", ctx.lang, lemma.to_lowercase());
    let _ = SyncTombstonesRepo::new(&state.db).record(
        &ctx.user_id,
        ENTITY_VOCAB,
        &key,
        store::now_ms_for_store(),
    );
}

fn handle_add_vocab(state: &ServerState, args: &Value, ctx: &Ctx) -> Result<Value, String> {
    // 兼容旧客户端把参数包在 `req` 里; 身份一律忽略其中的 userId。
    let req_val = args.get("req").cloned().unwrap_or_else(|| args.clone());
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
        &ctx.user_id,
        &profile_id,
        &word,
        context,
        loc,
        &ctx.lang,
    )
}

fn handle_vocab_all(state: &ServerState, ctx: &Ctx) -> Result<Value, String> {
    let list = repo_of(state, ctx).list(&ctx.user_id, VOCAB_PROFILE);
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_vocab_search(state: &ServerState, args: &Value, ctx: &Ctx) -> Result<Value, String> {
    let q = arg_str(args, "q", "");
    let list = repo_of(state, ctx).search(&ctx.user_id, VOCAB_PROFILE, &q);
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_vocab_remove(state: &ServerState, args: &Value, ctx: &Ctx) -> Result<Value, String> {
    let lemma = arg_str(args, "lemma", "");
    repo_of(state, ctx).remove(&ctx.user_id, VOCAB_PROFILE, &lemma)?;
    record_tombstone(state, ctx, &lemma);
    Ok(Value::Null)
}

fn handle_vocab_common_preview(
    state: &ServerState,
    args: &Value,
    ctx: &Ctx,
) -> Result<Value, String> {
    let n = arg_i64(args, "topN", 2000).clamp(100, 10000) as usize;
    let common = infrastructure::frequency::top_n(n);
    let entries = repo_of(state, ctx).list(&ctx.user_id, VOCAB_PROFILE);
    let hits: Vec<String> = entries
        .into_iter()
        .filter(|e| common.contains(&e.lemma.to_lowercase()))
        .map(|e| e.lemma)
        .collect();
    Ok(json!({ "count": hits.len(), "words": hits }))
}

fn handle_vocab_remove_common(
    state: &ServerState,
    args: &Value,
    ctx: &Ctx,
) -> Result<Value, String> {
    let n = arg_i64(args, "topN", 2000).clamp(100, 10000) as usize;
    let common = infrastructure::frequency::top_n(n);
    let repo = repo_of(state, ctx);
    let hits: Vec<String> = repo
        .list(&ctx.user_id, VOCAB_PROFILE)
        .into_iter()
        .filter(|e| common.contains(&e.lemma.to_lowercase()))
        .map(|e| e.lemma)
        .collect();
    let count = hits.len();
    repo.remove_many(&ctx.user_id, VOCAB_PROFILE, &hits)?;
    for lemma in &hits {
        record_tombstone(state, ctx, lemma);
    }
    Ok(json!({ "removed": count }))
}

fn handle_vocab_backlog_preview(state: &ServerState, ctx: &Ctx) -> Result<Value, String> {
    let now = store::now_ms_for_store();
    let due_count = repo_of(state, ctx)
        .list(&ctx.user_id, VOCAB_PROFILE)
        .into_iter()
        .filter(|e| domain::srs::is_due(&domain::srs::state_from_entry(e), now))
        .count();
    Ok(json!({ "due_count": due_count }))
}

fn handle_vocab_backlog_spread(
    state: &ServerState,
    args: &Value,
    ctx: &Ctx,
) -> Result<Value, String> {
    let cap = arg_i64(args, "dailyCap", 30).clamp(1, 500) as usize;
    let now = store::now_ms_for_store();
    let repo = repo_of(state, ctx);
    let entries = repo.list(&ctx.user_id, VOCAB_PROFILE);
    let backlog: Vec<(&str, i64)> = entries
        .iter()
        .filter(|e| domain::srs::is_due(&domain::srs::state_from_entry(e), now))
        .map(|e| (e.lemma.as_str(), e.added_at))
        .collect();
    let plan = domain::srs::spread_backlog_dates(&backlog, cap, now);
    let count = plan.len();
    repo.spread_next_review(&ctx.user_id, VOCAB_PROFILE, &plan)?;
    Ok(json!({ "spread": count }))
}

fn handle_vocab_restore(state: &ServerState, args: &Value, ctx: &Ctx) -> Result<Value, String> {
    let entry_val = args.get("entry").cloned().ok_or("缺少 entry")?;
    let mut e: domain::vocab::VocabEntry =
        serde_json::from_value(entry_val).map_err(|err| format!("撤销快照解析失败: {err}"))?;
    e.lang = ctx.lang.clone();
    let saved = repo_of(state, ctx).upsert_sync(e, &ctx.user_id, VOCAB_PROFILE)?;
    serde_json::to_value(saved).map_err(|e| e.to_string())
}

fn handle_srs_preview(state: &ServerState, args: &Value, ctx: &Ctx) -> Result<Value, String> {
    let lemma = arg_str(args, "lemma", "");
    let entry = repo_of(state, ctx)
        .get(&ctx.user_id, VOCAB_PROFILE, &lemma)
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

fn handle_srs_grade(state: &ServerState, args: &Value, ctx: &Ctx) -> Result<Value, String> {
    let lemma = arg_str(args, "lemma", "");
    let grade = arg_i64(args, "grade", 0);
    if !(1..=4).contains(&grade) {
        return Err("评分必须是 1-4".into());
    }
    let repo = repo_of(state, ctx);
    let entry = repo
        .get(&ctx.user_id, VOCAB_PROFILE, &lemma)
        .ok_or_else(|| "词条不存在".to_string())?;
    let now = store::now_ms_for_store();
    let st = domain::srs::state_from_entry(&entry);
    let outcome = domain::srs::apply_grade(&st, grade as u8, now);
    let updated = domain::srs::apply_outcome(entry, &outcome);
    let saved = repo.upsert_sync(updated, &ctx.user_id, VOCAB_PROFILE)?;
    serde_json::to_value(saved).map_err(|e| e.to_string())
}
