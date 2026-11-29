//! services/remote_push.rs —— 备料台一键推书 (Rev.2 §3.5, 2026-11-29)
//!
//! 流程: 瘦身打包 (export_book_zip 已剔 audio_raw/checkpoints) → 算整包 sha256 →
//! `PUT /api/v1/books/{origin_id}` 流式上传 → 按服务端返回区分"已是最新/已替换"。
//!
//! 失败必须分类成人话 (网络不可达/令牌失效/版本不兼容/体积超限/服务端错误),
//! 不能只抛 reqwest 的英文错误 —— 用户下一步要能行动。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PushRecord {
    pub sha: String,
    pub at: i64,
    pub server: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PushState {
    #[serde(default)]
    pub by_edition: BTreeMap<String, PushRecord>,
}

fn state_path(data_dir: &Path) -> PathBuf {
    data_dir.join("remote_push_state.json")
}

fn load_state(data_dir: &Path) -> PushState {
    std::fs::read_to_string(state_path(data_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_state(data_dir: &Path, state: &PushState) -> Result<(), String> {
    let text = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    std::fs::write(state_path(data_dir), text).map_err(|e| format!("写推送状态失败: {e}"))
}

pub fn record_push(
    data_dir: &Path,
    edition_id: &str,
    sha: &str,
    server: &str,
) -> Result<(), String> {
    let mut state = load_state(data_dir);
    state.by_edition.insert(
        edition_id.to_string(),
        PushRecord {
            sha: sha.to_string(),
            at: crate::store::now_ms_for_store(),
            server: server.to_string(),
        },
    );
    save_state(data_dir, &state)
}

/// 卡片状态: `never` 从未推送 / `pushed` 已是最新 / `stale` 本地有更新。
/// 不重算 45 MB 的 sha (每次渲染书卡都算不可接受); 用书包目录最新 mtime 比上次推送时间。
pub fn push_status(data_dir: &Path, edition_id: &str, pack_dir: &Path) -> &'static str {
    let state = load_state(data_dir);
    let Some(rec) = state.by_edition.get(edition_id) else {
        return "never";
    };
    if latest_mtime(pack_dir).map(|t| t > rec.at).unwrap_or(false) {
        "stale"
    } else {
        "pushed"
    }
}

fn latest_mtime(dir: &Path) -> Option<i64> {
    let mut newest = 0i64;
    fn walk(dir: &Path, newest: &mut i64) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, newest);
            } else if let Ok(m) = e.metadata() {
                if let Ok(t) = m.modified() {
                    if let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) {
                        let ms = d.as_millis() as i64;
                        if ms > *newest {
                            *newest = ms;
                        }
                    }
                }
            }
        }
    }
    walk(dir, &mut newest);
    (newest > 0).then_some(newest)
}

fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn base_url(base: &str) -> Result<String, String> {
    let b = base.trim().trim_end_matches('/');
    if b.is_empty() {
        return Err("先填服务器地址 (如 http://10.1.1.13:8115)".into());
    }
    if !b.starts_with("http://") && !b.starts_with("https://") {
        return Err("服务器地址要以 http:// 或 https:// 开头".into());
    }
    Ok(b.to_string())
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|e| format!("HTTP 客户端初始化失败: {e}"))
}

fn file_sha256(path: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("读书包失败: {e}"))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("读书包失败: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Debug, Clone, Serialize)]
pub struct PushOutcome {
    pub server_id: String,
    pub unchanged: bool,
    pub replaced: bool,
    pub layout_changed: bool,
    pub sha: String,
    pub zip_bytes: u64,
}

/// 一次推送要带上的书目元数据 (参数打包成结构体: clippy 基线不允许再多参数函数)。
#[derive(Debug, Clone)]
pub struct PushMeta<'a> {
    pub edition_id: &'a str,
    pub pack_dir: &'a Path,
    pub source_language: &'a str,
    pub target_language: &'a str,
    pub tags: &'a [String],
}

