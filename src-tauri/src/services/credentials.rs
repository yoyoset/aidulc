//! services/credentials.rs —— 跨平台凭据存储 (在线 AI key / 备料台推送令牌永不落进 config.toml 与 WebView)
//!
//! - Windows: Windows Credential Manager (`keyring` crate)
//! - Linux/Docker: 受限权限 JSON 文件 (`0600`, `$AIDULC_SECRETS_FILE` 或 `$DATA_DIR/secrets.json`),
//!   并支持环境变量兜底 (`AIDULC_ONLINE_KEY`)。
//!
//! 失败策略: 无法访问时返回错误而不是静默用空 token (避免"以为已配置实际没配置")。

const SERVICE: &str = "aidulc";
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
