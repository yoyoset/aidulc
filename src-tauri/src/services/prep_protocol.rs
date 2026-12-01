//! services/prep_protocol.rs —— `aidulc-prep://` 自定义协议解析 (docs/04 §3.3, WP M4-3)
//!
//! 安全红线 (CR-03): 唤起 URI **只允许带 server 地址**。明文 Ingest Key 走本机凭据库,
//! 绝不出现在 URL 里 —— URL 会进浏览器历史、系统日志与其他应用的进程列表。
//! 因此这里不解析、不转发任何 token/key 参数, 即使对方传了也直接忽略。
//!
//! 纯函数 + 单测: 协议解析没有 I/O, main() 只负责把结果写进 config.toml。

/// 允许的 server 地址长度上限 (超长几乎一定是注入/垃圾数据)。
const MAX_SERVER_LEN: usize = 300;

/// 从命令行参数里找备料台地址。支持两种写法:
/// - `aidulc-prep://open?server=http%3A%2F%2F10.1.1.13%3A8115`
/// - `--server=http://10.1.1.13:8115` (开发/测试直呼)
pub fn launch_server(args: &[String]) -> Option<String> {
    for a in args.iter().skip(1) {
        let s = a.trim().trim_matches('"');
        if let Some(rest) = s.strip_prefix("aidulc-prep://") {
            if let Some(server) = server_from_query(rest) {
                return Some(server);
            }
        } else if let Some(rest) = s.strip_prefix("--server=") {
            if let Some(server) = normalize(rest) {
                return Some(server);
            }
        }
    }
    None
}

/// `open?server=...&x=y` → server 值 (只认 server, 其它参数一律丢弃)
fn server_from_query(rest: &str) -> Option<String> {
    let query = rest.split_once('?').map(|(_, q)| q).unwrap_or("");
    for pair in query.split('&') {
        if let Some(raw) = pair.strip_prefix("server=") {
            if let Some(server) = normalize(raw) {
                return Some(server);
            }
        }
    }
    None
}

/// 百分号解码 + 校验。只接受 http/https, 去掉尾部斜杠 —— 与 remote_push_config_set
/// 的归一化口径一致 (地址比较不会因为一个斜杠判成两个服务器)。
fn normalize(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut buf: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            buf.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            buf.push(bytes[i]);
            i += 1;
        }
    }
    let out = String::from_utf8(buf).ok()?;
    let lower = out.trim().to_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return None;
    }
    if out.len() > MAX_SERVER_LEN || out.chars().any(|c| c.is_whitespace()) {
        return None;
    }
    Some(out.trim().trim_end_matches('/').to_string())
}

/// Windows: 把 `aidulc-prep://` 注册到当前用户 (HKCU, 不需要管理员)。
/// 指向本 exe: 双击/协议唤起时由 `launch_server()` 解析 server 参数。
///
/// 为什么在启动时注册而不是只写安装脚本: 便携版没有安装器; 用户把 exe 拖到别的
/// 目录后旧注册会指向不存在的路径。每次启动刷新一次是最小惊讶的做法 (幂等, 毫秒级)。
/// 失败只记日志不阻塞启动 —— 协议唤起是便利功能, 不是运行前提。
#[cfg(windows)]
pub fn register_scheme(exe: &std::path::Path) -> Result<(), String> {
    let exe = exe.to_string_lossy().to_string();
    let command = format!("\"{exe}\" \"%1\"");
    let entries: [(&str, &str, &str); 3] = [
        (r"HKCU\Software\Classes\aidulc-prep", "", "URL:aidulc Prep"),
        (r"HKCU\Software\Classes\aidulc-prep", "URL Protocol", ""),
        (
            r"HKCU\Software\Classes\aidulc-prep\shell\open\command",
            "",
            command.as_str(),
        ),
    ];
    for (key, name, value) in entries {
        let mut cmd = std::process::Command::new("reg");
        cmd.args(["add", key]);
        if name.is_empty() {
            cmd.args(["/ve"]);
        } else {
            cmd.args(["/v", name]);
        }
        cmd.args(["/t", "REG_SZ", "/d", value, "/f"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let out = cmd
            .output()
            .map_err(|e| format!("调用 reg.exe 失败: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "注册协议失败 ({key}): {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_percent_encoded_protocol_uri() {
        let a = args(&[
            "aidulc.exe",
            "aidulc-prep://open?server=http%3A%2F%2F10.1.1.13%3A8115",
        ]);
        assert_eq!(launch_server(&a).as_deref(), Some("http://10.1.1.13:8115"));
    }

    #[test]
    fn ignores_key_parameters_entirely() {
        // 明文 key 不允许进 URL; 即使旧客户端传了也不读、不落盘
        let a = args(&[
            "aidulc.exe",
            "aidulc-prep://open?server=https%3A%2F%2Faidulc.example&key=SECRET&token=SECRET",
        ]);
        let got = launch_server(&a).unwrap();
        assert_eq!(got, "https://aidulc.example");
        assert!(!got.contains("SECRET"));
    }

    #[test]
    fn accepts_plain_flag_and_strips_trailing_slash() {
        let a = args(&["aidulc.exe", "--server=http://127.0.0.1:8115/"]);
        assert_eq!(launch_server(&a).as_deref(), Some("http://127.0.0.1:8115"));
    }

    #[test]
    fn rejects_non_http_and_junk() {
        assert!(launch_server(&args(&[
            "aidulc.exe",
            "aidulc-prep://open?server=file:///etc/passwd"
        ]))
        .is_none());
        assert!(launch_server(&args(&["aidulc.exe", "--server=not a url"])).is_none());
        assert!(launch_server(&args(&["aidulc.exe"])).is_none());
        assert!(launch_server(&args(&["aidulc.exe", "aidulc-prep://open"])).is_none());
    }

    #[test]
    fn caps_length() {
        let long = format!("--server=http://{}", "a".repeat(MAX_SERVER_LEN));
        assert!(launch_server(&args(&["aidulc.exe", &long])).is_none());
    }
}
