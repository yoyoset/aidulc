//! services/credentials.rs —— 跨平台凭据存储 (M1: CF token / API key 永不落进 config.toml 与 WebView)
//!
//! - Windows: Windows Credential Manager (`keyring` crate)
//! - Linux/Docker: 受限权限 JSON 文件 (`0600`, `$AIDULC_SECRETS_FILE` 或 `$DATA_DIR/secrets.json`),
//!   并支持环境变量兜底 (`AIDULC_ONLINE_KEY`)。
//!
//! 失败策略: 无法访问时返回错误而不是静默用空 token (避免"以为已配置实际没配置")。

const SERVICE: &str = "aidulc";
const TOKEN_ACCOUNT: &str = "cf-worker-token";
const TOKEN_ACCOUNT_PREFIX: &str = "cf-worker-token-user-";
const SERVER_USER_ACCOUNT_PREFIX: &str = "cf-server-user-";
// K3 (2026-08-11): 在线 AI 引擎 API key —— 不落明文、不进 config.toml
const ONLINE_KEY_ACCOUNT: &str = "online-ai-key";
/// Rev.2 §3.5 (2026-11-29): 备料台推送令牌 —— 不落 config.toml
const REMOTE_PUSH_ACCOUNT: &str = "remote-push-token";

#[cfg(windows)]
mod backend {
    use keyring::{Entry, Error as KeyringError};

    pub fn set_secret(
        service: &str,
        account: &str,
        value: &str,
        label: &str,
    ) -> Result<(), String> {
        let entry = Entry::new(service, account).map_err(|e| format!("创建凭据条目失败: {e}"))?;
        entry
            .set_password(value)
            .map_err(|e| format!("保存{label}失败: {e}"))
    }

    pub fn get_secret(service: &str, account: &str, label: &str) -> Result<String, String> {
        let entry = Entry::new(service, account).map_err(|e| format!("创建凭据条目失败: {e}"))?;
        match entry.get_password() {
            Ok(v) => Ok(v),
            Err(KeyringError::NoEntry) => Ok(String::new()),
            Err(e) => Err(format!("读{label}失败: {e}")),
        }
    }

    pub fn delete_secret(
        service: &str,
        account: &str,
        label: &str,
        ignore_missing: bool,
    ) -> Result<(), String> {
        let entry = Entry::new(service, account).map_err(|e| format!("创建凭据条目失败: {e}"))?;
        match entry.delete_credential() {
            Ok(()) => Ok(()),
            Err(KeyringError::NoEntry) if ignore_missing => Ok(()),
            Err(e) => Err(format!("删除{label}失败: {e}")),
        }
    }
}

#[cfg(not(windows))]
mod backend {
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Mutex;

    static FILE_LOCK: Mutex<()> = Mutex::new(());

    fn secrets_path() -> PathBuf {
        if let Ok(p) = std::env::var("AIDULC_SECRETS_FILE") {
            if !p.trim().is_empty() {
                return PathBuf::from(p);
            }
        }
        if let Ok(d) = std::env::var("AIDULC_DATA_DIR") {
            if !d.trim().is_empty() {
                return PathBuf::from(d).join("secrets.json");
            }
        }
        crate::services::config::user_data_dir().join("secrets.json")
    }

    fn load_map(path: &std::path::Path) -> Result<BTreeMap<String, String>, String> {
        if !path.exists() {
            return Ok(BTreeMap::new());
        }
        let text = std::fs::read_to_string(path).map_err(|e| format!("读取凭据文件失败: {e}"))?;
        if text.trim().is_empty() {
            return Ok(BTreeMap::new());
        }
        serde_json::from_str(&text).map_err(|e| format!("解析凭据文件失败: {e}"))
    }

