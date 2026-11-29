//! server/dispatch_system.rs —— 用户、档案、设置、在线配置、向导与数据备份转发

use serde_json::{json, Value};

use super::{arg_i64, arg_opt_str, arg_str, ServerState};
use crate::{application, infrastructure, services, store};

pub fn try_dispatch(state: &ServerState, cmd: &str, args: &Value) -> Option<Result<Value, String>> {
    match cmd {
        "users_list" => Some(handle_users_list(state)),
        "users_create" => Some(handle_users_create(state, args)),
        "users_delete" => Some(handle_users_delete(state, args)),
        "profile_list" => Some(handle_profile_list(state)),
        "profile_upsert" => Some(handle_profile_upsert(state, args)),
        "profile_delete" => Some(handle_profile_delete(state, args)),
        "settings_get" => Some(handle_settings_get(state, args)),
        "settings_upsert" => Some(handle_settings_upsert(state, args)),
        "online_config_get" => Some(handle_online_config_get(state)),
        "online_config_set" => Some(handle_online_config_set(state, args)),
        "online_config_test" => Some(handle_online_config_test(state, args)),
        "online_config_clear_key" => Some(handle_online_config_clear_key()),
        "wizard_state" => Some(handle_wizard_state(state)),
        "wizard_submit" => Some(handle_wizard_submit(state, args)),
        "wizard_finish" => Some(handle_wizard_finish(state)),
        "wizard_reset" => Some(handle_wizard_reset(state)),
        "transfer_export" => Some(handle_transfer_export(state, args)),
        "transfer_import" => Some(handle_transfer_import(state, args)),
        _ => None,
    }
}