/// 瘦身打包 → 流式 PUT → 解析结果。`origin_id` 用本机 edition_id (稳定)。
///
/// 2.0 (G7): 推送时带上书包声明的语种/标签 —— 以往服务端硬编码 en/zh-CN,
/// 非英语书推上去全变英语、分级标签每次重推就丢。
pub fn push_book(
    data_dir: &Path,
    base: &str,
    token: &str,
    meta: &PushMeta<'_>,
) -> Result<PushOutcome, String> {
    let edition_id = meta.edition_id;
    let pack_dir = meta.pack_dir;
    if token.trim().is_empty() {
        return Err("还没填推送令牌: 去服务端「我的 → 设备与令牌」生成一个 push 令牌".into());
    }
    let base = base_url(base)?;
    let tmp_dir = data_dir.join("tmp");
    std::fs::create_dir_all(&tmp_dir).map_err(|e| format!("建临时目录失败: {e}"))?;
    let ts = crate::store::now_ms_for_store();
    let zip_path = tmp_dir.join(format!("push-{ts}-{}.zip", std::process::id()));
    let src = if meta.source_language.trim().is_empty() {
        "en"
    } else {
        meta.source_language.trim()
    };
    let tgt = if meta.target_language.trim().is_empty() {
        "zh-CN"
    } else {
        meta.target_language.trim()
    };
    let tag_header = meta
        .tags
        .iter()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(",");
    let result = (|| -> Result<PushOutcome, String> {
        crate::application::book_transfer_service::export_book_zip(pack_dir, &zip_path)?;
        let zip_bytes = std::fs::metadata(&zip_path).map(|m| m.len()).unwrap_or(0);
        let sha = file_sha256(&zip_path)?;
        let file = std::fs::File::open(&zip_path).map_err(|e| format!("读临时 zip 失败: {e}"))?;
        let url = format!("{base}/api/v1/books/{}", enc(edition_id));
        let resp = client()?
            .put(&url)
            .bearer_auth(token.trim())
            .header("X-Content-SHA256", &sha)
            .header("X-Source-Language", src)
            .header("X-Target-Language", tgt)
            .header("X-Book-Tags", &tag_header)
            .header(reqwest::header::CONTENT_TYPE, "application/zip")
            .header(reqwest::header::CONTENT_LENGTH, zip_bytes)
            .body(reqwest::blocking::Body::new(file))
            .send()
            .map_err(|e| {
                format!("连不上服务器 {base}: {e}\n检查地址/网络; 外网推送确认 VPS 隧道已连通。")
            })?;
        let status = resp.status();
        let text = resp.text().unwrap_or_default();
        let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if !status.is_success() {
            return Err(human_error(status.as_u16(), &body, &base));
        }
        let data = body.get("data").cloned().unwrap_or(Value::Null);
        let server_id = data
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or(edition_id)
            .to_string();
        let unchanged = data
            .get("unchanged")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let replaced = data
            .get("replaced")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let layout_changed = data
            .get("layout_changed")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        record_push(data_dir, edition_id, &sha, &base)?;
        Ok(PushOutcome {
            server_id,
            unchanged,
            replaced,
            layout_changed,
            sha,
            zip_bytes,
        })
    })();
    let _ = std::fs::remove_file(&zip_path);
    result
}

fn human_error(status: u16, body: &Value, base: &str) -> String {
    let code = body
        .get("error")
        .and_then(|e| e.get("code"))
        .and_then(|c| c.as_str())
        .unwrap_or("");
    let msg = body
        .get("error")
        .and_then(|e| e.get("message"))
        .and_then(|c| c.as_str())
        .unwrap_or("");
    match status {
        401 => "推送令牌无效或已被吊销: 在服务器「设备与令牌」重新生成一个 push 令牌".into(),
        403 => "这个令牌没有推送权限: 需要 push 作用域 (reader 令牌不能推书)".into(),
        413 => {
            "书包超过服务器 1 GB 上传上限: 确认导出的是瘦身书包 (不含 audio_raw/checkpoints)".into()
        }
        422 if code == "UNSUPPORTED_BOOKPACK_VERSION" => {
            format!("服务器版本较旧, 不接受这个书包版本: {msg}\n先升级服务器镜像再推。")
        }
        422 => format!("书包内容被服务器拒绝: {msg}"),
        429 => "推送太频繁被服务器限流, 等一会再试".into(),
        _ if status >= 500 => {
            format!("服务器内部错误 ({status}): {msg}\n看服务器日志: docker logs aidulc")
        }
        _ => format!("推送失败 ({status} {code}): {msg}\n服务器: {base}"),
    }
}

