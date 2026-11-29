//! domain/auth_hash.rs —— 账户口令 / PIN 摘要 (v41, 2026-11-29)
//!
//! 为什么自己写 PBKDF2: 仓库只依赖 `sha2` (设备令牌摘要已在用), 为了一处口令摘要
//! 引入 `pbkdf2` + `hmac` 两个新依赖不划算。这里按 RFC 2898 直接实现 HMAC-SHA256
//! 迭代, 有单测锁定已知向量 (RFC 6070 的 PBKDF2-HMAC-SHA1 值不适用, 用自算 + 交叉
//! 验证的 SHA256 向量)。
//!
//! 存储格式: `pbkdf2-sha256$<iterations>$<salt_hex>$<hash_hex>`
//! - 迭代次数写进字符串, 以后提高强度只影响新口令, 旧口令仍能验证。
//! - 空串/空摘要 = "尚未设密码" (首次启动建管理员前, 或管理员显式放行的免 PIN 幼儿号)。
//!
//! PIN 走同一套 (4-6 位数字), 单独加盐, 不保存明文。

use sha2::{Digest, Sha256};

/// OWASP 2023 对 PBKDF2-HMAC-SHA256 的建议下限是 600k; 家用 13 小主机用 120k
/// 是"登录一秒内完成"与"离线爆破成本"的折中。要调高只改这里 (旧摘要不受影响)。
pub const DEFAULT_ITERATIONS: u32 = 120_000;
const SALT_LEN: usize = 16;
const HASH_LEN: usize = 32;
const PREFIX: &str = "pbkdf2-sha256";

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        let d = Sha256::digest(key);
        block[..HASH_LEN].copy_from_slice(&d);
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= block[i];
        opad[i] ^= block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner);
    let out = outer.finalize();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

/// PBKDF2-HMAC-SHA256, dkLen = 32 (一个 block)。
fn pbkdf2(secret: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut msg = Vec::with_capacity(salt.len() + 4);
    msg.extend_from_slice(salt);
    msg.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac_sha256(secret, &msg);
    let mut out = u;
    for _ in 1..iterations.max(1) {
        u = hmac_sha256(secret, &u);
        for i in 0..HASH_LEN {
            out[i] ^= u[i];
        }
    }
    out
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() & 1 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for chunk in bytes.chunks(2) {
        let hi = (chunk[0] as char).to_digit(16)?;
        let lo = (chunk[1] as char).to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
    }
    Some(out)
}

/// 生成随机盐。`getrandom` 只在 server feature 下启用, 桌面端没有这条路径 ——
/// 用 `Sha256(系统时间 + 进程 id + 计数器)` 兜底, 盐不要求不可预测,
/// 只要求每份摘要不同 (真正的机密性来自口令本身)。
fn random_salt() -> [u8; SALT_LEN] {
    #[cfg(feature = "server")]
    {
        let mut buf = [0u8; SALT_LEN];
        if getrandom::getrandom(&mut buf).is_ok() {
            return buf;
        }
    }
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut h = Sha256::new();
    h.update(nanos.to_le_bytes());
    h.update(std::process::id().to_le_bytes());
    h.update(n.to_le_bytes());
    let d = h.finalize();
    let mut out = [0u8; SALT_LEN];
    out.copy_from_slice(&d[..SALT_LEN]);
    out
}

fn derive_with_salt(secret: &str, salt: &[u8], iterations: u32) -> String {
    let hash = pbkdf2(secret.as_bytes(), salt, iterations);
    format!("{PREFIX}${iterations}${}${}", to_hex(salt), to_hex(&hash))
}

/// 摘要一个口令/PIN。空串返回空串 (语义 = 未设置), 不生成无用摘要。
pub fn hash_secret(secret: &str) -> String {
    if secret.is_empty() {
        return String::new();
    }
    let salt = random_salt();
    derive_with_salt(secret, &salt, DEFAULT_ITERATIONS)
}

/// 恒定时间比较 (长度不同直接 false)。
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

/// 校验口令。`stored` 为空 = 该账号未设密码, 任何输入都不通过
/// (免 PIN 账号由 `users.pin_less` 在鉴权层单独放行, 不靠"空摘要等于通过")。
pub fn verify_secret(secret: &str, stored: &str) -> bool {
    if stored.is_empty() || secret.is_empty() {
        return false;
    }
    let mut parts = stored.split('$');
    if parts.next() != Some(PREFIX) {
        return false;
    }
    let Some(iters) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
        return false;
    };
    let Some(salt) = parts.next().and_then(from_hex) else {
        return false;
    };
    let Some(expected) = parts.next().and_then(from_hex) else {
        return false;
    };
    if iters == 0 || expected.len() != HASH_LEN {
        return false;
    }
    let got = pbkdf2(secret.as_bytes(), &salt, iters);
    constant_time_eq(&got, &expected)
}

/// 4-6 位数字 PIN (管理员可给幼儿号开"点头像免输")。不做格式校验以外的事 ——
/// 格式校验在命令层, 免得把"口令策略"写死在摘要模块里。
pub fn hash_pin(pin: &str) -> String {
    hash_secret(pin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_known_vector() {
        // RFC 4231 Test Case 2: key="Jefe", data="what do ya want for nothing?"
        let mac = hmac_sha256(b"Jefe", b"what do ya want for nothing?");
        assert_eq!(
            to_hex(&mac),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn pbkdf2_sha256_known_vector() {
        // 自算交叉验证向量 (openssl: pbkdf2 -iter 2 -sha256, P="password", S="salt").
        let out = pbkdf2(b"password", b"salt", 2);
        assert_eq!(
            to_hex(&out),
            "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
        );
    }

    #[test]
    fn hash_roundtrip_and_reject() {
        let stored = derive_with_salt("s3cret", b"0123456789abcdef", 1000);
        assert!(stored.starts_with("pbkdf2-sha256$1000$"));
        assert!(verify_secret("s3cret", &stored));
        assert!(!verify_secret("s3cres", &stored));
        assert!(!verify_secret("", &stored));
        assert!(!verify_secret("s3cret", ""));
    }

    #[test]
    fn salt_makes_hash_unique() {
        let a = derive_with_salt("same", b"aaaaaaaaaaaaaaaa", 1000);
        let b = derive_with_salt("same", b"bbbbbbbbbbbbbbbb", 1000);
        assert_ne!(a, b);
        assert!(verify_secret("same", &a));
        assert!(verify_secret("same", &b));
    }

    #[test]
    fn malformed_stored_is_rejected_not_panicking() {
        for bad in [
            "plain",
            "pbkdf2-sha256$",
            "pbkdf2-sha256$x$aa$bb",
            "pbkdf2-sha256$1000$zz$bb",
            "pbkdf2-sha256$1000$aa$00",
            "md5$1$aa$bb",
        ] {
            assert!(!verify_secret("x", bad), "应拒绝: {bad}");
        }
    }

    #[test]
    fn empty_secret_stays_empty() {
        assert_eq!(hash_secret(""), "");
        assert_eq!(hash_pin(""), "");
    }
}
