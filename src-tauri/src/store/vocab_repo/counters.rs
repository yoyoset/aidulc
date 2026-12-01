//! vocab_repo/counters.rs —— v43 点击/听读汇总列 (vocab 表仍只有 vocab_repo 一个写者)
//!
//! 拆出来的原因只是文件规模: 这四个方法与 v43 的新列一一对应, 与 SRS/内容写入
//! 无关; 父模块已经接近 600 行门禁上限。
//! 存储所有权不变 —— 这里是同一个 impl VocabRepo, 没有第二张表的写者。
//!
//! 事件账本 (word_events) 是事实源, 这里的数值是物化汇总; recount 系列路径按账本重算,
//! 不再依赖 +1 累加 (跨 repo 无法共用事务, 见 memory/v2_1.md 第 3 节)。

use crate::domain::vocab::VocabEntry;
use crate::infrastructure::lock::MutexExt;
use rusqlite::params;

use super::VocabRepo;

/// 加入词库时要从事件账本带回 vocab 的一组汇总值。
/// 用结构体而不是 6 个参数: 这些值总是一起出现, 顺序错了编译器也不会提醒
/// (曾经 `play_count`/`last_clicked_at` 都是 i64, 传反了只会静默写错数据)。
#[derive(Debug, Clone, Copy, Default)]
pub struct CounterSnapshot {
    pub click_count: i64,
    pub play_count: i64,
    pub last_clicked_at: i64,
    pub added_day: i64,
}

impl<'a> VocabRepo<'a> {
    /// v43: 列表面的点击/听读汇总 —— 由 `word_events` 事件账本物化而来。
    /// 事件表是事实源, 这四个值只服务列表毫秒级读取 (docs/03 §3.1)。
    pub fn bump_counters(
        &self,
        user_id: &str,
        profile_id: &str,
        lemma: &str,
        event_type: &str,
        at: i64,
    ) -> Result<(), String> {
        use crate::store::word_events_repo as wev;
        let bump_click = event_type == wev::EVENT_LOOKUP || event_type == wev::EVENT_REVIEW_AGAIN;
        let bump_play = event_type == wev::EVENT_AUDIO_PLAY || event_type == wev::EVENT_SHADOW_READ;
        // review_hard/good/easy 只更新"最近活动时间", 不计点击/听读 —— 两个自增位都是 0。
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE vocab SET
                click_count = click_count + ?1,
                play_count = play_count + ?2,
                last_clicked_at = ?3
             WHERE user_id = ?4 AND profile_id = ?5 AND lang = ?6 AND lemma = ?7",
            params![
                if bump_click { 1 } else { 0 },
                if bump_play { 1 } else { 0 },
                at,
                user_id,
                profile_id,
                self.lang,
                lemma.trim().to_lowercase()
            ],
        )
        .map_err(|e| format!("更新词汇点击汇总失败: {e}"))?;
        Ok(())
    }

    /// 手动加入词库时回填历史点击次数 (docs/03 §3.2: 3 次晋升后入库不丢频次)。
    pub fn backfill_counters(
        &self,
        user_id: &str,
        profile_id: &str,
        lemma: &str,
        snapshot: &CounterSnapshot,
    ) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE vocab SET click_count = ?1, play_count = ?2, last_clicked_at = ?3,
                added_day = CASE WHEN added_day = 0 THEN ?4 ELSE added_day END
             WHERE user_id = ?5 AND profile_id = ?6 AND lang = ?7 AND lemma = ?8",
            params![
                snapshot.click_count.max(0),
                snapshot.play_count.max(0),
                snapshot.last_clicked_at.max(0),
                snapshot.added_day,
                user_id,
                profile_id,
                self.lang,
                lemma.trim().to_lowercase()
            ],
        )
        .map_err(|e| format!("回填词汇点击汇总失败: {e}"))?;
        Ok(())
    }

    /// v43: 按事件账本**重算**汇总列 (自愈)。比 +1 更耐故障: 事件插入与计数递增
    /// 不在同一事务里时 (两 repo 各自锁 db.conn, 跨 repo 事务会死锁), 重算保证
    /// 计数永远等于事实源, 不会漂移。代价是一次带索引的 COUNT, 只在写事件时发生。
    pub fn recount_counters(
        &self,
        user_id: &str,
        profile_id: &str,
        lemma: &str,
    ) -> Result<(), String> {
        let lemma = lemma.trim().to_lowercase();
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE vocab SET
                click_count = (SELECT COUNT(*) FROM word_events
                               WHERE user_id = ?1 AND lang = ?3 AND lemma = ?4
                                 AND event_type IN ('lookup','review_again')),
                play_count = (SELECT COUNT(*) FROM word_events
                              WHERE user_id = ?1 AND lang = ?3 AND lemma = ?4
                                AND event_type IN ('audio_play','shadow_read')),
                last_clicked_at = (SELECT COALESCE(MAX(created_at), 0) FROM word_events
                                   WHERE user_id = ?1 AND lang = ?3 AND lemma = ?4)
             WHERE user_id = ?1 AND profile_id = ?2 AND lang = ?3 AND lemma = ?4",
            params![user_id, profile_id, self.lang, lemma],
        )
        .map_err(|e| format!("重算词汇点击汇总失败: {e}"))?;
        Ok(())
    }

    /// v43: 词库列表需要的行 (payload + 四个汇总列), 一次查询取齐。
    pub fn word_rows(&self, user_id: &str, profile_id: &str) -> Vec<WordRow> {
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = match conn.prepare(
            "SELECT payload, click_count, play_count, last_clicked_at, added_day
             FROM vocab WHERE user_id = ?1 AND profile_id = ?2 AND lang = ?3
             ORDER BY added_at DESC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let rows = stmt
            .query_map(params![user_id, profile_id, self.lang], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })
            .map(|it| it.filter_map(|r| r.ok()).collect::<Vec<_>>())
            .unwrap_or_default();
        rows.into_iter()
            .filter_map(|(payload, click, play, last, day)| {
                serde_json::from_str::<VocabEntry>(&payload)
                    .ok()
                    .map(|entry| WordRow {
                        entry,
                        click_count: click,
                        play_count: play,
                        last_clicked_at: last,
                        added_day: day,
                    })
            })
            .collect()
    }
}

/// 词库列表行: canonical payload + v43 物化汇总列。
#[derive(Debug, Clone)]
pub struct WordRow {
    pub entry: VocabEntry,
    pub click_count: i64,
    pub play_count: i64,
    pub last_clicked_at: i64,
    pub added_day: i64,
}
