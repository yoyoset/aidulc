//! store/reading_repo.rs —— 阅读进度/书签/播放位置唯一写者

use crate::infrastructure::lock::MutexExt;
use crate::store::Db;
use rusqlite::params;
use serde::{Deserialize, Serialize};

/// K26 (2026-08-14, 用户拍板"带日期时间的书签"): 单条书签 = 句下标 + 创建时间(ms)。
/// 迁移 v29 前是纯 i64 数组, 没有创建时间——旧行迁移时 at 用该行 updated_at 兜底
/// (不是真实创建时间, 是"至少不是 0/未知"的最佳近似)。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BookmarkEntry {
    pub i: i64,
    #[serde(default)]
    pub at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReadingState {
    /// V1 (2026-08-09): 属于哪个 user。旧数据迁移回填 'me'。
    #[serde(default = "default_user_id")]
    pub user_id: String,
    pub book_key: String,
    pub chapter: i64,
    pub position_ms: i64,
    // UX7 #3 (2026-08-13, 迁移 v26): 按章分组 {章下标(字符串): [...]}, 和 verified 字段
    // 同一惯例。K26 (迁移 v29): 条目从纯句下标 i64 升级成 BookmarkEntry(带创建时间)。
    #[serde(default)]
    pub bookmarks: std::collections::HashMap<String, Vec<BookmarkEntry>>,
    // S5 (2026-08-08): 每章"已核对"句下标。JSON 对象 {章下标: [句下标,...]}。
    // 按章隔离(书签 Set 跨章串位 R4-1 是前车之鉴)。旧前端无此字段时反序列化容错为空对象。
    #[serde(default)]
    pub verified: std::collections::HashMap<String, Vec<i64>>,
    // M7 R18 (2026-08-08): 累计阅读时长 (播放计时, ms)。书架展示"共读多久"。
    #[serde(default)]
    pub time_spent_ms: i64,
    /// v41: 最后一次**真实翻页**的时间 (客户端时钟/服务端收到时间)。
    /// 多端冲突裁决用它: 谁最后读过, 就停在哪 (G8)。
    #[serde(default)]
    pub position_updated_at: i64,
    /// v41: 最后一次打开这本书的时间。取代 `editions.last_opened_at` (G1: 阅读行为
    /// 绝不能写书库表, 否则 A 账号点开某书会改变 B 账号的"继续阅读"顺序)。
    #[serde(default)]
    pub last_opened_at: i64,
}

fn default_user_id() -> String {
    crate::store::users_repo::DEFAULT_USER_ID.to_string()
}

pub struct ReadingRepo<'a> {
    db: &'a Db,
}

