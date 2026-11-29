//! store/api_tokens_repo.rs —— 设备令牌表唯一写者 (Rev.2 §四, 2026-11-29)
//!
//! 只存令牌的 SHA-256 摘要; 明文只在签发给设备的那一刻存在于响应里, 之后谁也取不回 —
//! 这样即使数据库被复制, 也拿不到能直接用的凭据。作用域含义见 `server/acl.rs`。

use crate::infrastructure::lock::MutexExt;
use crate::store::Db;
use rusqlite::params;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ApiToken {
    pub id: String,
    pub name: String,
    pub scope: String,
    pub token_hash: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked_at: Option<i64>,
}

/// 列表展示用的形状 —— **不含 token_hash** (摘要也没必要下发)。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ApiTokenInfo {
    pub id: String,
    pub name: String,
    pub scope: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub revoked_at: Option<i64>,
}

impl From<&ApiToken> for ApiTokenInfo {
    fn from(t: &ApiToken) -> Self {
        Self {
            id: t.id.clone(),
            name: t.name.clone(),
            scope: t.scope.clone(),
            created_at: t.created_at,
            last_used_at: t.last_used_at,
            revoked_at: t.revoked_at,
        }
    }
}

pub struct ApiTokensRepo<'a> {
    db: &'a Db,
}

impl<'a> ApiTokensRepo<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self { db }
    }

    const COLS: &'static str = "id, name, scope, token_hash, created_at, last_used_at, revoked_at";

    fn row(r: &rusqlite::Row) -> rusqlite::Result<ApiToken> {
        Ok(ApiToken {
            id: r.get(0)?,
            name: r.get(1)?,
            scope: r.get(2)?,
            token_hash: r.get(3)?,
            created_at: r.get(4)?,
            last_used_at: r.get(5)?,
            revoked_at: r.get(6)?,
        })
    }

    pub fn create(&self, t: &ApiToken) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "INSERT INTO api_tokens (id,name,scope,token_hash,created_at,last_used_at,revoked_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                t.id,
                t.name,
                t.scope,
                t.token_hash,
                t.created_at,
                t.last_used_at,
                t.revoked_at
            ],
        )
        .map_err(|e| format!("保存设备令牌失败: {e}"))?;
        Ok(())
    }

    /// 鉴权热路径: 按摘要找**未吊销**的令牌。
    pub fn find_active_by_hash(&self, hash: &str) -> Option<ApiToken> {
        let conn = self.db.conn.lock_or_recover();
        conn.query_row(
            &format!(
                "SELECT {} FROM api_tokens WHERE token_hash=?1 AND revoked_at IS NULL",
                Self::COLS
            ),
            params![hash],
            Self::row,
        )
        .ok()
    }

    /// 最近使用时间 —— 每个请求一次 UPDATE 太吵, 由调用方按分钟节流。
    pub fn touch(&self, id: &str, now: i64) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE api_tokens SET last_used_at=?2 WHERE id=?1",
            params![id, now],
        )
        .map_err(|e| format!("更新令牌使用时间失败: {e}"))?;
        Ok(())
    }

    pub fn list(&self) -> Vec<ApiTokenInfo> {
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = match conn.prepare(&format!(
            "SELECT {} FROM api_tokens ORDER BY created_at DESC",
            Self::COLS
        )) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        stmt.query_map([], Self::row)
            .map(|rows| {
                rows.filter_map(|r| r.ok())
                    .map(|t| ApiTokenInfo::from(&t))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 吊销 (幂等): 已吊销/不存在都不报错 —— 管理页点两次不应该报错。
    pub fn revoke(&self, id: &str, now: i64) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE api_tokens SET revoked_at=?2 WHERE id=?1 AND revoked_at IS NULL",
            params![id, now],
        )
        .map_err(|e| format!("吊销令牌失败: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(name: &str) -> Db {
        let path =
            std::env::temp_dir().join(format!("aidulc_tokens_{name}_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Db::open(path.to_str().unwrap()).unwrap()
    }

    fn sample(id: &str, hash: &str) -> ApiToken {
        ApiToken {
            id: id.into(),
            name: "手机".into(),
            scope: "reader".into(),
            token_hash: hash.into(),
            created_at: 100,
            last_used_at: None,
            revoked_at: None,
        }
    }

    #[test]
    fn create_find_touch_revoke() {
        let db = temp_db("crud");
        let repo = ApiTokensRepo::new(&db);
        repo.create(&sample("t1", "hash1")).unwrap();
        let found = repo.find_active_by_hash("hash1").expect("应能按摘要找到");
        assert_eq!(found.scope, "reader");
        assert!(found.last_used_at.is_none());
        repo.touch("t1", 999).unwrap();
        assert_eq!(
            repo.find_active_by_hash("hash1").unwrap().last_used_at,
            Some(999)
        );
        repo.revoke("t1", 1000).unwrap();
        assert!(
            repo.find_active_by_hash("hash1").is_none(),
            "吊销后必须查不到"
        );
        repo.revoke("t1", 1001).unwrap(); // 幂等
        repo.revoke("missing", 1001).unwrap(); // 不存在也不报错
        let list = repo.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].revoked_at, Some(1000));
    }

    #[test]
    fn hash_is_unique() {
        let db = temp_db("uniq");
        let repo = ApiTokensRepo::new(&db);
        repo.create(&sample("a", "same")).unwrap();
        assert!(repo.create(&sample("b", "same")).is_err());
    }

    #[test]
    fn list_never_exposes_hash() {
        let db = temp_db("list");
        let repo = ApiTokensRepo::new(&db);
        repo.create(&sample("a", "secret-hash")).unwrap();
        let json = serde_json::to_string(&repo.list()).unwrap();
        assert!(!json.contains("secret-hash"));
    }
}
