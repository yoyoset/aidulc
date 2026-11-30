/**
 * core/sync_outbox_core.js —— 离线 Outbox 的纯逻辑 (零 DOM, vitest 直测)
 *
 * 三件事, 全部是纯函数 (输入输出都是普通对象, 不碰 IndexedDB/网络):
 *  - groupOps: Contact Outbox 条目 → `/api/v1/sync` 的请求体
 *  - mergeById: 服务器增量合并进本地镜像 (LWW by updated_at)
 *  - applyTombstones: 删除墓碑从本地镜像里剔除 (G9: 不复活已删词/笔记)
 *
 * 为什么单独拆出来: 这是"多设备不丢数据"的核心规则, 必须能在 Node 里跑断言,
 * 不能藏在 IndexedDB 回调里靠手点验证。
 */
(function (global) {
  'use strict';

  const EMPTY_PUSH = () => ({
    reading: [],
    reading_sessions: [],
    vocab: [],
    vocab_deletes: [],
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
        case 'highlight': body.highlights.push(data); break;
        case 'highlight_delete': body.highlight_deletes.push(data); break;
        default: break;
      }
    });
    return body;
  }

  /** 已处理完（accepted/rejected）的 client_id；retry 的不能从 Outbox 删除。 */
  function settledIds(results) {
    return (results || [])
      .filter((r) => r && (r.status === 'accepted' || r.status === 'rejected'))
      .map((r) => String(r.client_id || ''))
      .filter(Boolean);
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

  const CURSOR_KEYS = ['reading', 'vocab', 'highlights', 'tombstones'];

  /** 兼容旧的单个数字 cursor；新格式是四实体对象。 */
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

  global.AiduSyncOutboxCore = {
    EMPTY_PUSH,
    CURSOR_KEYS,
    vocabKey,
    groupOps,
    settledIds,
    mergeById,
    applyTombstones,
    cursorFrom,
    nextCursor,
  };
})(typeof window !== 'undefined' ? window : globalThis);
