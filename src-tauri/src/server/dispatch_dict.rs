//! server/dispatch_dict.rs —— 查词与词典资产命令转发
//!
//! 2.0 (v41): 查词必须带语种 —— 个人词典/生词本按 lang 隔离, 英语 ECDICT 基底只服务
//! 英语 (G6)。身份来自会话, 不再读请求里的 userId。

use serde_json::{json, Value};

use super::auth::Ctx;
use super::{arg_bool, arg_str, CmdError, CmdResult, ServerState};
use crate::{application, infrastructure, services, store};

pub fn try_dispatch(state: &ServerState, cmd: &str, args: &Value, ctx: &Ctx) -> Option<CmdResult> {
    match cmd {
        "word_lookup" => Some(handle_word_lookup(state, args, ctx)),
        "word_lookup_online" => {
            Some(handle_word_lookup_online(state, args, ctx).map_err(CmdError::from))
        }
        "word_lookup_online_confirm" => {
            Some(handle_word_lookup_online_confirm(state, args, ctx).map_err(CmdError::from))
        }
        "dict_daemon_reset" => Some(Ok(Value::Null)),
        "dict_list" => Some(handle_dict_list(state, args, ctx).map_err(CmdError::from)),
        "dict_search" => Some(handle_dict_search(state, args, ctx).map_err(CmdError::from)),
        "dict_remove" => Some(handle_dict_remove(state, args, ctx).map_err(CmdError::from)),
        "dict_base_stats" => Some(handle_dict_base_stats(state).map_err(CmdError::from)),
        "dict_base_sources_list" => {
            Some(handle_dict_base_sources_list(state).map_err(CmdError::from))
        }
        "dict_base_source_delete" => {
            Some(handle_dict_base_source_delete(state, args).map_err(CmdError::from))
        }
        _ => None,
    }
}

pub(crate) fn handle_word_lookup(state: &ServerState, args: &Value, ctx: &Ctx) -> CmdResult {
    let key = arg_str(args, "word", "").trim().to_lowercase();
    if key.is_empty() {
        return Err(CmdError::from("空词"));
    }
    let user_id = ctx.user_id.as_str();
    let profile_id = "default";
    let force_llm = arg_bool(args, "forceLlm", false);

    if let Some(local) = application::dictionary_service::lookup_local(
        &state.db, user_id, profile_id, &key, &ctx.lang,
    )? {
        return serde_json::to_value(local).map_err(|e| CmdError::from(e.to_string()));
    }
    // 全局基底 (ECDICT 种子等) 目前只有英语内容 —— 非英语查词必须跳过它, 否则
    // 法语 pain 会拿到英语的"疼痛"释义 (G6 的直接病灶)。
    if !force_llm && ctx.lang == "en" {
        if let Some(base) =
            application::dictionary_service::lookup_base(&state.db, user_id, &key, &ctx.lang)
        {
            return serde_json::to_value(base).map_err(|e| CmdError::from(e.to_string()));
        }
    }

    let cfg = services::config::Config::load(&state.paths.data_dir);
    let api_key = services::credentials::get_online_key().unwrap_or_default();
    // 服务端没有本地模型可退, 未配置在线引擎时必须是**明确错误** (带错误码),
    // 而不是塞一条"请配置 API Key"的假释义当成功返回。
    if !cfg.online_lookup_enabled || cfg.online_endpoint.is_empty() || api_key.is_empty() {
        return Err(CmdError::coded(
            "AI_NOT_CONFIGURED",
            format!("「{key}」不在内置词库和个人词典里。在线 AI 查词尚未配置, 请让管理员在「管理面板 → AI 与词典」里填写 Endpoint、模型和 API Key。"),
        ));
    }
    let context = arg_str(args, "context", "");
    let model = if cfg.online_model.trim().is_empty() {
        "deepseek-chat"
    } else {
        cfg.online_model.trim()
    };
    match infrastructure::online_client::lookup_word(
        &cfg.online_endpoint,
        &api_key,
        model,
        &key,
        &context,
        &ctx.lang,
        &ctx.target_lang,
    ) {
        Ok(tuple) => {
            let _ = application::dictionary_service::persist_online(
                &state.db,
                user_id,
                profile_id,
                &key,
                tuple.clone(),
                &ctx.lang,
            );
            let mut res = application::dictionary_service::unsaved_llm_lookup(&key, tuple);
            // 服务端没有"本地模型": 这条结果来自服务端在线 AI 代调 (并已写入个人词典)。
            res.source = "server_ai".into();
            serde_json::to_value(res).map_err(|e| CmdError::from(e.to_string()))
        }
        Err(e) => Err(CmdError::coded(
            "UPSTREAM_AI_ERROR",
            format!("在线 AI 查词失败: {e}"),
        )),
    }
}