/// 「测试连接」: 公开 capabilities (连通/版本) + runtime_capabilities (令牌/作用域/书包版本)。
pub fn test_connection(base: &str, token: &str) -> Result<Value, String> {
    let base = base_url(base)?;
    let c = client()?;
    let resp = c
        .get(format!("{base}/api/capabilities"))
        .send()
        .map_err(|e| format!("连不上 {base}: {e}\n检查地址/网络/反代是否已启动。"))?;
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    let cap: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !status.is_success() {
        return Err(format!(
            "服务器返回 {status}: {}",
            text.chars().take(200).collect::<String>()
        ));
    }
    let mut out = json!({
        "reachable": true,
        "server_version": cap.pointer("/data/server_version").and_then(|v| v.as_str()).unwrap_or(""),
        "mode": cap.pointer("/data/mode").and_then(|v| v.as_str()).unwrap_or(""),
        "auth_required": cap.pointer("/data/auth_required").and_then(|v| v.as_bool()).unwrap_or(false),
    });
    if token.trim().is_empty() {
        return Ok(out);
    }
    let resp = c
        .post(format!("{base}/api/invoke/runtime_capabilities"))
        .bearer_auth(token.trim())
        .json(&json!({}))
        .send()
        .map_err(|e| format!("令牌校验请求失败: {e}"))?;
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if status.as_u16() == 401 {
        return Err("令牌无效或已被吊销".into());
    }
    if !status.is_success() || body.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(format!("服务器拒绝令牌: {text}"));
    }
    let scope = body
        .pointer("/data/scope")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if scope != "push" && scope != "admin" {
        return Err(format!(
            "这个令牌的作用域是 {scope}, 推书需要 push 或 admin"
        ));
    }
    out["scope"] = json!(scope);
    out["bookpack_schema"] = body
        .pointer("/data/bookpack_schema")
        .cloned()
        .unwrap_or(Value::Null);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_encoding_and_base_validation() {
        assert_eq!(enc("abc-1_2"), "abc-1_2");
        assert_eq!(enc("a b/中"), "a%20b%2F%E4%B8%AD");
        assert!(base_url("10.1.1.13:8115").is_err());
        assert_eq!(
            base_url(" http://10.1.1.13:8115/ ").unwrap(),
            "http://10.1.1.13:8115"
        );
    }

    #[test]
    fn push_status_uses_mtime_and_state() {
        let dir = std::env::temp_dir().join(format!("aidulc_pushst_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pack = dir.join("pack");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(pack.join("bookpack.json"), b"{}").unwrap();
        assert_eq!(push_status(&dir, "e1", &pack), "never");
        record_push(&dir, "e1", "sha", "http://x").unwrap();
        // 刚写完的文件 mtime 可能比记录早一点点; 这里只断言不是 never
        let st = push_status(&dir, "e1", &pack);
        assert!(st == "pushed" || st == "stale", "state={st}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn human_error_mentions_action() {
        let e = human_error(401, &json!({}), "http://x");
        assert!(e.contains("重新生成"));
        let e = human_error(413, &json!({}), "http://x");
        assert!(e.contains("audio_raw"));
        let e = human_error(
            422,
            &json!({"error":{"code":"UNSUPPORTED_BOOKPACK_VERSION","message":"v9"}}),
            "http://x",
        );
        assert!(e.contains("升级服务器"));
    }
}
