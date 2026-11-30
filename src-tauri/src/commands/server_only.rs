//! commands/server_only.rs —— 服务端专属命令的桌面占位 (2026-11-29)
//!
//! 「设备与令牌」是 13 服务端才有的能力 (`server::auth`), 但前端代码只有一份,
//! `ipc/registry.rs` 的 F29 门禁会扫描**全部**前端 invoke 并要求登记。桌面端注册
//! 同名命令并明确回"仅服务端可用", 比在门禁里开例外清单更不容易腐化:
//! 真有人在桌面端误调时得到的是人话错误, 而不是 `unknown IPC command`。
//!
//! 真正实现见 `src-tauri/src/server/auth.rs` (同名函数, 由服务端 dispatch 调用)。

use serde_json::Value;

const NOT_SERVER: &str = "设备与令牌只在 13 服务端模式可用 (当前是桌面端)";

#[tauri::command]
pub fn api_token_list() -> Result<Value, String> {
    Err(NOT_SERVER.into())
}

#[tauri::command]
pub fn api_ingest_key_create(name: String, scope: String) -> Result<Value, String> {
    let _ = (name, scope);
    Err(NOT_SERVER.into())
}

#[tauri::command]
pub fn api_token_revoke(id: String) -> Result<Value, String> {
    let _ = id;
    Err(NOT_SERVER.into())
}
