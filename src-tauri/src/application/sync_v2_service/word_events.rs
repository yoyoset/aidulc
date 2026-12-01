//! sync_v2_service/word_events.rs —— 词事件 (word_events) 的拉取下限与回传分支
//!
//! 为什么单独成文件: 事件的规则和别的实体不是一套 —— 30 天硬窗口 (docs/02 §5.3 B2)、
//! 单批 500 条上限、event_id 幂等 (CR-02)、离线词形归一 (B4)。其它实体走的是
//! "字段级 LWW + 墓碑", 两套裁决方式混在一个文件里既难读, 也必然撞 600 行门禁。

use serde_json::Value;

use super::BatchReport;
use crate::domain::vocab::VOCAB_PROFILE_ID;
use crate::store::vocab_repo::{normalize_lang, VocabRepo};
use crate::store::word_events_repo::{canonical_lemma, WordEvent, WordEventsRepo};
use crate::store::Db;

/// 单批上限 (docs/02 §5.3 B3)。客户端已按 10s 同词同类型合并 (docs/03 §3.2),
/// 正常一批几十条; 超 500 说明离线队列没做合并, 整批拒收让它先回去修数据。
pub(super) const MAX_WORD_EVENTS_PER_BATCH: usize = 500;
/// 同步硬窗口: 30 天。首次登录的设备只拉最近 30 天, 更早的历史留在服务端
/// 供 /occurrences 全量查询, 不整个灌进 IndexedDB。
pub(super) const EVENTS_WINDOW_MS: i64 = 30 * 86_400_000;

/// 拉取下限: 客户端游标再旧, 也只给最近 30 天 (B2)。
pub(super) fn events_since(cursor: i64, now: i64) -> i64 {
    cursor.max(now - EVENTS_WINDOW_MS)
}

/// 逐条回传: event_id 幂等 + lemma 归一 + 在该词已入库时重算汇总列。
/// 单条问题一律落在 results 里, 不整批失败。
pub(super) fn push(db: &Db, user_id: &str, items: &[Value], rep: &mut BatchReport) {
    let repo = WordEventsRepo::new(db);
    for (i, v) in items.iter().enumerate() {
        let id = client_id(v, i);
        let ev = match parse_event(v) {
            Ok(e) => e,
            Err(e) => {
                rep.reject(&id, "word_events", "BAD_ITEM", &e);
                continue;
            }
        };
        match repo.insert_ignore(user_id, &ev) {
            Ok(true) => {
                rep.ok(&id, "word_events");
                recount_if_known(db, user_id, &ev, rep);
            }
            Ok(false) => rep.dup(&id, "DUPLICATE", "同 event_id 已入账"),
            Err(e) => rep.reject(&id, "word_events", "BAD_ITEM", &e),
        }
    }
}

/// 解析 + 归一。失败消息原样回传, 便于客户端定位是哪条事件坏了。
fn parse_event(v: &Value) -> Result<WordEvent, String> {
    let mut ev: WordEvent =
        serde_json::from_value(v.clone()).map_err(|e| format!("事件格式不对: {e}"))?;
    // 身份只信会话 user_id; 请求体里的 user_id 一律丢弃。
    ev.user_id = String::new();
    ev.lang = normalize_lang(&ev.lang);
    // 离线只拿得到 surface_form 时就地归一 (running -> run), 否则同一词元分裂成两行。
    ev.lemma = canonical_lemma(&ev.lemma, &ev.surface_form);
    // created_at 为 0 的事件永远落不进 30 天同步窗口, 服务端时间兜底比静默丢失安全。
    if ev.created_at <= 0 {
        ev.created_at = crate::store::now_ms_for_store();
    }
    // day 是**客户端本地日** (YYYYMMDD), 服务端推不出来: 缺失就留 0 (未知日)。
    // 统计的日序列按 `day >= since_day` 过滤, 0 天然落在窗口外, 不会被硬塞进某一天。
    ev.day = ev.day.max(0);
    Ok(ev)
}

/// 事件入库后重算该词在 vocab 上的汇总列。**重算而不是 +1** 是刻意的: 事件插入与
/// 计数递增跨 repo 无法共用事务 (各自锁 db.conn), 重算让计数永远等于事实源,
/// 重放/补录都不会漂移。
fn recount_if_known(db: &Db, user_id: &str, ev: &WordEvent, rep: &mut BatchReport) {
    let vocab = VocabRepo::new(db).in_lang(&ev.lang);
    if vocab.get(user_id, VOCAB_PROFILE_ID, &ev.lemma).is_some() {
        if let Err(e) = vocab.recount_counters(user_id, VOCAB_PROFILE_ID, &ev.lemma) {
            rep.errs.push(e);
        }
    }
}

/// 事件的稳定标识就是 event_id (docs/02 M4 的应答口径), client_id 只是可选别名。
fn client_id(v: &Value, index: usize) -> String {
    let pick = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    pick("client_id")
        .or_else(|| pick("event_id"))
        .unwrap_or_else(|| format!("event:{index}"))
}
