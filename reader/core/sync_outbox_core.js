/**
 * core/sync_outbox_core.js —— 离线 Outbox 的纯逻辑 (零 DOM, vitest 直测)
 *
 * 六件事, 全部是纯函数 (输入输出都是普通对象, 不碰 IndexedDB/网络):
 *  - groupOps: Contact Outbox 条目 → `/api/v1/sync` 的请求体
 *  - settledIds: 逐项结果里哪些可以出队 (words 事件与其它实体的拒绝语义不同)
 *  - mergeById / applyTombstones: 服务器增量合并进本地镜像 (LWW + 墓碑剔除)
 *  - mergeEvents / filterEventsWindow / coalesceEvents: 词事件的幂等、30 天窗口、10s 合并
 *  - cursorFrom / nextCursor / eventsSince / nextEventsCursor: 分实体游标
 *
 * 为什么单独拆出来: 这是"多设备不丢数据"的核心规则, 必须能在 Node 里跑断言,
 * 不能藏在 IndexedDB 回调里靠手点验证。
 */
(function (global) {
  'use strict';

  /** 事件同步的硬窗口: 30 天 (docs/02 §5.3 B2)。服务端还会再夹一次, 客户端先夹是为了旧后端。 */
  const EVENT_WINDOW_MS = 30 * 86400 * 1000;
  /** 10s 内同 (lang, lemma, event_type) 只算一次 (docs/03 §3.2): 连点不是学习频次。 */
  const CLICK_DEDUPE_MS = 10000;

  const EMPTY_PUSH = () => ({
    reading: [],
    reading_sessions: [],
    vocab: [],
    vocab_deletes: [],
    word_events: [],
    highlights: [],
    highlight_deletes: [],
  });

  function vocabKey(v) {
    return String(v && v.lang ? v.lang : 'en').toLowerCase() + ':' + String(v && v.lemma ? v.lemma : '').toLowerCase();
  }

  function groupOps(ops) {
    const body = EMPTY_PUSH();
    (ops || []).forEach((op) => {
      const data = Object.assign({}, op && op.data ? op.data : {});
      if (!data.client_id && op && op.client_id) data.client_id = op.client_id;
      switch (op && op.kind) {
        case 'reading': body.reading.push(data); break;
        case 'reading_session': body.reading_sessions.push(data); break;
        case 'vocab': body.vocab.push(data); break;
        case 'vocab_delete': body.vocab_deletes.push(data); break;
        case 'word_event': body.word_events.push(data); break;
        case 'highlight': body.highlights.push(data); break;
        case 'highlight_delete': body.highlight_deletes.push(data); break;
        default: break;
      }
    });
    return body;
  }

  /**
   * 可以出队的 client_id。
   * `accepted` 出队; `dup`(duplicate) 也出队 —— 服务端已经入过账, 再传还是同一结果。
   * `rejected` 默认出队 (墓碑/陈旧写入是终局判定, 留着会每次重传都撞同一堵墙),
   * 但 **word_event 例外**: 事件被拒说明这条数据本身坏了 (未知类型/缺 lemma),
   * 清掉就再也没人知道它失败了, 所以留在队列里由界面提示 + 计数, 等修好再重传。
   * `kindOf` 是 (clientId) => kind 的查询函数, 不传时按默认语义处理。
   */
  function settledIds(results, kindOf) {
    const kindOfId = typeof kindOf === 'function' ? kindOf : () => '';
    return (results || [])
      .filter((r) => {
        if (!r) return false;
        if (r.status === 'accepted' || r.status === 'duplicate') return true;
        if (r.status !== 'rejected') return false;
        return kindOfId(String(r.client_id || '')) !== 'word_event';
      })
      .map((r) => String(r.client_id || ''))
      .filter(Boolean);
  }

  /** 按状态计数 (界面提示"n 条被拒绝"用)。 */
  function countStatus(results, status) {
    return (results || []).filter((r) => r && r.status === status).length;
  }

  /** LWW 合并: 同 key 取 updated_at 较大者; 相等时保留服务器值 (幂等重拉无副作用)。 */
  function mergeById(list, incoming, keyFn) {
    const map = new Map();
    (list || []).forEach((x) => map.set(keyFn(x), x));
    (incoming || []).forEach((x) => {
      const k = keyFn(x);
      const cur = map.get(k);
      const t = Number(x.updated_at || x.updatedAt || 0);
      const ct = cur ? Number(cur.updated_at || cur.updatedAt || 0) : -1;
      if (!cur || t >= ct) map.set(k, x);
    });
    return Array.from(map.values());
  }

  /**
   * 按墓碑剔除本地行。`entityType` 为 'vocab' 时按 lang:lemma 比对, 'highlight' 按 id。
   * 返回新数组 (不改入参)。
   */
  function applyTombstones(rows, tombstones, entityType) {
    const dead = new Set(
      (tombstones || [])
        .filter((t) => t && t.entity_type === entityType)
        .map((t) => String(t.entity_key))
    );
    if (!dead.size) return (rows || []).slice();
    return (rows || []).filter((r) => {
      const key = entityType === 'vocab' ? vocabKey(r) : String(r && r.id);
      return !dead.has(key);
    });
  }

  /** 事件镜像合并: event_id 就是主键, 后到的覆盖 (幂等 put 的纯逻辑版)。 */
  function mergeEvents(existing, incoming) {
    const map = new Map();
    (existing || []).forEach((e) => { if (e && e.event_id) map.set(e.event_id, e); });
    (incoming || []).forEach((e) => { if (e && e.event_id) map.set(e.event_id, e); });
    return Array.from(map.values());
  }

  /** 30 天窗口的起点 (epoch ms)。 */
  function eventWindowStart(now, windowMs) {
    const win = Number(windowMs) || EVENT_WINDOW_MS;
    return Math.max(0, (Number(now) || 0) - win);
  }

  /** 本次拉取/询问的 since: 客户端游标再旧也只往回看 30 天。 */
  function eventsSince(cursor, now) {
    return Math.max(Number(cursor) || 0, eventWindowStart(now));
  }

  /** 丢掉窗口外的事件 (服务端已夹过, 这里防旧后端 / 本地陈旧游标把陈年历史灌进来)。 */
  function filterEventsWindow(events, since) {
    const from = Number(since) || 0;
    return (events || []).filter((e) => (Number(e && e.created_at) || 0) >= from);
  }

  /**
   * 10s 内同 (lang, lemma, event_type) 只留最早一条。
   * 用于"入队前先看看队列里是不是刚点过同一个词", 避免离线状态下连点刷出几十条。
   */
  function coalesceEvents(events, windowMs) {
    const win = Number(windowMs) || CLICK_DEDUPE_MS;
    const sorted = (events || [])
      .slice()
      .sort((a, b) => (Number(a && a.created_at) || 0) - (Number(b && b.created_at) || 0));
    const lastAt = new Map();
    const out = [];
    sorted.forEach((e) => {
      const key = [
        String((e && e.lang) || 'en').toLowerCase(),
        String((e && e.lemma) || '').toLowerCase(),
        String((e && e.event_type) || ''),
      ].join(':');
      const at = Number(e && e.created_at) || 0;
      const prev = lastAt.get(key);
      if (prev !== undefined && at - prev < win) return;
      lastAt.set(key, at);
      out.push(e);
    });
    return out;
  }

  const CURSOR_KEYS = ['reading', 'vocab', 'highlights', 'tombstones'];

  /** 兼容旧的单个数字 cursor；新格式是四实体对象 (事件游标单独存, 见 nextEventsCursor)。 */
  function cursorFrom(raw) {
    const out = {};
    const legacy = typeof raw === 'number' || typeof raw === 'string' ? Number(raw) || 0 : 0;
    const src = raw && typeof raw === 'object' ? raw : {};
    CURSOR_KEYS.forEach((k) => {
      out[k] = Math.max(0, Number(src[k]) || legacy || 0);
    });
    return out;
  }

  /**
   * 服务端按实体返回 cursor 时逐项推进；没有 entity_cursors 的旧服务端
   * 只在 has_more=false 时推进全局 next_since/server_time。
   */
  function nextCursor(current, data) {
    const out = cursorFrom(current);
    if (data && data.entity_cursors && typeof data.entity_cursors === 'object') {
      CURSOR_KEYS.forEach((k) => {
        out[k] = Math.max(out[k], Number(data.entity_cursors[k]) || 0);
      });
      return out;
    }
    if (data && data.has_more === true) return out;
    const next = Number(data && (data.next_since || data.server_time)) || 0;
    if (next > 0) CURSOR_KEYS.forEach((k) => { out[k] = Math.max(out[k], next); });
    return out;
  }

  /**
   * 事件游标的推进规则: 只认服务端给的 entity_cursors.events (它已经夹过 30 天窗口),
   * 且永远不会低于窗口下限 —— 否则一次"拉空了"的响应会把游标钉在很久以前,
   * 下次登录又去拉一堆早该丢掉的历史。旧服务端没有逐实体游标时宁可不推进。
   */
  function nextEventsCursor(current, data, now) {
    const cur = Math.max(0, Number(current) || 0);
    const floor = eventWindowStart(now);
    const server = Number(data && data.entity_cursors && data.entity_cursors.events);
    if (Number.isFinite(server) && server > 0) return Math.max(cur, server, floor);
    if (data && data.has_more === true) return cur;
    return Math.max(cur, floor);
  }

  global.AiduSyncOutboxCore = {
    EMPTY_PUSH,
    CURSOR_KEYS,
    EVENT_WINDOW_MS,
    CLICK_DEDUPE_MS,
    vocabKey,
    groupOps,
    settledIds,
    countStatus,
    mergeById,
    applyTombstones,
    mergeEvents,
    eventWindowStart,
    eventsSince,
    filterEventsWindow,
    coalesceEvents,
    cursorFrom,
    nextCursor,
    nextEventsCursor,
  };
})(typeof window !== 'undefined' ? window : globalThis);