fn handle_users_list(state: &ServerState) -> Result<Value, String> {
    let list = store::users_repo::UsersRepo::new(&state.db).list();
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_users_create(state: &ServerState, args: &Value) -> Result<Value, String> {
    let name = arg_str(args, "name", "").trim().to_string();
    if name.is_empty() {
        return Err("用户名不能为空".into());
    }
    let now = store::now_ms_for_store();
    let u = store::users_repo::User {
        id: format!("u-{now}"),
        name,
        created_at: now,
        updated_at: now,
    };
    store::users_repo::UsersRepo::new(&state.db).upsert(&u)?;
    serde_json::to_value(u).map_err(|e| e.to_string())
}

fn handle_users_delete(state: &ServerState, args: &Value) -> Result<Value, String> {
    let id = arg_str(args, "id", "");
    application::users_service::delete_if_empty(&state.db, &id)?;
    Ok(Value::Null)
}

fn handle_profile_list(state: &ServerState) -> Result<Value, String> {
    let list = store::profile_repo::ProfileRepo::new(&state.db).list();
    serde_json::to_value(list).map_err(|e| e.to_string())
}

fn handle_profile_upsert(state: &ServerState, args: &Value) -> Result<Value, String> {
    let p_val = args.get("profile").cloned().ok_or("缺少 profile")?;
    let p: store::profile_repo::Profile =
        serde_json::from_value(p_val).map_err(|e| format!("解析 profile 失败: {e}"))?;
    store::profile_repo::ProfileRepo::new(&state.db).upsert(&p)?;
    Ok(Value::Null)
}

fn handle_profile_delete(state: &ServerState, args: &Value) -> Result<Value, String> {
    let id = arg_str(args, "id", "");
    store::profile_repo::ProfileRepo::new(&state.db).delete(&id)?;
    Ok(Value::Null)
}

fn handle_settings_get(state: &ServerState, args: &Value) -> Result<Value, String> {
    let profile_id = arg_opt_str(args, "profileId").unwrap_or_else(|| "default".into());
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let s = store::settings_repo::SettingsRepo::new(&state.db).get(&user_id, &profile_id);
    serde_json::to_value(s).map_err(|e| e.to_string())
}

fn handle_settings_upsert(state: &ServerState, args: &Value) -> Result<Value, String> {
    let s_val = args.get("settings").cloned().ok_or("缺少 settings")?;
    let s: store::settings_repo::ReaderSettings =
        serde_json::from_value(s_val).map_err(|e| format!("解析 settings 失败: {e}"))?;
    store::settings_repo::SettingsRepo::new(&state.db).upsert(&s)?;
    Ok(Value::Null)
}

fn handle_online_config_get(state: &ServerState) -> Result<Value, String> {
    let cfg = services::config::Config::load(&state.paths.data_dir);
    let key_configured = services::credentials::get_online_key()
        .map(|k| !k.is_empty())
        .unwrap_or(false);
    Ok(json!({
        "endpoint": cfg.online_endpoint,
        "model": cfg.online_model,
        "key_configured": key_configured,
        "key_hint": services::credentials::online_key_hint(),
        "lookup_enabled": cfg.online_lookup_enabled,
        "whole_book_enabled": cfg.online_whole_book_enabled,
    }))
}

fn handle_online_config_set(state: &ServerState, args: &Value) -> Result<Value, String> {
    let mut cfg = services::config::Config::load(&state.paths.data_dir);
    cfg.online_endpoint = arg_str(args, "endpoint", "");
    cfg.online_model = arg_str(args, "model", "");
    if let Some(b) = args.get("lookupEnabled").and_then(|v| v.as_bool()) {
        cfg.online_lookup_enabled = b;
    }
    if let Some(b) = args.get("wholeBookEnabled").and_then(|v| v.as_bool()) {
        cfg.online_whole_book_enabled = b;
    }
    cfg.save(&state.paths.data_dir)?;
    if let Some(k) = arg_opt_str(args, "apiKey") {
        if !k.is_empty() {
            services::credentials::save_online_key(&k)?;
        }
    }
    let key_configured = services::credentials::get_online_key()
        .map(|k| !k.is_empty())
        .unwrap_or(false);
    Ok(json!({
        "saved": true,
        "key_configured": key_configured,
        "lookup_enabled": cfg.online_lookup_enabled,
        "whole_book_enabled": cfg.online_whole_book_enabled,
    }))
}

fn handle_online_config_test(state: &ServerState, args: &Value) -> Result<Value, String> {
    let cfg = services::config::Config::load(&state.paths.data_dir);
    let ep = arg_opt_str(args, "endpoint").unwrap_or(cfg.online_endpoint);
    let md = arg_opt_str(args, "model").unwrap_or(cfg.online_model);
    let key = match arg_opt_str(args, "apiKey") {
        Some(k) if !k.is_empty() => k,
        _ => services::credentials::get_online_key().unwrap_or_default(),
    };
    infrastructure::online_client::test_connection(&ep, &key, &md)
}

fn handle_online_config_clear_key() -> Result<Value, String> {
    services::credentials::delete_online_key()?;
    Ok(json!({ "cleared": true }))
}

fn handle_wizard_state(_state: &ServerState) -> Result<Value, String> {
    // 2026-11-29 (Rev.2 §3.4-1): 服务端**恒为完成** —— 镜像里没有本地模型/数据目录
    // 这些向导步骤, 空卷首启不能把用户关进一个走不下去的向导。步数用
    // wizard_service 导出的常量, 不写魔法数字 (旧实现写死 set_step(3), 与 TOTAL_STEPS=6
    // 已经不一致)。前端在 reader-server 下根本不注册 wizard, 这里是双保险。
    Ok(json!({
        "step": application::wizard_service::TOTAL_STEPS,
        "status": "done",
        "skipped_in_server": true,
    }))
}

fn handle_wizard_submit(state: &ServerState, args: &Value) -> Result<Value, String> {
    let step = arg_i64(args, "step", 1);
    application::wizard_service::set_step(&state.db, step, "in_progress")?;
    Ok(Value::Null)
}

fn handle_wizard_finish(state: &ServerState) -> Result<Value, String> {
    application::wizard_service::set_step(&state.db, 3, "done")?;
    Ok(Value::Null)
}

fn handle_wizard_reset(state: &ServerState) -> Result<Value, String> {
    application::wizard_service::reset(&state.db)?;
    Ok(Value::Null)
}

fn handle_transfer_export(state: &ServerState, args: &Value) -> Result<Value, String> {
    let scope = args.get("scope").and_then(|v| v.as_array()).map(|arr| {
        arr.iter()
            .filter_map(|x| x.as_str().map(|s| s.to_string()))
            .collect::<Vec<_>>()
    });
    match scope {
        Some(s) if !s.is_empty() => {
            application::transfer_service::export_aidu_data_scoped(&state.db, Some(&s))
        }
        _ => application::transfer_service::export_aidu_data(&state.db),
    }
}

fn handle_transfer_import(state: &ServerState, args: &Value) -> Result<Value, String> {
    let backup = args.get("backup").ok_or("缺少 backup")?;
    application::transfer_service::import_aidu_data(&state.db, backup)
}
