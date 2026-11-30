//! store/sync_tombstones_repo.rs —— 删除墓碑唯一写者 (v41, 2026-11-29)
//!
//! 为什么需要墓碑: `vocab_repo::remove` / `highlights_repo::remove` 原本是物理 DELETE,
//! 多设备场景下离线设备根本不知道"这个词在另一台设备被删了", 联网同步既删不掉本地,
//! 还可能把旧词重新推回服务器 (诈尸)。墓碑记录"谁在第几毫秒删了什么", 服务端在
//! `/api/v1/sync` 里下发, 并拒绝早于 deleted_at 的旧离线写入。
//!
//! `entity_type`: `vocab` | `highlight`。`entity_key`:
//! - vocab: `{lang}:{lemma}` (语种内唯一, 与主键一致)
//! - highlight: 笔记 id
//!
//! 保留 90 天后由 `cleanup_older_than` 清掉 (调用方在服务启动时跑一次)。

use crate::infrastructure::lock::MutexExt;
use crate::store::Db;
use rusqlite::params;
use serde::{Deserialize, Serialize};

pub const ENTITY_VOCAB: &str = "vocab";
pub const ENTITY_HIGHLIGHT: &str = "highlight";

/// 90 天: 远超任何"离线设备多久连回来一次"的合理上限, 又不至于无限增长。
pub const RETENTION_MS: i64 = 90 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Tombstone {
    pub user_id: String,
    pub entity_type: String,
    pub entity_key: String,
    pub deleted_at: i64,
}

pub struct SyncTombstonesRepo<'a> {
    db: &'a Db,
}

impl<'a> SyncTombstonesRepo<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self { db }
    }

    /// 记一条删除 (同键只保留最新一次删除时间)。
    pub fn record(
        &self,
        user_id: &str,
        entity_type: &str,
        entity_key: &str,
        deleted_at: i64,
    ) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "INSERT INTO sync_tombstones (user_id, entity_type, entity_key, deleted_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(user_id, entity_type, entity_key) DO UPDATE SET
                deleted_at = MAX(sync_tombstones.deleted_at, excluded.deleted_at)",
            params![user_id, entity_type, entity_key, deleted_at],
        )
        .map_err(|e| format!("写删除墓碑失败: {e}"))?;
        Ok(())
    }

    /// 增量拉取: 该用户在 `since` 之后删除的条目。
    pub fn since(&self, user_id: &str, since: i64, limit: usize) -> Vec<Tombstone> {
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = conn
            .prepare(
                "SELECT user_id, entity_type, entity_key, deleted_at FROM sync_tombstones
                 WHERE user_id = ?1 AND deleted_at > ?2 ORDER BY deleted_at LIMIT ?3",
            )
            .unwrap();
        stmt.query_map(params![user_id, since, limit as i64], |r| {
            Ok(Tombstone {
                user_id: r.get(0)?,
                entity_type: r.get(1)?,
                entity_key: r.get(2)?,
                deleted_at: r.get(3)?,
            })
        })
        .unwrap()
        .filter_map(|r| r.ok())
        .collect()
    }

    /// 同 `since`，返回本页最大 `deleted_at`，供分页 cursor 使用。
    pub fn since_with_cursor(
        &self,
        user_id: &str,
        since: i64,
        limit: usize,
    ) -> (Vec<Tombstone>, i64) {
        let rows = self.since(user_id, since, limit);
        let cursor = rows.iter().map(|t| t.deleted_at).max().unwrap_or(since);
        (rows, cursor)
    }

    /// 这条实体是否在 `at_ms` 之后被删过 (旧离线写入必须被拒)。
    pub fn deleted_after(
        &self,
        user_id: &str,
        entity_type: &str,
        entity_key: &str,
        at_ms: i64,
    ) -> bool {
        let conn = self.db.conn.lock_or_recover();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_tombstones
                 WHERE user_id = ?1 AND entity_type = ?2 AND entity_key = ?3 AND deleted_at > ?4",
                params![user_id, entity_type, entity_key, at_ms],
                |r| r.get(0),
            )
            .unwrap_or(0);
        n > 0
    }

    pub fn cleanup_older_than(&self, cutoff: i64) -> Result<usize, String> {
        let conn = self.db.conn.lock_or_recover();
        let n = conn
            .execute(
                "DELETE FROM sync_tombstones WHERE deleted_at < ?1",
                params![cutoff],
            )
            .map_err(|e| format!("清理删除墓碑失败: {e}"))?;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> Db {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("aidulc_tomb_test_{}_{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Db::open(path.to_str().unwrap()).unwrap()
    }

    #[test]
    fn record_is_idempotent_and_since_filters() {
        let db = temp_db();
        let repo = SyncTombstonesRepo::new(&db);
        repo.record("me", ENTITY_VOCAB, "en:hello", 100).unwrap();
        repo.record("me", ENTITY_VOCAB, "en:hello", 50).unwrap(); // 旧时间不覆盖新的
        let all = repo.since("me", 0, 100);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].deleted_at, 100);
        assert!(repo.since("me", 100, 100).is_empty(), "since 是严格大于");
        assert_eq!(repo.since("kid", 0, 100).len(), 0, "按用户隔离");
    }

    #[test]
    fn deleted_after_rejects_stale_writes() {
        let db = temp_db();
        let repo = SyncTombstonesRepo::new(&db);
        repo.record("me", ENTITY_HIGHLIGHT, "h-1", 500).unwrap();
        assert!(
            repo.deleted_after("me", ENTITY_HIGHLIGHT, "h-1", 400),
            "墓碑晚于离线写入 → 必须拒绝"
        );
        assert!(
            !repo.deleted_after("me", ENTITY_HIGHLIGHT, "h-1", 600),
            "用户删除后又重新添加 (更新的写入) 应放行"
        );
    }

    #[test]
    fn cleanup_drops_only_expired() {
        let db = temp_db();
        let repo = SyncTombstonesRepo::new(&db);
        repo.record("me", ENTITY_VOCAB, "en:old", 100).unwrap();
        repo.record("me", ENTITY_VOCAB, "en:new", 1000).unwrap();
        assert_eq!(repo.cleanup_older_than(500).unwrap(), 1);
        let left = repo.since("me", 0, 100);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].entity_key, "en:new");
    }
}