fn handle_word_lookup_online(
    state: &ServerState,
    args: &Value,
    ctx: &Ctx,
) -> Result<Value, String> {
    let cfg = services::config::Config::load(&state.paths.data_dir);
    if !cfg.online_lookup_enabled {
        return Err("在线查词未开启: 请先在 设置 → 在线引擎 勾选并保存".into());
    }
    let key = services::credentials::get_online_key().unwrap_or_default();
    let word = arg_str(args, "word", "");
    let context = arg_str(args, "context", "");
    let tuple = infrastructure::online_client::lookup_word(
        &cfg.online_endpoint,
        &key,
        &cfg.online_model,
        &word,
        &context,
        &ctx.lang,
        &ctx.target_lang,
    )?;
    let mut res =
        application::dictionary_service::unsaved_llm_lookup(&word.trim().to_lowercase(), tuple);
    res.source = "online".into();
    serde_json::to_value(res).map_err(|e| e.to_string())
}

fn handle_word_lookup_online_confirm(
    state: &ServerState,
    args: &Value,
    ctx: &Ctx,
) -> Result<Value, String> {
    let word = arg_str(args, "word", "").trim().to_lowercase();
    let entry_val = args.get("entry").ok_or("缺少 entry")?;
    let tuple = parse_lookup_tuple(entry_val);
    application::dictionary_service::persist_online(
        &state.db,
        &ctx.user_id,
        "default",
        &word,
        tuple,
        &ctx.lang,
    )?;
    Ok(json!({ "saved": true }))
}

fn str_vec(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(|a| a.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn parse_lookup_tuple(v: &Value) -> application::dictionary_service::LookupTuple {
    (
        arg_str(v, "pos", ""),
        arg_str(v, "phonetic", ""),
        str_vec(v, "meanings"),
        str_vec(v, "examples"),
        str_vec(v, "example_zh"),
        arg_str(v, "usage", ""),
        str_vec(v, "phrases"),
    )
}

fn handle_dict_list(state: &ServerState, args: &Value, ctx: &Ctx) -> Result<Value, String> {
    let profile_id = arg_str(args, "profileId", "default");
    let list = store::dict_repo::DictRepo::new(&state.db)
        .in_lang(&ctx.lang)
        .list_by_profile(&ctx.user_id, &profile_id);
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_dict_search(state: &ServerState, args: &Value, ctx: &Ctx) -> Result<Value, String> {
    let profile_id = arg_str(args, "profileId", "default");
    let query = arg_str(args, "q", "");
    let list = store::dict_repo::DictRepo::new(&state.db)
        .in_lang(&ctx.lang)
        .search(&ctx.user_id, &profile_id, &query);
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_dict_remove(state: &ServerState, args: &Value, ctx: &Ctx) -> Result<Value, String> {
    let profile_id = arg_str(args, "profileId", "default");
    let word = arg_str(args, "word", "");
    store::dict_repo::DictRepo::new(&state.db)
        .in_lang(&ctx.lang)
        .remove(&word, &ctx.user_id, &profile_id)?;
    Ok(Value::Null)
}

fn handle_dict_base_stats(state: &ServerState) -> Result<Value, String> {
    let stats = store::dict_base_repo::DictBaseRepo::new(&state.db).stats()?;
    serde_json::to_value(stats).map_err(|e| e.to_string())
}

fn handle_dict_base_sources_list(state: &ServerState) -> Result<Value, String> {
    let list = store::dict_base_repo::DictBaseRepo::new(&state.db).list_sources()?;
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_dict_base_source_delete(state: &ServerState, args: &Value) -> Result<Value, String> {
    let id = arg_str(args, "id", "");
    let deleted = store::dict_base_repo::DictBaseRepo::new(&state.db).delete_source(&id)?;
    Ok(json!({ "deleted": deleted }))
}
