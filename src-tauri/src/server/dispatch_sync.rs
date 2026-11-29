//! server/dispatch_sync.rs —— 同步状态与多后端管理命令转发

use serde_json::{json, Value};

use super::{arg_bool, arg_opt_str, arg_str, ServerState};
use crate::infrastructure::lock::MutexExt;
use crate::{application, infrastructure, services};

pub fn try_dispatch(
    state: &ServerState,
    cmd: &str,
    args: &Value,
    ctx: &super::auth::Ctx,
) -> Option<Result<Value, String>> {
    // 2.0 (G2): 身份只认服务端会话 —— 覆盖式注入 userId, 请求里传什么都不算数。
    let mut args = args.clone();
    if let Some(o) = args.as_object_mut() {
        o.insert("userId".into(), json!(ctx.user_id));
    }
    let args = &args;
    match cmd {
        "sync_status" => Some(handle_sync_status(state, args)),
        "sync_now" => Some(handle_sync_now(state, args)),
        "sync_pull_now" => Some(handle_sync_pull_now(state, args)),
        "sync_force_full" => Some(handle_sync_force_full(state, args)),
        "sync_backends_list" => Some(handle_sync_backends_list(state, args)),
        "sync_backend_add" => Some(handle_sync_backend_add(state, args)),
        "sync_backend_switch" => Some(handle_sync_backend_switch(state, args)),
        "sync_backend_toggle" => Some(handle_sync_backend_toggle(state, args)),
        "sync_backend_remove" => Some(handle_sync_backend_remove(state, args)),
        "sync_auth_device" => Some(handle_sync_auth_device(state, args)),
        "sync_connect_token" => Some(handle_sync_connect_token(state, args)),
        "sync_make_code" => Some(handle_sync_make_code(state, args)),
        "sync_disconnect" => Some(handle_sync_disconnect(state, args)),
        "sync_config_set" => Some(handle_sync_config_set(state, args)),
        _ => None,
    }
}

fn endpoint_state(user_id: &str, url: &str) -> Result<(String, String, String), String> {
    let mut server_user =
        services::credentials::get_server_user_for_endpoint(user_id, url).unwrap_or_default();
    if server_user.is_empty() {
        server_user = services::credentials::get_server_user_for(user_id).unwrap_or_default();
    }
    let endpoint_key = format!("{url}|{server_user}");
    services::credentials::migrate_cf_token_for(user_id, &endpoint_key)?;
    let token = services::credentials::get_cf_token_for_endpoint(user_id, &endpoint_key)
        .unwrap_or_default();
    Ok((endpoint_key, token, server_user))
}

fn handle_sync_status(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let url = state.svc.cf_worker_url.lock_or_recover().clone();
    let (endpoint_key, token, _) = endpoint_state(&user_id, &url)?;
    let s = application::sync_service::get_status(&state.db, &url, &token, &user_id, &endpoint_key);
    serde_json::to_value(s).map_err(|e| e.to_string())
}

fn handle_sync_now(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let active_url = state.svc.cf_worker_url.lock_or_recover().clone();
    let _ = endpoint_state(&user_id, &active_url)?;
    let mut cfg = services::config::Config::load(&state.paths.data_dir);
    let (backends, _) = cfg.backends_including_active();
    let results =
        application::sync_service::sync_now_all(&state.db, &user_id, &backends, &active_url)?;
    serde_json::to_value(results).map_err(|e| e.to_string())
}

fn handle_sync_pull_now(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let url = state.svc.cf_worker_url.lock_or_recover().clone();
    let (endpoint_key, token, server_user) = endpoint_state(&user_id, &url)?;
    let s = application::sync_service::sync_pull(
        &state.db,
        &url,
        &token,
        &server_user,
        &user_id,
        &endpoint_key,
    )?;
    serde_json::to_value(s).map_err(|e| e.to_string())
}

fn handle_sync_force_full(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    application::sync_service::force_full_reset(&state.db, &user_id)?;
    Ok(Value::Null)
}

fn handle_sync_backends_list(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let mut cfg = services::config::Config::load(&state.paths.data_dir);
    let (backends, changed) = cfg.backends_including_active();
    if changed {
        let _ = cfg.save(&state.paths.data_dir);
    }
    let active_url = state.svc.cf_worker_url.lock_or_recover().clone();
    let out: Vec<Value> = backends
        .iter()
        .map(|b| {
            let (ek, token, _) = endpoint_state(&user_id, &b.url).unwrap_or_default();
            let sync_st =
                crate::store::sync_state_repo::SyncStateRepo::new(&state.db).get(&user_id, &ek);
            let enabled = sync_st.map(|s| s.enabled).unwrap_or(true);
            json!({
                "name": b.name,
                "url": b.url,
                "enabled": enabled,
                "active": b.url == active_url,
                "connected": !token.is_empty(),
            })
        })
        .collect();
    Ok(Value::Array(out))
}

fn handle_sync_backend_add(state: &ServerState, args: &Value) -> Result<Value, String> {
    let name = arg_str(args, "name", "");
    let url = arg_str(args, "url", "").trim_end_matches('/').to_string();
    let mut cfg = services::config::Config::load(&state.paths.data_dir);
    cfg.sync_backends.push(services::config::SyncBackend {
        name: name.clone(),
        url: url.clone(),
    });
    if cfg.cf_worker_url.is_empty() {
        cfg.cf_worker_url = url.clone();
        *state.svc.cf_worker_url.lock_or_recover() = url;
    }
    cfg.save(&state.paths.data_dir)?;
    Ok(json!({ "name": name }))
}