    fn save_map(path: &std::path::Path, map: &BTreeMap<String, String>) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建凭据目录失败: {e}"))?;
        }
        let json = serde_json::to_string_pretty(map).map_err(|e| format!("序列化凭据失败: {e}"))?;
        std::fs::write(path, json).map_err(|e| format!("写入凭据文件失败: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn set_secret(
        _service: &str,
        account: &str,
        value: &str,
        label: &str,
    ) -> Result<(), String> {
        let _guard = FILE_LOCK.lock().map_err(|e| format!("凭据锁异常: {e}"))?;
        let path = secrets_path();
        let mut map = load_map(&path)?;
        map.insert(account.to_string(), value.to_string());
        save_map(&path, &map).map_err(|e| format!("保存{label}失败: {e}"))
    }

    pub fn get_secret(_service: &str, account: &str, label: &str) -> Result<String, String> {
        let _guard = FILE_LOCK.lock().map_err(|e| format!("凭据锁异常: {e}"))?;
        let path = secrets_path();
        let map = load_map(&path).map_err(|e| format!("读{label}失败: {e}"))?;
        if let Some(v) = map.get(account) {
            return Ok(v.clone());
        }
        if account == super::ONLINE_KEY_ACCOUNT {
            if let Ok(env_key) = std::env::var("AIDULC_ONLINE_KEY") {
                if !env_key.trim().is_empty() {
                    return Ok(env_key);
                }
            }
        }
        Ok(String::new())
    }

    pub fn delete_secret(
        _service: &str,
        account: &str,
        label: &str,
        _ignore_missing: bool,
    ) -> Result<(), String> {
        let _guard = FILE_LOCK.lock().map_err(|e| format!("凭据锁异常: {e}"))?;
        let path = secrets_path();
        let mut map = load_map(&path)?;
        map.remove(account);
        save_map(&path, &map).map_err(|e| format!("删除{label}失败: {e}"))
    }
}

#[allow(dead_code)]
pub fn save_cf_token(token: &str) -> Result<(), String> {
    if token.is_empty() {
        return Err("token 不能为空".into());
    }
    backend::set_secret(SERVICE, TOKEN_ACCOUNT, token, " token ")
}

#[allow(dead_code)]
pub fn get_cf_token() -> Result<String, String> {
    backend::get_secret(SERVICE, TOKEN_ACCOUNT, " token ")
}

// ---- V6 (2026-08-09): 按 user 分账 ----

pub fn save_cf_token_for(user_id: &str, token: &str) -> Result<(), String> {
    if token.is_empty() {
        return Err("token 不能为空".into());
    }
    let account = format!("{TOKEN_ACCOUNT_PREFIX}{user_id}");
    backend::set_secret(SERVICE, &account, token, " token ")
}

pub fn get_cf_token_for(user_id: &str) -> Result<String, String> {
    let t0 = crate::store::now_ms_for_store();
    let account = format!("{TOKEN_ACCOUNT_PREFIX}{user_id}");
    let r = backend::get_secret(SERVICE, &account, " token ");
    crate::infrastructure::log::info(
        "keyring",
        &format!(
            "get_cf_token_for({user_id}) {}ms",
            crate::store::now_ms_for_store() - t0
        ),
    );
    r
}

pub fn delete_cf_token_for(user_id: &str) -> Result<(), String> {
    let account = format!("{TOKEN_ACCOUNT_PREFIX}{user_id}");
    backend::delete_secret(SERVICE, &account, " token ", false)
}

// ---- UX5 #3 (M3, 2026-08-13): token 按 (主体, 后端) 分账 ----

fn fnv1a_hex(s: &str) -> String {
    let mut h = 0xcbf29ce484222325u64;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{:016x}", h)
}

fn endpoint_account(user_id: &str, endpoint_key: &str) -> String {
    format!(
        "{TOKEN_ACCOUNT_PREFIX}{user_id}-{}",
        fnv1a_hex(endpoint_key)
    )
}

pub fn save_cf_token_for_endpoint(
    user_id: &str,
    endpoint_key: &str,
    token: &str,
) -> Result<(), String> {
    if token.is_empty() {
        return Err("token 不能为空".into());
    }
    backend::set_secret(
        SERVICE,
        &endpoint_account(user_id, endpoint_key),
        token,
        " token ",
    )
}

pub fn get_cf_token_for_endpoint(user_id: &str, endpoint_key: &str) -> Result<String, String> {
    backend::get_secret(SERVICE, &endpoint_account(user_id, endpoint_key), " token ")
}

pub fn delete_cf_token_for_endpoint(user_id: &str, endpoint_key: &str) -> Result<(), String> {
    backend::delete_secret(
        SERVICE,
        &endpoint_account(user_id, endpoint_key),
        " token ",
        false,
    )
}

pub fn migrate_cf_token_for(user_id: &str, endpoint_key: &str) -> Result<bool, String> {
    if endpoint_key.is_empty() {
        return Ok(false);
    }
    let old_account = format!("{TOKEN_ACCOUNT_PREFIX}{user_id}");
    let old = backend::get_secret(SERVICE, &old_account, "老凭据")?;
    if old.is_empty() {
        return Ok(false);
    }
    save_cf_token_for_endpoint(user_id, endpoint_key, &old)?;
    let _ = backend::delete_secret(SERVICE, &old_account, "老凭据", true);
    Ok(true)
}

