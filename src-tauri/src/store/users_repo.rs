//! store/users_repo.rs —— users 唯一写者
//!
//! user = "谁" (身份), profile = "用什么讲解策略" —— 两套表互不替代 (设计裁决冲突 4)。
//!
//! v41 (2026-11-29, Aidulc 2.0) 起 users 是**真实账户表**: 登录名 / 口令摘要 / 角色 /
//! 语言与书库可见标签。存量 'me' 原地升级成首个管理员, 历史数据零搬移。
//! 本 repo 只管 users 表本身; 数据表的 user_id 列由各自 repo 读写。

use crate::infrastructure::lock::MutexExt;
use crate::store::Db;
use rusqlite::params;
use serde::{Deserialize, Serialize};

/// 默认 user id (迁移回填 + 未配置时的兜底)。历史上所有数据都归在 'me' 名下,
/// v41 把它原地升级为管理员账户 (登录名 admin), 不搬家。
pub const DEFAULT_USER_ID: &str = "me";

pub const ROLE_ADMIN: &str = "admin";
pub const ROLE_USER: &str = "user";

/// 免 PIN 开关的默认值: 需管理员显式给幼儿号打开。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct User {
    pub id: String,
    /// 登录名 (唯一, 大小写不敏感)。存量 'me' 回填成 'admin'。
    #[serde(default)]
    pub username: String,
    /// 界面显示昵称。
    pub name: String,
    /// 'admin' (可进 #/dashboard) | 'user' (仅纯净 Client)。
    #[serde(default = "default_role")]
    pub role: String,
    /// 该账户学习的源语言列表, 默认 ["en"]。
    #[serde(default = "default_languages")]
    pub languages: Vec<String>,
    /// 释义/翻译母语。
    #[serde(default = "default_target_lang")]
    pub target_lang: String,
    /// 书库可见标签白名单; 空 = 该语种全部可见。
    #[serde(default)]
    pub allowed_tags: Vec<String>,
    /// 内网幼儿号"点头像免输 PIN"。
    #[serde(default)]
    pub pin_less: bool,
    /// 口令/PIN 摘要 (`domain::auth_hash` 格式)。**永不下发前端**。
    #[serde(default, skip_serializing)]
    pub password_hash: String,
    pub created_at: i64,
    pub updated_at: i64,
}

fn default_role() -> String {
    ROLE_USER.to_string()
}

fn default_languages() -> Vec<String> {
    vec!["en".to_string()]
}

fn default_target_lang() -> String {
    "zh-CN".to_string()
}

fn json_array(s: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(s).unwrap_or_default()
}

fn json_or(s: &serde_json::Value, key: &str, default: &str) -> String {
    s.get(key)
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| default.to_string())
}

pub struct UsersRepo<'a> {
    db: &'a Db,
}

const COLS: &str = "id, username, name, role, languages, target_lang, allowed_tags, pin_less, password_hash, created_at, updated_at";