impl<'a> ReadingRepo<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self { db }
    }

    /// M7 R37: 保存 + 按日记账 —— 先算 time_spent_ms 增量, 记到当天 (reading_daily)。
    /// 前端每次落盘传累计值, 这里负责把"这次多读的部分"分账到当天, 供"今日已读 X 分钟"统计。
    pub fn save_with_daily(&self, s: &ReadingState) -> Result<(), String> {
        let old = self.get(&s.user_id, &s.book_key);
        let delta = match &old {
            Some(o) if s.time_spent_ms > o.time_spent_ms => s.time_spent_ms - o.time_spent_ms,
            _ => 0,
        };
        let mut state = s.clone();
        if state.position_updated_at == 0 {
            let moved = old
                .as_ref()
                .map(|o| o.chapter != s.chapter || o.position_ms != s.position_ms)
                .unwrap_or(true);
            if moved {
                state.position_updated_at = crate::store::now_ms_for_store();
            }
        }
        if state.last_opened_at == 0 {
            state.last_opened_at = old.as_ref().map(|o| o.last_opened_at).unwrap_or(0);
        }
        self.upsert(&state)?;
        if delta > 0 {
            let day = crate::store::now_ms_for_store() / 86_400_000;
            self.add_daily_time(&s.user_id, &s.book_key, day, delta)?;
        }
        Ok(())
    }

    /// 按日累计 (reading_daily, 幂等加法)
    pub fn add_daily_time(
        &self,
        user_id: &str,
        book_key: &str,
        day: i64,
        delta_ms: i64,
    ) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "INSERT INTO reading_daily (user_id, book_key, day, time_spent_ms) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(user_id, book_key, day) DO UPDATE SET
                time_spent_ms = reading_daily.time_spent_ms + excluded.time_spent_ms",
            params![user_id, book_key, day, delta_ms],
        )
        .map_err(|e| format!("记当日阅读失败: {e}"))?;
        Ok(())
    }

    /// 某 user 某书在 [from_day, to_day] 的每日阅读时长 (含边界), 返回 [(day, ms)] 升序
    pub fn daily_times(
        &self,
        user_id: &str,
        book_key: &str,
        from_day: i64,
        to_day: i64,
    ) -> Vec<(i64, i64)> {
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = conn
            .prepare(
                "SELECT day, time_spent_ms FROM reading_daily
                 WHERE user_id = ?1 AND book_key = ?2 AND day >= ?3 AND day <= ?4 ORDER BY day",
            )
            .unwrap();
        stmt.query_map(params![user_id, book_key, from_day, to_day], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap()
        .filter_map(|r| r.ok())
        .collect()
    }

    pub fn upsert(&self, s: &ReadingState) -> Result<(), String> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        // 位置时间戳只由真正翻页的调用方设置 (save_with_daily / merge_client_state);
        // 这里不擅自填 now, 否则"只读了 10 秒没翻页"也会被当成最新位置 (G8)。
        let prev_pos_at = self
            .get(&s.user_id, &s.book_key)
            .map(|o| o.position_updated_at)
            .unwrap_or(0);
        let pos_at = if s.position_updated_at > 0 {
            s.position_updated_at
        } else {
            prev_pos_at
        };
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "INSERT INTO reading_state (user_id, book_key, chapter, position_ms, bookmarks, verified,
                                        time_spent_ms, position_updated_at, last_opened_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(user_id, book_key) DO UPDATE SET
                chapter = excluded.chapter, position_ms = excluded.position_ms,
                bookmarks = excluded.bookmarks, verified = excluded.verified,
                time_spent_ms = excluded.time_spent_ms,
                position_updated_at = excluded.position_updated_at,
                last_opened_at = MAX(reading_state.last_opened_at, excluded.last_opened_at),
                updated_at = excluded.updated_at",
            params![
                s.user_id,
                s.book_key,
                s.chapter,
                s.position_ms,
                serde_json::to_string(&s.bookmarks).unwrap_or_else(|_| "[]".to_string()),
                serde_json::to_string(&s.verified).unwrap_or_else(|_| "{}".to_string()),
                s.time_spent_ms,
                pos_at,
                s.last_opened_at,
                now
            ],
        )
        .map_err(|e| format!("写阅读状态失败: {e}"))?;
        Ok(())
    }

    pub fn get(&self, user_id: &str, book_key: &str) -> Option<ReadingState> {
        let conn = self.db.conn.lock_or_recover();
        conn.query_row(
            "SELECT user_id, book_key, chapter, position_ms, bookmarks, verified, time_spent_ms,
                    position_updated_at, last_opened_at
             FROM reading_state WHERE user_id = ?1 AND book_key = ?2",
            params![user_id, book_key],
            |r| {
                let bm: String = r.get(4)?;
                let vf: String = r.get(5)?;
                Ok(ReadingState {
                    user_id: r.get(0)?,
                    book_key: r.get(1)?,
                    chapter: r.get(2)?,
                    position_ms: r.get(3)?,
                    bookmarks: serde_json::from_str(&bm).unwrap_or_default(),
                    verified: serde_json::from_str(&vf).unwrap_or_default(),
                    time_spent_ms: r.get(6)?,
                    position_updated_at: r.get(7)?,
                    last_opened_at: r.get(8)?,
                })
            },
        )
        .ok()
    }

    /// G1: 打开一本书 = 只更新**这个账户**的 last_opened_at, 不碰 editions 表。
    pub fn touch_opened(&self, user_id: &str, book_key: &str) -> Result<(), String> {
        let now = crate::store::now_ms_for_store();
        let mut st = self.get(user_id, book_key).unwrap_or(ReadingState {
            user_id: user_id.to_string(),
            book_key: book_key.to_string(),
            chapter: 0,
            position_ms: 0,
            bookmarks: Default::default(),
            verified: Default::default(),
            time_spent_ms: 0,
            position_updated_at: 0,
            last_opened_at: 0,
        });
        st.last_opened_at = now;
        self.upsert(&st)
    }

    /// 多端同步: 该账户自 `since` 以来变化的阅读状态。
    pub fn changed_since(&self, user_id: &str, since: i64, limit: usize) -> Vec<ReadingState> {
        self.changed_since_with_cursor(user_id, since, limit).0
    }

    /// 同 `changed_since`，额外返回本页最大 `updated_at`，供分页 cursor 使用。
    /// 查询是 `>=`，边界会重复；客户端按 updated_at 幂等合并，不会丢。
    pub fn changed_since_with_cursor(
        &self,
        user_id: &str,
        since: i64,
        limit: usize,
    ) -> (Vec<ReadingState>, i64) {
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = conn
            .prepare(
                "SELECT user_id, book_key, chapter, position_ms, bookmarks, verified, time_spent_ms,
                        position_updated_at, last_opened_at, updated_at
                 FROM reading_state WHERE user_id = ?1 AND updated_at >= ?2
                 ORDER BY updated_at LIMIT ?3",
            )
            .unwrap();
        let rows: Vec<(ReadingState, i64)> = stmt
            .query_map(params![user_id, since, limit as i64], |r| {
                let bm: String = r.get(4)?;
                let vf: String = r.get(5)?;
                Ok((
                    ReadingState {
                        user_id: r.get(0)?,
                        book_key: r.get(1)?,
                        chapter: r.get(2)?,
                        position_ms: r.get(3)?,
                        bookmarks: serde_json::from_str(&bm).unwrap_or_default(),
                        verified: serde_json::from_str(&vf).unwrap_or_default(),
                        time_spent_ms: r.get(6)?,
                        position_updated_at: r.get(7)?,
                        last_opened_at: r.get(8)?,
                    },
                    r.get(9)?,
                ))
            })
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        drop(stmt);
        drop(conn);
        let cursor = rows.iter().map(|(_, t)| *t).max().unwrap_or(since);
        (rows.into_iter().map(|(s, _)| s).collect(), cursor)
    }

    /// 多端合并 (G8): 位置按 `position_updated_at` 取最新; 书签/已核对按章做集合并集;
    /// 累计时长取较大值 (真实增量以 `reading_sessions` 账单为准, 见 sync_v2_service)。
    /// 返回合并后的状态 (客户端据此刷新本地视图)。
    pub fn merge_client_state(&self, incoming: &ReadingState) -> Result<ReadingState, String> {
        let now = crate::store::now_ms_for_store();
        let mut merged = self
            .get(&incoming.user_id, &incoming.book_key)
            .unwrap_or(ReadingState {
                user_id: incoming.user_id.clone(),
                book_key: incoming.book_key.clone(),
                chapter: 0,
                position_ms: 0,
                bookmarks: Default::default(),
                verified: Default::default(),
                time_spent_ms: 0,
                position_updated_at: 0,
                last_opened_at: 0,
            });
        let incoming_pos_at = if incoming.position_updated_at > 0 {
            incoming.position_updated_at
        } else {
            now
        };
        if incoming_pos_at >= merged.position_updated_at {
            merged.chapter = incoming.chapter;
            merged.position_ms = incoming.position_ms;
            merged.position_updated_at = incoming_pos_at;
        }
        for (chapter, items) in &incoming.bookmarks {
            let slot = merged.bookmarks.entry(chapter.clone()).or_default();
            for item in items {
                if !slot.iter().any(|x| x.i == item.i) {
                    slot.push(item.clone());
                }
            }
            slot.sort_by_key(|x| x.i);
        }
        for (chapter, items) in &incoming.verified {
            let slot = merged.verified.entry(chapter.clone()).or_default();
            for i in items {
                if !slot.contains(i) {
                    slot.push(*i);
                }
            }
            slot.sort_unstable();
        }
        merged.time_spent_ms = merged.time_spent_ms.max(incoming.time_spent_ms);
        merged.last_opened_at = merged.last_opened_at.max(incoming.last_opened_at);
        self.upsert(&merged)?;
        Ok(merged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> Db {
        let path = std::env::temp_dir().join(format!("aidulc_rd_test_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Db::open(path.to_str().unwrap()).unwrap()
    }

    #[test]
    fn upsert_get_roundtrip() {
        let db = temp_db();
        let repo = ReadingRepo::new(&db);
        let s = ReadingState {
            user_id: "me".into(),
            book_key: "alice_self".into(),
            chapter: 0,
            position_ms: 12345,
            bookmarks: std::collections::HashMap::from([(
                "0".to_string(),
                vec![
                    BookmarkEntry { i: 3, at: 1000 },
                    BookmarkEntry { i: 7, at: 2000 },
                ],
            )]),
            verified: Default::default(),
            time_spent_ms: 90000,
            position_updated_at: 0,
            last_opened_at: 0,
        };
        repo.upsert(&s).unwrap();
        assert_eq!(repo.get("me", "alice_self").unwrap(), s);
    }

    #[test]
    fn update_position() {
        let db = temp_db();
        let repo = ReadingRepo::new(&db);
        repo.upsert(&ReadingState {
            user_id: "me".into(),
            book_key: "k".into(),
            chapter: 0,
            position_ms: 100,
            bookmarks: Default::default(),
            verified: Default::default(),
            time_spent_ms: 0,
            position_updated_at: 0,
            last_opened_at: 0,
        })
        .unwrap();
        repo.upsert(&ReadingState {
            user_id: "me".into(),
            book_key: "k".into(),
            chapter: 1,
            position_ms: 500,
            bookmarks: std::collections::HashMap::from([(
                "1".to_string(),
                vec![BookmarkEntry { i: 1, at: 500 }],
            )]),
            verified: Default::default(),
            time_spent_ms: 60000,
            position_updated_at: 0,
            last_opened_at: 0,
        })
        .unwrap();
        let got = repo.get("me", "k").unwrap();
        assert_eq!(got.chapter, 1);
        assert_eq!(got.position_ms, 500);
        assert_eq!(
            got.bookmarks.get("1"),
            Some(&vec![BookmarkEntry { i: 1, at: 500 }]),
            "按章存, 第 1 章书签(带创建时间)应可读回"
        );
        assert_eq!(got.time_spent_ms, 60000, "阅读时长应持久化");
    }

    #[test]
    fn user_isolation_same_book() {
        // V1 (2026-08-09): 同一本书不同 user 进度互不覆盖 (迁移 v20 重建复合主键)
        let db = temp_db();
        let repo = ReadingRepo::new(&db);
        repo.upsert(&ReadingState {
            user_id: "me".into(),
            book_key: "b".into(),
            chapter: 0,
            position_ms: 100,
            bookmarks: Default::default(),
            verified: Default::default(),
            time_spent_ms: 0,
            position_updated_at: 0,
            last_opened_at: 0,
        })
        .unwrap();
        repo.upsert(&ReadingState {
            user_id: "u-kid".into(),
            book_key: "b".into(),
            chapter: 2,
            position_ms: 500,
            bookmarks: std::collections::HashMap::from([(
                "2".to_string(),
                vec![BookmarkEntry { i: 9, at: 300 }],
            )]),
            verified: Default::default(),
            time_spent_ms: 0,
            position_updated_at: 0,
            last_opened_at: 0,
        })
        .unwrap();
        assert_eq!(repo.get("me", "b").unwrap().position_ms, 100);
        assert_eq!(repo.get("u-kid", "b").unwrap().chapter, 2);
        assert_eq!(
            repo.get("u-kid", "b").unwrap().bookmarks.get("2"),
            Some(&vec![BookmarkEntry { i: 9, at: 300 }])
        );
    }

    #[test]
    fn verified_roundtrip_per_chapter() {
        let db = temp_db();
        let repo = ReadingRepo::new(&db);
        let mut verified = std::collections::HashMap::new();
        verified.insert("0".to_string(), vec![2, 5, 9]);
        verified.insert("3".to_string(), vec![0]);
        repo.upsert(&ReadingState {
            user_id: "me".into(),
            book_key: "b".into(),
            chapter: 3,
            position_ms: 0,
            bookmarks: Default::default(),
            verified,
            time_spent_ms: 0,
            position_updated_at: 0,
            last_opened_at: 0,
        })
        .unwrap();
        let got = repo.get("me", "b").unwrap().verified;
        assert_eq!(got.get("0").unwrap(), &vec![2, 5, 9]);
        assert_eq!(got.get("3").unwrap(), &vec![0]);
    }

    #[test]
    fn save_with_daily_records_delta_only() {
        // M7 R37: 累计值 100 → 150 只记 50 到当天; 无增量不记
        let db = temp_db();
        let repo = ReadingRepo::new(&db);
        let today = crate::store::now_ms_for_store() / 86_400_000;
        repo.save_with_daily(&ReadingState {
            user_id: "me".into(),
            book_key: "b".into(),
            chapter: 0,
            position_ms: 0,
            bookmarks: Default::default(),
            verified: Default::default(),
            time_spent_ms: 100,
            position_updated_at: 0,
            last_opened_at: 0,
        })
        .unwrap();
        repo.save_with_daily(&ReadingState {
            user_id: "me".into(),
            book_key: "b".into(),
            chapter: 0,
            position_ms: 0,
            bookmarks: Default::default(),
            verified: Default::default(),
            time_spent_ms: 150,
            position_updated_at: 0,
            last_opened_at: 0,
        })
        .unwrap();
        // 同值再存 → 不增
        repo.save_with_daily(&ReadingState {
            user_id: "me".into(),
            book_key: "b".into(),
            chapter: 0,
            position_ms: 0,
            bookmarks: Default::default(),
            verified: Default::default(),
            time_spent_ms: 150,
            position_updated_at: 0,
            last_opened_at: 0,
        })
        .unwrap();
        let daily = repo.daily_times("me", "b", today, today);
        assert_eq!(daily.len(), 1);
        assert_eq!(daily[0].1, 50, "只应记增量 50, 重复存不累计");
    }

    #[test]
    fn daily_time_isolated_by_user() {
        // V1 (2026-08-09): 同一本书不同 user 的每日时长互不累计
        let db = temp_db();
        let repo = ReadingRepo::new(&db);
        let today = crate::store::now_ms_for_store() / 86_400_000;
        repo.add_daily_time("me", "b", today, 1000).unwrap();
        repo.add_daily_time("u-kid", "b", today, 3000).unwrap();
        assert_eq!(repo.daily_times("me", "b", today, today)[0].1, 1000);
        assert_eq!(repo.daily_times("u-kid", "b", today, today)[0].1, 3000);
    }
}
