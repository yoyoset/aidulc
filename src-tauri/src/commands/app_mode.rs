//! commands/app_mode.rs —— 桌面运行形态切换 (Rev.2 §3.6 / Phase 4, 2026-11-29)
//!
//! `desktop-full` (默认) / `prep-workbench`。只影响模块装配 (前端路由/导航),
//! 不迁移数据、不删任何东西; 重启生效 (运行时模块已经挂好, 热切会让用户半路丢入口)。

use serde_json::{json, Value};
use tauri::State;

use crate::services::config::Config;

#[tauri::command]
pub fn app_mode_get(paths: State<crate::DataPaths>) -> Result<Value, String> {
    let cfg = Config::load(&paths.inner().data_dir);
    let mode = crate::domain::runtime_profile::Mode::parse_lossy(&cfg.app_mode);
    Ok(json!({
        "mode": mode.as_str(),
        "restart_required": false,
    }))
}

#[tauri::command]
pub fn app_mode_set(paths: State<crate::DataPaths>, mode: String) -> Result<Value, String> {
    let parsed = match mode.trim() {
        "desktop-full" => crate::domain::runtime_profile::Mode::DesktopFull,
        "prep-workbench" => crate::domain::runtime_profile::Mode::PrepWorkbench,
        _ => return Err("未知运行形态 (只支持 desktop-full / prep-workbench)".into()),
    };
    let dir = paths.inner().data_dir.clone();
    let mut cfg = Config::load(&dir);
    let changed = cfg.app_mode != parsed.as_str();
    cfg.app_mode = parsed.as_str().to_string();
    cfg.save(&dir)?;
    Ok(json!({
        "mode": parsed.as_str(),
        "restart_required": changed,
    }))
}
