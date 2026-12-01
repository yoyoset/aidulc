//! application/sync_v2_service.rs —— 多设备「拉取 → 离线使用 → 回传」合并编排 (v41, v43 加 word_events)
//!
//! 这里只做**跨表编排**与冲突裁决, 每张表仍由自己的 repo 写:
//! - 阅读位置 → ReadingRepo::merge_client_state (字段级: 位置按时间戳/书签并集)
//! - 阅读时长 → ReadingSessionsRepo 幂等账本 (按 mode 分账) + ReadingRepo::add_daily_time
//! - 生词 SRS → VocabRepo::upsert_sync (updated_at LWW, 同毫秒取 reviews 大者)
//! - 语料笔记 → HighlightsRepo::upsert (updated_at LWW)
//! - 删除墓碑 → SyncTombstonesRepo (并拒绝早于墓碑的旧离线写入)
//! - 词事件 → `word_events.rs` (30 天窗口 / event_id 幂等 / lemma 归一, 规则与上面几项不同)
//!
//! 为什么不能复用 desktop 的 `sync_service`: 那套是"以整个 .aidu-data 包推拉"的
//! 单用户模型, 会整行覆盖阅读状态 (G8) 且没有墓碑 (G9), 多设备必然丢数据。

mod merge;
#[cfg(test)]
mod tests;
mod word_events;

use serde_json::{json, Value};

use merge::{
    merge_highlight, merge_vocab, push_highlight_deletes, push_reading, push_sessions,
    push_vocab_deletes, run_items, BatchReport,
};

use crate::store::highlights_repo::HighlightsRepo;
use crate::store::reading_repo::ReadingRepo;
use crate::store::sync_tombstones_repo::SyncTombstonesRepo;
use crate::store::vocab_repo::VocabRepo;
use crate::store::word_events_repo::WordEventsRepo;
use crate::store::Db;

pub const PULL_LIMIT: usize = 2000;

/// 分实体游标。旧客户端仍可只传一个 `since`，五个字段都取同一个值。
#[derive(Debug, Clone, Copy)]
pub struct SyncCursors {
    pub reading: i64,
    pub vocab: i64,
    pub events: i64,
    pub highlights: i64,
    pub tombstones: i64,
}

impl SyncCursors {
    pub fn from_since(since: i64) -> Self {
        Self {
            reading: since,
            vocab: since,
            events: since,
            highlights: since,
            tombstones: since,
        }
    }

    pub fn legacy_since(&self) -> i64 {
        let all = [
            self.reading,
            self.vocab,
            self.events,
            self.highlights,
            self.tombstones,
        ];
        all.into_iter().min().unwrap_or(0)
    }
}

/// 增量拉取: 返回服务端自 `since` 以来该账户的所有变化 + 删除墓碑。
/// 保留旧签名给测试/旧调用方；新 HTTP 入口按实体游标调用 `pull_page`。
pub fn pull(db: &Db, user_id: &str, since: i64) -> Value {
    pull_page(db, user_id, &SyncCursors::from_since(since))
}

/// 按实体游标分页拉取。每实体最多 `PULL_LIMIT` 条；任一实体截断时
/// `has_more=true`，客户端不得推进该实体 cursor。
pub fn pull_page(db: &Db, user_id: &str, cursors: &SyncCursors) -> Value {
    let snapshot = crate::store::now_ms_for_store();
    // B2: 事件下限取 max(客户端游标, 30 天前), 游标再旧也不把更早的事件带出去。
    let events_since = word_events::events_since(cursors.events, snapshot);
    let (reading, reading_cursor) =
        ReadingRepo::new(db).changed_since_with_cursor(user_id, cursors.reading, PULL_LIMIT);
    let (vocab, vocab_cursor) =
        VocabRepo::new(db).changed_since_with_cursor(user_id, cursors.vocab, PULL_LIMIT);
    let (events, events_cursor) =
        WordEventsRepo::new(db).changed_since_with_cursor(user_id, events_since, PULL_LIMIT);
    let (highlights, highlights_cursor) =
        HighlightsRepo::new(db).changed_since_with_cursor(user_id, cursors.highlights, PULL_LIMIT);
    let (tombstones, tombstones_cursor) =
        SyncTombstonesRepo::new(db).since_with_cursor(user_id, cursors.tombstones, PULL_LIMIT);

    let full = |n: usize| n >= PULL_LIMIT;
    let has_more = full(reading.len())
        || full(vocab.len())
        || full(events.len())
        || full(highlights.len())
        || full(tombstones.len());
    // 旧客户端只看 server_time。截断时返回旧 since，强制它重拉同一页；
    // 新客户端看 entity_cursors，按实体推进。
    let server_time = if has_more {
        cursors.legacy_since()
    } else {
        snapshot
    };
    json!({
        "server_time": server_time,
        "since": cursors.legacy_since(),
        "next_since": server_time,
        "has_more": has_more,
        "entity_cursors": {
            "reading": reading_cursor,
            "vocab": vocab_cursor,
            "events": events_cursor,
            "highlights": highlights_cursor,
            "tombstones": tombstones_cursor,
        },
        "reading": reading,
        "vocab": vocab,
        "word_events": events,
        "highlights": highlights,
        "tombstones": tombstones,
        "counts": {
            "reading": reading.len(),
            "vocab": vocab.len(),
            "events": events.len(),
            "highlights": highlights.len(),
            "tombstones": tombstones.len(),
        }
    })
}

/// 批量回传。保留 `{applied, rejected}` 计数，并新增逐项 `results`。
pub fn push(db: &Db, user_id: &str, body: &Value) -> Result<Value, String> {
    let array = |key: &str| -> Vec<Value> {
        body.get(key)
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
    };
    // 500 条上限先查: 整批拒收发生在任何写入之前, 不会留下"处理了一半"的状态。
    let events = array("word_events");
    if events.len() > word_events::MAX_WORD_EVENTS_PER_BATCH {
        return Err(format!(
            "单批 word_events 最多 {} 条",
            word_events::MAX_WORD_EVENTS_PER_BATCH
        ));
    }
    let mut rep = BatchReport::new();
    let vocab = array("vocab");
    run_items(&array("reading"), "reading", "reading", &mut rep, |v| {
        push_reading(db, user_id, v).map(|_| true)
    });
    push_sessions(db, user_id, &array("reading_sessions"), &mut rep);
    // 生词先落库, 同一批里的 word_events 才能重算到已存在的汇总列上。
    run_items(&vocab, "vocab", "vocab", &mut rep, |v| {
        merge_vocab(db, user_id, v)
    });
    word_events::push(db, user_id, &events, &mut rep);
    run_items(
        &array("highlights"),
        "highlight",
        "highlights",
        &mut rep,
        |v| merge_highlight(db, user_id, v),
    );
    push_vocab_deletes(db, user_id, &array("vocab_deletes"), &mut rep);
    push_highlight_deletes(db, user_id, &array("highlight_deletes"), &mut rep);
    rep.rejected["errors"] = json!(rep.errs);
    Ok(json!({
        "applied": rep.applied,
        "rejected": rep.rejected,
        "results": rep.results,
        "server_time": crate::store::now_ms_for_store(),
    }))
}