impl<'a> UsersRepo<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self { db }
    }

    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<User> {
        let languages: String = r.get(4)?;
        let allowed_tags: String = r.get(6)?;
        let pin_less: i64 = r.get(7)?;
        Ok(User {
            id: r.get(0)?,
            username: r.get(1)?,
            name: r.get(2)?,
            role: r.get(3)?,
            languages: json_array(&languages),
            target_lang: r.get(5)?,
            allowed_tags: json_array(&allowed_tags),
            pin_less: pin_less != 0,
            password_hash: r.get(8)?,
            created_at: r.get(9)?,
            updated_at: r.get(10)?,
        })
    }

    pub fn list(&self) -> Vec<User> {
        let conn = self.db.conn.lock_or_recover();
        let sql = format!("SELECT {COLS} FROM users ORDER BY created_at");
        let mut stmt = conn.prepare(&sql).unwrap();
        let rows = stmt
            .query_map([], Self::row)
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        drop(stmt);
        drop(conn);
        rows
    }

    pub fn get(&self, id: &str) -> Option<User> {
        let conn = self.db.conn.lock_or_recover();
        let sql = format!("SELECT {COLS} FROM users WHERE id = ?1");
        let u = conn.query_row(&sql, [id], Self::row).ok();
        drop(conn);
        u
    }

    /// 登录名查找 (大小写不敏感)。空登录名永远查不到。
    pub fn find_by_username(&self, username: &str) -> Option<User> {
        if username.trim().is_empty() {
            return None;
        }
        let conn = self.db.conn.lock_or_recover();
        let sql = format!("SELECT {COLS} FROM users WHERE username = ?1 COLLATE NOCASE");
        let u = conn.query_row(&sql, [username.trim()], Self::row).ok();
        drop(conn);
        u
    }

    /// 供 Jellyfin 式选人登录页: 只给头像/昵称/是否免 PIN, 不含任何口令材料。
    pub fn public_list(&self) -> Vec<serde_json::Value> {
        self.list()
            .into_iter()
            .map(|u| {
                serde_json::json!({
                    "id": u.id,
                    "username": u.username,
                    "name": u.name,
                    "role": u.role,
                    "pin_less": u.pin_less && !u.password_hash.is_empty(),
                    "languages": u.languages,
                })
            })
            .collect()
    }

    pub fn count_admins(&self) -> i64 {
        let conn = self.db.conn.lock_or_recover();
        let n = conn
            .query_row("SELECT COUNT(*) FROM users WHERE role = 'admin'", [], |r| {
                r.get(0)
            })
            .unwrap_or(0);
        drop(conn);
        n
    }

    /// 服务器是否已完成初始化 (存在管理员且已设口令)。
    pub fn initialized(&self) -> bool {
        let conn = self.db.conn.lock_or_recover();
        let n = conn
            .query_row(
                "SELECT COUNT(*) FROM users WHERE role = 'admin' AND password_hash <> ''",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        drop(conn);
        n > 0
    }

    pub fn first_admin(&self) -> Option<User> {
        let conn = self.db.conn.lock_or_recover();
        let sql =
            format!("SELECT {COLS} FROM users WHERE role = 'admin' ORDER BY created_at LIMIT 1");
        let u = conn.query_row(&sql, [], Self::row).ok();
        drop(conn);
        u
    }

    /// 全量写入 (口令字段非空才覆盖, 避免改昵称时把口令抹掉)。
    pub fn upsert(&self, u: &User) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "INSERT INTO users
                (id, username, name, role, languages, target_lang, allowed_tags, pin_less,
                 password_hash, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
                username = excluded.username,
                name = excluded.name,
                role = excluded.role,
                languages = excluded.languages,
                target_lang = excluded.target_lang,
                allowed_tags = excluded.allowed_tags,
                pin_less = excluded.pin_less,
                password_hash = CASE WHEN excluded.password_hash <> ''
                                     THEN excluded.password_hash ELSE users.password_hash END,
                updated_at = excluded.updated_at",
            params![
                u.id,
                u.username,
                u.name,
                u.role,
                serde_json::to_string(&u.languages).unwrap_or_else(|_| "[\"en\"]".into()),
                u.target_lang,
                serde_json::to_string(&u.allowed_tags).unwrap_or_else(|_| "[]".into()),
                u.pin_less as i64,
                u.password_hash,
                u.created_at,
                u.updated_at
            ],
        )
        .map_err(|e| format!("写 users 失败: {e}"))?;
        drop(conn);
        Ok(())
    }

    pub fn set_password(&self, id: &str, password_hash: &str) -> Result<(), String> {
        if password_hash.is_empty() {
            return Err("口令摘要不能为空".into());
        }
        let now = crate::store::now_ms_for_store();
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE users SET password_hash = ?1, updated_at = ?2 WHERE id = ?3",
            params![password_hash, now, id],
        )
        .map_err(|e| format!("改口令失败: {e}"))?;
        drop(conn);
        Ok(())
    }

    /// 管理员重置口令时同时解除"免 PIN" (否则重置完仍然一点就进)。
    pub fn reset_password(&self, id: &str, password_hash: &str) -> Result<(), String> {
        self.set_password(id, password_hash)?;
        self.set_pin_less(id, false)
    }

    pub fn set_pin_less(&self, id: &str, pin_less: bool) -> Result<(), String> {
        let now = crate::store::now_ms_for_store();
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE users SET pin_less = ?1, updated_at = ?2 WHERE id = ?3",
            params![pin_less as i64, now, id],
        )
        .map_err(|e| format!("改免 PIN 开关失败: {e}"))?;
        drop(conn);
        Ok(())
    }

    /// 新建成员时用的默认空账户 (由调用方补齐 name/username)。
    /// 显式写出来是为了让"新账户默认是普通用户、只有一门英语"这个决定只有一处。
    pub fn new_member(id: &str, username: &str, name: &str, now: i64) -> User {
        User {
            id: id.to_string(),
            username: username.to_string(),
            name: name.to_string(),
            role: ROLE_USER.to_string(),
            languages: default_languages(),
            target_lang: default_target_lang(),
            allowed_tags: Vec::new(),
            pin_less: false,
            password_hash: String::new(),
            created_at: now,
            updated_at: now,
        }
    }

    /// 从请求体拼一个账户 (服务端管理接口用)。JSON 里没有的字段按新成员默认值。
    pub fn from_json_value(id: &str, v: &serde_json::Value, now: i64) -> User {
        let mut u = Self::new_member(
            id,
            &json_or(v, "username", ""),
            &json_or(v, "name", ""),
            now,
        );
        let role = json_or(v, "role", ROLE_USER);
        if role == ROLE_ADMIN || role == ROLE_USER {
            u.role = role;
        }
        if let Some(langs) = v.get("languages").and_then(|x| x.as_array()) {
            let list: Vec<String> = langs
                .iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if !list.is_empty() {
                u.languages = list;
            }
        }
        if let Some(t) = v.get("target_lang").and_then(|x| x.as_str()) {
            if !t.trim().is_empty() {
                u.target_lang = t.trim().to_string();
            }
        }
        if let Some(tags) = v.get("allowed_tags").and_then(|x| x.as_array()) {
            u.allowed_tags = tags
                .iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        if let Some(p) = v.get("pin_less").and_then(|x| x.as_bool()) {
            u.pin_less = p;
        }
        u
    }

    // users_delete 命令接线 (2026-08-14): 只在 users_service::delete_if_empty
    // 确认该 user 名下 7 张数据表都无行后才调用; 本方法不做任何业务校验。
    // 会话吊销是调用方的事 (SessionsRepo::revoke_all_for_user) —— 本 repo 只写 users 表。
    pub fn delete(&self, id: &str) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute("DELETE FROM users WHERE id = ?1", params![id])
            .map_err(|e| format!("删 users 失败: {e}"))?;
        drop(conn);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> Db {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("aidulc_usr_test_{}_{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Db::open(path.to_str().unwrap()).unwrap()
    }

    #[test]
    fn default_user_seeded_as_admin_account() {
        let db = temp_db();
        let repo = UsersRepo::new(&db);
        let users = repo.list();
        let me = users
            .iter()
            .find(|u| u.id == DEFAULT_USER_ID)
            .expect("迁移 v20 应 seed 默认用户 me");
        assert_eq!(me.username, "admin", "v41 存量 me 应回填成 admin");
        assert_eq!(me.role, ROLE_ADMIN);
        assert_eq!(me.languages, vec!["en".to_string()]);
        assert!(!repo.initialized(), "尚未设口令时服务器未初始化");
    }

    #[test]
    fn create_and_list_second_user() {
        let db = temp_db();
        let repo = UsersRepo::new(&db);
        let now = crate::store::now_ms_for_store();
        let mut kid = UsersRepo::new_member("u-kid", "kid", "孩子", now);
        kid.password_hash = crate::domain::auth_hash::hash_secret("1234");
        repo.upsert(&kid).unwrap();
        let ids: Vec<String> = repo.list().iter().map(|u| u.id.clone()).collect();
        assert!(ids.contains(&"u-kid".to_string()));
        assert_eq!(repo.find_by_username("KID").unwrap().id, "u-kid");
        assert_eq!(repo.find_by_username("nobody"), None);
        assert_eq!(repo.count_admins(), 1);
    }

    #[test]
    fn rename_keeps_password_and_created_at() {
        let db = temp_db();
        let repo = UsersRepo::new(&db);
        let mut me = repo.get(DEFAULT_USER_ID).unwrap();
        me.password_hash = crate::domain::auth_hash::hash_secret("pw");
        repo.upsert(&me).unwrap();
        assert!(repo.initialized());

        let mut renamed = repo.get(DEFAULT_USER_ID).unwrap();
        renamed.name = "爸爸".into();
        renamed.password_hash = String::new(); // 改名时前端不会带回摘要
        renamed.updated_at = crate::store::now_ms_for_store();
        repo.upsert(&renamed).unwrap();

        let got = repo.get(DEFAULT_USER_ID).unwrap();
        assert_eq!(got.name, "爸爸");
        assert_eq!(got.created_at, me.created_at, "created_at 不应被改名动");
        assert!(
            crate::domain::auth_hash::verify_secret("pw", &got.password_hash),
            "改名不能抹掉口令摘要"
        );
    }

    #[test]
    fn public_list_never_leaks_hash() {
        let db = temp_db();
        let repo = UsersRepo::new(&db);
        let mut me = repo.get(DEFAULT_USER_ID).unwrap();
        me.password_hash = crate::domain::auth_hash::hash_secret("secret");
        repo.upsert(&me).unwrap();
        let text = serde_json::to_string(&repo.public_list()).unwrap();
        assert!(!text.contains("pbkdf2"), "公开成员列表不能带口令摘要");
    }
}
