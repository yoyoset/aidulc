//! commands/remote_push.rs —— 备料台「推送到服务器」配置与执行 (Rev.2 §3.5, 2026-11-29)

use serde_json::{json, Value};
use tauri::State;

use crate::services::{config::Config, credentials, remote_push};

fn token_hint() -> Option<String> {
    let t = credentials::get_remote_push_token().ok()?;
    let t = t.trim();
    if t.is_empty() {
        return None;
    }
    let chars: Vec<char> = t.chars().collect();
    let tail: String = chars[chars.len().saturating_sub(4)..].iter().collect();
    Some(format!("••••{tail}"))
}

#[tauri::command]
pub fn remote_push_config_get(paths: State<crate::DataPaths>) -> Result<Value, String> {
    let cfg = Config::load(&paths.inner().data_dir);
    Ok(json!({
        "server_url": cfg.remote_server_url,
        "token_configured": credentials::get_remote_push_token().map(|t| !t.trim().is_empty()).unwrap_or(false),
        "token_hint": token_hint(),
    }))
}

#[tauri::command]
pub fn remote_push_config_set(
    paths: State<crate::DataPaths>,
    server_url: String,
    token: Option<String>,
) -> Result<Value, String> {
    let dir = paths.inner().data_dir.clone();
    let url = server_url.trim().trim_end_matches('/').to_string();
    if !url.is_empty() && !url.starts_with("http://") && !url.starts_with("https://") {
        return Err("服务器地址要以 http:// 或 https:// 开头".into());
    }
    let mut cfg = Config::load(&dir);
    cfg.remote_server_url = url;
    cfg.save(&dir)?;
    if let Some(t) = token {
        if t.trim().is_empty() {
            credentials::delete_remote_push_token()?;
        } else {
            credentials::save_remote_push_token(&t)?;
        }
    }
    Ok(json!({
        "saved": true,
        "token_configured": credentials::get_remote_push_token().map(|t| !t.trim().is_empty()).unwrap_or(false),
        "token_hint": token_hint(),
    }))
}

#[tauri::command]
pub fn remote_push_test(
    paths: State<crate::DataPaths>,
    server_url: Option<String>,
    token: Option<String>,
) -> Result<Value, String> {
    let cfg = Config::load(&paths.inner().data_dir);
    let base = server_url.unwrap_or(cfg.remote_server_url);
    let tok = token.unwrap_or_else(|| credentials::get_remote_push_token().unwrap_or_default());
    remote_push::test_connection(&base, &tok)
}

#[tauri::command]
pub async fn remote_push_book(
    db: State<'_, crate::store::Db>,
    paths: State<'_, crate::DataPaths>,
    edition_id: String,
) -> Result<Value, String> {
    let ed = crate::store::editions_repo::EditionsRepo::new(db.inner())
        .get(&edition_id)
        .ok_or("译本不存在")?;
    let cfg = Config::load(&paths.inner().data_dir);
    if cfg.remote_server_url.trim().is_empty() {
        return Err("先到 设置 → 服务器推送 填服务器地址和推送令牌".into());
    }
    let token = credentials::get_remote_push_token()?;
    if token.trim().is_empty() {
        return Err("先到 设置 → 服务器推送 填推送令牌 (服务端「设备与令牌」生成)".into());
    }
    let data_dir = paths.inner().data_dir.clone();
    let base = cfg.remote_server_url.clone();
    let pack = std::path::PathBuf::from(ed.pack_dir);
    let src_lang = ed.source_language.clone();
    let tgt_lang = ed.target_language.clone();
    let tags = ed.tags.clone();
    let origin = ed.id.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let meta = remote_push::PushMeta {
            edition_id: &origin,
            pack_dir: &pack,
            source_language: &src_lang,
            target_language: &tgt_lang,
            tags: &tags,
        };
        remote_push::push_book(&data_dir, &base, &token, &meta)
    })
    .await
    .map_err(|e| format!("推送任务异常: {e}"))??;
    let mut v = serde_json::to_value(&outcome).map_err(|e| e.to_string())?;
    v["message"] = json!(if outcome.unchanged {
        "已是最新, 服务器没有重复写入"
    } else if outcome.layout_changed {
        "已更新, 但章节/句数变了: 手机上的阅读位置可能有偏移"
    } else if outcome.replaced {
        "已更新, 阅读进度保持不变"
    } else {
        "已推送到服务器, 手机书架会自动出现"
    });
    Ok(v)
}

#[tauri::command]
pub fn remote_push_status(
    db: State<crate::store::Db>,
    paths: State<crate::DataPaths>,
    edition_id: String,
) -> Result<Value, String> {
    let ed = crate::store::editions_repo::EditionsRepo::new(db.inner()).get(&edition_id);
    let Some(ed) = ed else {
        return Ok(json!({ "status": "never" }));
    };
    let st = remote_push::push_status(
        &paths.inner().data_dir,
        &edition_id,
        std::path::Path::new(&ed.pack_dir),
    );
    Ok(json!({ "status": st }))
}
