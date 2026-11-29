//! store/sessions_repo.rs —— 会话 / Ingest Key 唯一写者 (v41, 2026-11-29)
//!
//! 两种会话, 同一张表:
//! - `kind = 'device'`: 某个**人**登录后的设备会话 (`user_id` 必填), 浏览器 Cookie /
//!   手机 PWA Bearer 都存它的明文, 库里只留 SHA-256 摘要, 可逐设备吊销。
//! - `kind = 'ingest'`: 制片台/Colab 推书用的 Ingest Key (`user_id` 为空) —— 它只代表
//!   "可以推书", 不代表任何人, 因此永远拿不到任何个人阅读数据。
//!
//! `scope` 保留旧术语 (admin/reader/push) 以便沿用 `server/acl.rs` 的静态表;
//! 与旧 `api_tokens` 的唯一区别是多了 `user_id`, 因此服务端可以从会话推出"我是谁",
//! 不再相信客户端传来的 userId。

use crate::infrastructure::lock::MutexExt;
use crate::store::Db;
use rusqlite::params;
use serde::Serialize;

pub const KIND_DEVICE: &str = "device";
pub const KIND_INGEST: &str = "ingest";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Session {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    pub kind: String,
    pub name: String,
    pub scope: String,
    #[serde(skip_serializing)]
    pub token_hash: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked_at: Option<i64>,
}

const COLS: &str =
    "id, user_id, kind, name, scope, token_hash, created_at, last_used_at, revoked_at";

pub struct SessionsRepo<'a> {
    db: &'a Db,
}

impl<'a> SessionsRepo<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self { db }
    }

    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Session> {
        Ok(Session {
            id: r.get(0)?,
            user_id: r.get(1)?,
            kind: r.get(2)?,
            name: r.get(3)?,
            scope: r.get(4)?,
            token_hash: r.get(5)?,
            created_at: r.get(6)?,
            last_used_at: r.get(7)?,
            revoked_at: r.get(8)?,
        })
    }

    pub fn create(&self, s: &Session) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "INSERT INTO sessions (id, user_id, kind, name, scope, token_hash,
                                   created_at, last_used_at, revoked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                s.id,
                s.user_id,
                s.kind,
                s.name,
                s.scope,
                s.token_hash,
                s.created_at,
                s.last_used_at,
                s.revoked_at
            ],
        )
        .map_err(|e| format!("写会话失败: {e}"))?;
        Ok(())
    }

    pub fn find_active_by_hash(&self, hash: &str) -> Option<Session> {
        let conn = self.db.conn.lock_or_recover();
        let sql =
            format!("SELECT {COLS} FROM sessions WHERE token_hash = ?1 AND revoked_at IS NULL");
        let s = conn.query_row(&sql, [hash], Self::row).ok();
        drop(conn);
        s
    }

    pub fn get(&self, id: &str) -> Option<Session> {
        let conn = self.db.conn.lock_or_recover();
        let sql = format!("SELECT {COLS} FROM sessions WHERE id = ?1");
        let s = conn.query_row(&sql, [id], Self::row).ok();
        drop(conn);
        s
    }

    /// 热路径节流由调用方负责 (每分钟最多写一次)。
    pub fn touch(&self, id: &str, now: i64) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE sessions SET last_used_at = ?1 WHERE id = ?2",
            params![now, id],
        )
        .map_err(|e| format!("更新会话活跃时间失败: {e}"))?;
        Ok(())
    }

    pub fn list(&self) -> Vec<Session> {
        let conn = self.db.conn.lock_or_recover();
        let sql = format!("SELECT {COLS} FROM sessions ORDER BY created_at DESC");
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

    pub fn revoke(&self, id: &str, now: i64) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE sessions SET revoked_at = ?1 WHERE id = ?2 AND revoked_at IS NULL",
            params![now, id],
        )
        .map_err(|e| format!("吊销会话失败: {e}"))?;
        Ok(())
    }

    pub fn revoke_all_for_user(&self, user_id: &str, now: i64) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE sessions SET revoked_at = ?1 WHERE user_id = ?2 AND revoked_at IS NULL",
            params![now, user_id],
        )
        .map_err(|e| format!("吊销账户会话失败: {e}"))?;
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
            std::env::temp_dir().join(format!("aidulc_sess_test_{}_{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Db::open(path.to_str().unwrap()).unwrap()
    }

    fn device(id: &str, user: &str, hash: &str) -> Session {
        Session {
            id: id.into(),
            user_id: Some(user.into()),
            kind: KIND_DEVICE.into(),
            name: "手机".into(),
            scope: "reader".into(),
            token_hash: hash.into(),
            created_at: 1,
            last_used_at: None,
            revoked_at: None,
        }
    }

    #[test]
    fn create_find_and_revoke() {
        let db = temp_db();
        let repo = SessionsRepo::new(&db);
        repo.create(&device("s1", "me", "h1")).unwrap();
        assert_eq!(
            repo.find_active_by_hash("h1").unwrap().user_id.as_deref(),
            Some("me")
        );
        repo.revoke("s1", 99).unwrap();
        assert!(repo.find_active_by_hash("h1").is_none(), "吊销后不可用");
        repo.revoke("s1", 100).unwrap(); // 幂等
        assert_eq!(
            repo.list()[0].revoked_at,
            Some(99),
            "重复吊销不覆盖首次时间"
        );
    }

    #[test]
    fn revoke_all_for_user_keeps_ingest_keys() {
        let db = temp_db();
        let repo = SessionsRepo::new(&db);
        repo.create(&device("s1", "me", "h1")).unwrap();
        repo.create(&Session {
            id: "ing".into(),
            user_id: None,
            kind: KIND_INGEST.into(),
            name: "备料台".into(),
            scope: "push".into(),
            token_hash: "h2".into(),
            created_at: 1,
            last_used_at: None,
            revoked_at: None,
        })
        .unwrap();
        repo.revoke_all_for_user("me", 9).unwrap();
        assert!(repo.find_active_by_hash("h1").is_none());
        assert!(
            repo.find_active_by_hash("h2").is_some(),
            "推书密钥不属于任何人"
        );
    }
}