// ---- UX A1 (2026-08-11): 服务端 user_id ----

pub fn save_server_user_for(user_id: &str, server_user_id: &str) -> Result<(), String> {
    if server_user_id.is_empty() {
        return Ok(());
    }
    let account = format!("{SERVER_USER_ACCOUNT_PREFIX}{user_id}");
    backend::set_secret(SERVICE, &account, server_user_id, "服务端 user ")
}

pub fn get_server_user_for(user_id: &str) -> Result<String, String> {
    let account = format!("{SERVER_USER_ACCOUNT_PREFIX}{user_id}");
    backend::get_secret(SERVICE, &account, "服务端 user ")
}

fn server_user_account(user_id: &str, url: &str) -> String {
    format!("{SERVER_USER_ACCOUNT_PREFIX}{user_id}-{}", fnv1a_hex(url))
}

pub fn save_server_user_for_endpoint(
    user_id: &str,
    url: &str,
    server_user_id: &str,
) -> Result<(), String> {
    if server_user_id.is_empty() {
        return Ok(());
    }
    backend::set_secret(
        SERVICE,
        &server_user_account(user_id, url),
        server_user_id,
        "服务端 user ",
    )
}

pub fn get_server_user_for_endpoint(user_id: &str, url: &str) -> Result<String, String> {
    backend::get_secret(SERVICE, &server_user_account(user_id, url), "服务端 user ")
}

#[allow(dead_code)]
pub fn delete_server_user_for_endpoint(user_id: &str, url: &str) -> Result<(), String> {
    backend::delete_secret(
        SERVICE,
        &server_user_account(user_id, url),
        "服务端 user ",
        true,
    )
}

#[allow(dead_code)]
pub fn delete_cf_token() -> Result<(), String> {
    backend::delete_secret(SERVICE, TOKEN_ACCOUNT, " token ", true)
}

// ---- K3 (2026-08-11): 在线 AI 引擎 API key ----

pub fn save_online_key(key: &str) -> Result<(), String> {
    if key.is_empty() {
        return Err("API key 不能为空".into());
    }
    backend::set_secret(SERVICE, ONLINE_KEY_ACCOUNT, key, " API key ")
}

pub fn get_online_key() -> Result<String, String> {
    backend::get_secret(SERVICE, ONLINE_KEY_ACCOUNT, " API key ")
}

pub fn delete_online_key() -> Result<(), String> {
    backend::delete_secret(SERVICE, ONLINE_KEY_ACCOUNT, " API key ", true)
}

// ---- 备料台推送令牌 (Rev.2 §3.5) ----

pub fn save_remote_push_token(token: &str) -> Result<(), String> {
    if token.trim().is_empty() {
        return Err("推送令牌不能为空".into());
    }
    backend::set_secret(SERVICE, REMOTE_PUSH_ACCOUNT, token.trim(), "推送令牌")
}

pub fn get_remote_push_token() -> Result<String, String> {
    backend::get_secret(SERVICE, REMOTE_PUSH_ACCOUNT, "推送令牌")
}

pub fn delete_remote_push_token() -> Result<(), String> {
    backend::delete_secret(SERVICE, REMOTE_PUSH_ACCOUNT, "推送令牌", true)
}

/// 2026-11-29 (Rev.2 §3.3): 管理页展示用的掩码 (末 4 位)。**绝不返回明文** ——
/// 前端拿到的只有 `••••abcd`, 泄漏了也拼不出可用凭据。
pub fn online_key_hint() -> Option<String> {
    let key = get_online_key().ok()?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    let chars: Vec<char> = key.chars().collect();
    let tail: String = chars[chars.len().saturating_sub(4)..].iter().collect();
    Some(format!("••••{tail}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_token_rejected() {
        assert!(save_cf_token("").is_err());
    }

    #[test]
    fn save_get_delete_roundtrip() {
        let _ = delete_cf_token();
        save_cf_token("test-token-123").expect("保存应成功");
        assert_eq!(get_cf_token().unwrap(), "test-token-123");
        delete_cf_token().expect("删除应成功");
        assert_eq!(get_cf_token().unwrap(), "", "删除后应返回空 (未配置)");
    }
}
