//! store/reading_sessions_repo.rs —— 离线阅读时长幂等账本唯一写者 (v41, 2026-11-29)
//!
//! 旧模型不够用的原因: `reading_state.time_spent_ms` 是**累计值**, 同步靠
//! "新总计 - 旧总计" 算增量。平板离线读 20 分钟、手机在线读 30 分钟后平板回传,
//! 要么覆盖手机进度, 要么差值为负把 20 分钟归零 (G8)。
//!
//! 新模型: 每个客户端每段连续阅读生成唯一 `session_id`, 上报
//! `(session_id, day, book_key, delta_ms)` 增量账单, `INSERT OR IGNORE` 幂等入账,
//! 多设备同时离线阅读的时长精确相加。真正的日累计写在 `reading_daily`
//! (唯一写者仍是 `reading_repo`), 由用例层按"账本新插入才累加"串联 —— 本 repo
//! 绝不直接碰 reading_daily。

use crate::infrastructure::lock::MutexExt;
use crate::store::Db;
use rusqlite::params;

pub struct ReadingSessionsRepo<'a> {
    db: &'a Db,
}

impl<'a> ReadingSessionsRepo<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self { db }
    }

    /// 入账一段阅读。返回 `true` = 本次真的新插入 (调用方据此累加到 reading_daily),
    /// `false` = 重复账单 (多端重传/重试), 必须忽略。
    ///
    /// `day` 由调用方给 (客户端本地日期), 缺省用服务端当天。
    pub fn record(
        &self,
        session_id: &str,
        user_id: &str,
        book_key: &str,
        day: i64,
        delta_ms: i64,
    ) -> Result<bool, String> {
        self.record_with_mode(session_id, user_id, book_key, day, delta_ms, "read")
    }

    /// v43: 分阅读模式记账 (read | shadow | listen)。旧客户端缺省 read,
    /// 未知取值一律收敛为 read —— 统计口径宁可按精读算, 也不静默丢时长。
    pub fn record_with_mode(
        &self,
        session_id: &str,
        user_id: &str,
        book_key: &str,
        day: i64,
        delta_ms: i64,
        mode: &str,
    ) -> Result<bool, String> {
        let mode = match mode {
            "shadow" => "shadow",
            "listen" => "listen",
            _ => "read",
        };
        if session_id.trim().is_empty() {
            return Err("session_id 不能为空 (无法幂等入账)".into());
        }
        if delta_ms <= 0 {
            return Ok(false);
        }
        let conn = self.db.conn.lock_or_recover();
        let n = conn
            .execute(
                "INSERT OR IGNORE INTO reading_sessions
                    (session_id, user_id, book_key, day, delta_ms, created_at, mode)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    session_id,
                    user_id,
                    book_key,
                    day,
                    delta_ms,
                    crate::store::now_ms_for_store(),
                    mode
                ],
            )
            .map_err(|e| format!("记阅读时长账单失败: {e}"))?;
        Ok(n > 0)
    }

    /// v43: 某用户某天按模式汇总 (read/shadow/listen, 毫秒)。
    /// 只读账本, 不碰 reading_daily (日累计的唯一写者仍是 reading_repo)。
    pub fn mode_totals_day(&self, user_id: &str, day: i64) -> (i64, i64, i64) {
        let conn = self.db.conn.lock_or_recover();
        let mut read = 0;
        let mut shadow = 0;
        let mut listen = 0;
        if let Ok(mut stmt) = conn.prepare(
            "SELECT mode, COALESCE(SUM(delta_ms), 0) FROM reading_sessions
             WHERE user_id = ?1 AND day = ?2 GROUP BY mode",
        ) {
            if let Ok(rows) = stmt.query_map(params![user_id, day], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            }) {
                for row in rows.flatten() {
                    match row.0.as_str() {
                        "shadow" => shadow += row.1,
                        "listen" => listen += row.1,
                        _ => read += row.1,
                    }
                }
            }
        }
        (read, shadow, listen)
    }

    /// 有阅读时长记录的日期 (降序), 供连续学习天数 streak 计算。
    pub fn active_days(&self, user_id: &str, limit: usize) -> Vec<i64> {
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = match conn.prepare(
            "SELECT DISTINCT day FROM reading_sessions
             WHERE user_id = ?1 AND delta_ms > 0 ORDER BY day DESC LIMIT ?2",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        stmt.query_map(params![user_id, limit as i64], |r| r.get(0))
            .map(|it| it.filter_map(|r| r.ok()).collect())
            .unwrap_or_default()
    }

    /// 某用户某书某天已入账的总毫秒 (对账/排错用)。
    pub fn total_ms(&self, user_id: &str, book_key: &str, day: i64) -> i64 {
        let conn = self.db.conn.lock_or_recover();
        conn.query_row(
            "SELECT COALESCE(SUM(delta_ms), 0) FROM reading_sessions
             WHERE user_id = ?1 AND book_key = ?2 AND day = ?3",
            params![user_id, book_key, day],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }

    /// 天级账本超过 400 天可以清掉 (reading_daily 才是长期统计的真相)。
    pub fn cleanup_older_than(&self, oldest_day: i64) -> Result<usize, String> {
        let conn = self.db.conn.lock_or_recover();
        let n = conn
            .execute(
                "DELETE FROM reading_sessions WHERE day < ?1",
                params![oldest_day],
            )
            .map_err(|e| format!("清理阅读时长账单失败: {e}"))?;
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
            std::env::temp_dir().join(format!("aidulc_rdsess_test_{}_{n}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Db::open(path.to_str().unwrap()).unwrap()
    }

    #[test]
    fn same_session_id_is_idempotent() {
        let db = temp_db();
        let repo = ReadingSessionsRepo::new(&db);
        assert!(repo.record("s1", "me", "b", 10, 1200).unwrap());
        assert!(
            !repo.record("s1", "me", "b", 10, 1200).unwrap(),
            "重传不应重复入账"
        );
        assert!(
            !repo.record("s1", "me", "b", 10, 9999).unwrap(),
            "同 id 不同数额也不重复"
        );
        assert_eq!(repo.total_ms("me", "b", 10), 1200);
    }

    #[test]
    fn two_offline_devices_add_up() {
        let db = temp_db();
        let repo = ReadingSessionsRepo::new(&db);
        repo.record("tablet-1", "me", "b", 10, 20 * 60_000).unwrap();
        repo.record("phone-1", "me", "b", 10, 30 * 60_000).unwrap();
        assert_eq!(repo.total_ms("me", "b", 10), 50 * 60_000);
    }

    #[test]
    fn ignores_non_positive_and_empty_id() {
        let db = temp_db();
        let repo = ReadingSessionsRepo::new(&db);
        assert!(!repo.record("s", "me", "b", 1, 0).unwrap());
        assert!(repo.record("", "me", "b", 1, 100).is_err());
    }
}