fn handle_sync_backend_switch(state: &ServerState, args: &Value) -> Result<Value, String> {
    let name = arg_str(args, "name", "");
    let mut cfg = services::config::Config::load(&state.paths.data_dir);
    let url = cfg
        .sync_backends
        .iter()
        .find(|b| b.name == name)
        .map(|b| b.url.clone())
        .ok_or_else(|| format!("后端不存在: {name}"))?;
    cfg.cf_worker_url = url.clone();
    cfg.save(&state.paths.data_dir)?;
    *state.svc.cf_worker_url.lock_or_recover() = url.clone();
    Ok(json!({ "switched": true, "url": url }))
}

fn handle_sync_backend_toggle(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let name = arg_str(args, "name", "");
    let enabled = arg_bool(args, "enabled", true);
    let cfg = services::config::Config::load(&state.paths.data_dir);
    let url = cfg
        .sync_backends
        .iter()
        .find(|b| b.name == name)
        .map(|b| b.url.clone())
        .ok_or_else(|| format!("后端不存在: {name}"))?;
    let (ek, _, _) = endpoint_state(&user_id, &url)?;
    crate::store::sync_state_repo::SyncStateRepo::new(&state.db)
        .set_enabled(&user_id, &ek, enabled)?;
    Ok(json!({ "enabled": enabled }))
}

fn handle_sync_backend_remove(state: &ServerState, args: &Value) -> Result<Value, String> {
    let name = arg_str(args, "name", "");
    let mut cfg = services::config::Config::load(&state.paths.data_dir);
    cfg.sync_backends.retain(|b| b.name != name);
    cfg.save(&state.paths.data_dir)?;
    Ok(Value::Null)
}

fn handle_sync_auth_device(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let worker_url = arg_str(args, "workerUrl", "")
        .trim_end_matches('/')
        .to_string();
    let secret = arg_opt_str(args, "rootSecret").or_else(|| arg_opt_str(args, "secret"));
    let code = arg_opt_str(args, "code");
    let device_name = arg_opt_str(args, "deviceName").unwrap_or_else(|| "aidulc-server".into());
    let resp = infrastructure::sync_v1_client::auth_device(
        &worker_url,
        secret.as_deref(),
        code.as_deref(),
        &device_name,
    )?;
    if resp.token.is_empty() {
        return Err("服务端未返回 token".into());
    }
    let endpoint_key = format!("{worker_url}|{}", resp.user_id);
    services::credentials::save_server_user_for_endpoint(&user_id, &worker_url, &resp.user_id)?;
    services::credentials::save_cf_token_for_endpoint(&user_id, &endpoint_key, &resp.token)?;
    let mut cfg = services::config::Config::load(&state.paths.data_dir);
    cfg.cf_worker_url = worker_url.clone();
    cfg.save(&state.paths.data_dir)?;
    *state.svc.cf_worker_url.lock_or_recover() = worker_url;
    Ok(json!({ "connected": true, "server_user": resp.user_id }))
}

fn handle_sync_connect_token(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let worker_url = arg_str(args, "workerUrl", "")
        .trim_end_matches('/')
        .to_string();
    let token = arg_str(args, "token", "");
    let server_user = arg_str(args, "serverUser", "");
    let endpoint_key = format!("{worker_url}|{server_user}");
    services::credentials::save_server_user_for_endpoint(&user_id, &worker_url, &server_user)?;
    services::credentials::save_cf_token_for_endpoint(&user_id, &endpoint_key, &token)?;
    let mut cfg = services::config::Config::load(&state.paths.data_dir);
    cfg.cf_worker_url = worker_url.clone();
    cfg.save(&state.paths.data_dir)?;
    *state.svc.cf_worker_url.lock_or_recover() = worker_url;
    Ok(json!({ "connected": true }))
}

fn handle_sync_make_code(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let kind = arg_opt_str(args, "kind").unwrap_or_else(|| "add-device".into());
    let name = arg_opt_str(args, "name");
    let url = state.svc.cf_worker_url.lock_or_recover().clone();
    let (_ek, token, _) = endpoint_state(&user_id, &url)?;
    let resp = infrastructure::sync_v1_client::make_code(&url, &token, &kind, name.as_deref())?;
    serde_json::to_value(resp).map_err(|e| e.to_string())
}

fn handle_sync_disconnect(state: &ServerState, args: &Value) -> Result<Value, String> {
    let user_id = arg_opt_str(args, "userId").unwrap_or_else(|| "me".into());
    let url = state.svc.cf_worker_url.lock_or_recover().clone();
    let (ek, _, _) = endpoint_state(&user_id, &url)?;
    let _ = services::credentials::delete_cf_token_for_endpoint(&user_id, &ek);
    Ok(Value::Null)
}

fn handle_sync_config_set(state: &ServerState, args: &Value) -> Result<Value, String> {
    let url = arg_str(args, "workerUrl", "")
        .trim_end_matches('/')
        .to_string();
    let mut cfg = services::config::Config::load(&state.paths.data_dir);
    cfg.cf_worker_url = url.clone();
    cfg.save(&state.paths.data_dir)?;
    *state.svc.cf_worker_url.lock_or_recover() = url;
    Ok(Value::Null)
}
