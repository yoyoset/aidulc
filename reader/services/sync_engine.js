/**
 * services/sync_engine.js —— 多端拉取/回传调度器 (Aidulc 2.0)
 *
 * 原则: 界面永远只写本地 (镜像 + Outbox), 由这里决定什么时候回传。这样"地铁里背
 * 完单词再连回内网"和"一直在线"走的是同一条代码路径, 不会有两套逻辑。
 *
 * 回传格式对应 `/api/v1/sync` 的字段级合并:
 *   reading / reading_sessions / vocab / vocab_deletes / word_events / highlights / highlight_deletes
 */
(function (global) {
  'use strict';

  const CURSOR_KEY = 'sync:cursor';
  // 事件游标单独存: 它带 30 天窗口语义, 与四个实体游标的推进规则不同 (见 sync_outbox_core)。
  const EVENT_CURSOR_KEY = 'sync:events_cursor';
  const state = {
    pending: 0,
    online: typeof navigator === 'undefined' ? true : navigator.onLine !== false,
    lastSync: 0,
    lastError: '',
    rejected: 0,
    running: false,
  };

  let _debounceTimer = null;
  let _pollTimer = null;
  let _started = false;
  let _networkWatched = false;

  function lastKey(uid) {
    return 'sync:last:' + uid;
  }

  function userId() {
    const u = global.AiduAuth && AiduAuth.user && AiduAuth.user();
    return u ? u.id : '';
  }

  function api() {
    return global.AiduAuth;
  }

  function emit() {
    if (typeof global.dispatchEvent === 'function' && typeof CustomEvent === 'function') {
      global.dispatchEvent(new CustomEvent('aidulc:sync-state', { detail: Object.assign({}, state) }));
    }
  }

  async function refreshPending() {
    if (!global.AiduOffline) return;
    const uid = userId();
    state.pending = uid ? await AiduOffline.outboxCount(uid) : 0;
    emit();
  }

  async function loadLast() {
    if (!global.AiduOffline) return;
    const uid = userId();
    if (!uid) return;
    try {
      const v = await AiduOffline.kvGet(lastKey(uid));
      state.lastSync = v ? (Number(v) || 0) : 0;
      emit();
    } catch (_) { /* 持久化失败不影响当前状态 */ }
  }

  async function markSynced() {
    state.lastSync = Date.now();
    const uid = userId();
    if (global.AiduOffline && uid) {
      try { await AiduOffline.kvSet(lastKey(uid), state.lastSync); } catch (_) { /* 忽略 */ }
    }
  }

  function storeAvailable() {
    return !!(global.AiduOffline && AiduOffline.available && AiduOffline.available());
  }

  function enabled() {
    return !!(api() && api().isWeb && api().isWeb() && api().isLoggedIn && api().isLoggedIn() && storeAvailable());
  }

  function newClientId() {
    return 'c-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 10);
  }

  async function applyLocal(op) {
    if (!global.AiduOffline || !op) return;
    const uid = userId();
    if (!uid) return;
    const c = core();
    const data = op.data || {};
    try {
      if (op.kind === 'highlight') {
        const rows = await AiduOffline.loadMirror(uid, 'highlights');
        const next = c && c.mergeById ? c.mergeById(rows, [data], (h) => h.id) : rows;
        await AiduOffline.saveMirror(uid, 'highlights', next);
      } else if (op.kind === 'highlight_delete') {
        const rows = await AiduOffline.loadMirror(uid, 'highlights');
        await AiduOffline.saveMirror(uid, 'highlights', (rows || []).filter((h) => h.id !== data.id));
      } else if (op.kind === 'vocab') {
        const rows = await AiduOffline.loadMirror(uid, 'vocab');
        const key = c && c.vocabKey ? c.vocabKey : (v) => (v.lang || 'en') + ':' + String(v.lemma || '').toLowerCase();
        const next = c && c.mergeById ? c.mergeById(rows, [data], key) : rows;
        await AiduOffline.saveMirror(uid, 'vocab', next);
      } else if (op.kind === 'vocab_delete') {
        const rows = await AiduOffline.loadMirror(uid, 'vocab');
        const key = (String(data.lang || 'en') + ':' + String(data.lemma || '')).toLowerCase();
        await AiduOffline.saveMirror(uid, 'vocab', (rows || []).filter((v) => {
          return (String(v.lang || 'en') + ':' + String(v.lemma || '')).toLowerCase() !== key;
        }));
      } else if (op.kind === 'reading') {
        const rows = await AiduOffline.loadMirror(uid, 'reading');
        const next = c && c.mergeById ? c.mergeById(rows, [data], (r) => r.book_key) : rows;
        await AiduOffline.saveMirror(uid, 'reading', next);
      } else if (op.kind === 'word_event') {
        // 事件镜像按 event_id 覆盖写; 拿不到镜像 API 时也不阻断 Outbox。
        if (AiduOffline.wordEventsPut) {
          await AiduOffline.wordEventsPut([Object.assign({ user_id: uid }, data)]);
        }
      }
    } catch (_) { /* 本地镜像失败不阻断 Outbox */ }
  }

  /** 界面侧的唯一入口: 把一次改动放进 Outbox, 并尽快回传。 */
  async function enqueue(op) {
    const uid = userId();
    if (!enabled() || !uid) return;
    const data = Object.assign({}, op && op.data ? op.data : {});
    const clientId = (op && op.client_id) || data.client_id || newClientId();
    if (!data.client_id) data.client_id = clientId;
    const withId = Object.assign({}, op, { user_id: uid, client_id: clientId, data });
    await AiduOffline.outboxAdd(withId);
    await applyLocal(withId);
    await refreshPending();
    schedule(800);
  }

  /**
   * 词事件入队 (查词/听读/复习各调用一次)。
   * 10s 内同词同类型只留一条 (docs/03 §3.2): 判断依据是**还没回传的队列**而不是内存变量,
   * 这样刷新页面、切标签页都不会丢掉这个约束。返回 true = 真的入队了。
   */
  async function enqueueWordEvent(ev) {
    const uid = userId();
    if (!enabled() || !uid || !ev || !ev.event_id) return false;
    const c = core();
    const pending = await AiduOffline.outboxAll(uid).catch(() => []);
    const mine = (pending || []).filter((op) => op.kind === 'word_event' && op.data);
    if (c && c.coalesceEvents && mine.length) {
      const kept = c.coalesceEvents(mine.map((op) => op.data).concat([ev]), c.CLICK_DEDUPE_MS);
      if (!kept.some((e) => e && e.event_id === ev.event_id)) return false;
    }
    await enqueue({ kind: 'word_event', data: ev });
    return true;
  }

  function schedule(delay) {
    if (_debounceTimer) return;
    _debounceTimer = setTimeout(() => {
      _debounceTimer = null;
      flush().catch(() => {});
    }, Math.max(0, delay || 0));
  }

  function groupOps(ops) {
    const core = global.AiduSyncOutboxCore;
    if (core) return core.groupOps(ops);
    const body = {
      reading: [],
      reading_sessions: [],
      vocab: [],
      vocab_deletes: [],
      word_events: [],
      highlights: [],
      highlight_deletes: [],
    };
    (ops || []).forEach((op) => {
      const d = op.data || {};
      switch (op.kind) {
        case 'reading': body.reading.push(d); break;
        case 'reading_session': body.reading_sessions.push(d); break;
        case 'vocab': body.vocab.push(d); break;
        case 'vocab_delete': body.vocab_deletes.push(d); break;
        case 'word_event': body.word_events.push(d); break;
        case 'highlight': body.highlights.push(d); break;
        case 'highlight_delete': body.highlight_deletes.push(d); break;
        default: break;
      }
    });
    return body;
  }

  /** 把 Outbox 批量推上去; 成功后删除已确认项。 */
  async function flush() {
    const uid = userId();
    if (!enabled() || !uid || state.running) return null;
    state.running = true;
    try {
      const rawOps = await AiduOffline.outboxAll(uid);
      if (!rawOps.length) { state.pending = 0; emit(); return null; }
      if (typeof navigator !== 'undefined' && navigator.onLine === false) {
        state.online = false;
        state.lastError = '离线';
        emit();
        return null;
      }
      // 老 Outbox 行没有 client_id；本批临时补一个，服务端逐项结果按它回传。
      const ops = rawOps.map((op) => Object.assign({}, op, {
        client_id: op.client_id || ('legacy-' + op.id),
      }));
      const body = groupOps(ops);
      const res = await api().request('/api/v1/sync', { method: 'POST', body: body });
      if (!res.ok) {
        state.lastError = res.error || '回传失败';
        state.online = res.status === 0 ? false : state.online;
        emit();
        return res;
      }
      const results = res.data && Array.isArray(res.data.results) ? res.data.results : null;
      const c = core();
      if (results && c && c.settledIds) {
        // 出队判定按条目 kind 分: word_event 的 rejected 保留在队列里 (见 core.settledIds)。
        const kindById = new Map(ops.map((o) => [o.client_id, o.kind]));
        const settled = new Set(c.settledIds(results, (id) => kindById.get(id)));
        const ids = ops.filter((o) => settled.has(o.client_id)).map((o) => o.id);
        if (ids.length) await AiduOffline.outboxRemove(ids);
        state.rejected = c.countStatus ? c.countStatus(results, 'rejected') : 0;
        // 词事件的 rejected 留在队列里 (见 core.settledIds), 所以"被拒"要在界面上说出来,
        // 不能像以前那样 HTTP 200 就当全绿。
        state.lastError = state.rejected ? state.rejected + ' 条回传被拒' : '';
      } else {
        // 旧服务端没有逐项结果：保守保留 Outbox，不用 HTTP 200 猜"全部成功"。
        state.lastError = '服务端未返回逐项结果，已保留 Outbox 待升级';
      }
      state.online = true;
      if (!state.lastError && state.rejected === 0) await markSynced();
      state.pending = await AiduOffline.outboxCount(uid);
      emit();
      return res;
    } finally {
      state.running = false;
    }
  }

  function mergeById(list, incoming, keyFn) {
    const core = global.AiduSyncOutboxCore;
    if (core) return core.mergeById(list, incoming, keyFn);
    const map = new Map();
    (list || []).forEach((x) => map.set(keyFn(x), x));
    (incoming || []).forEach((x) => {
      const k = keyFn(x);
      const cur = map.get(k);
      const t = x.updated_at || x.updatedAt || 0;
      const ct = cur ? (cur.updated_at || cur.updatedAt || 0) : -1;
      if (!cur || t >= ct) map.set(k, x);
    });
    return Array.from(map.values());
  }

  function core() {
    return global.AiduSyncOutboxCore;
  }

  async function loadCursor(uid) {
    const raw = await AiduOffline.kvGet(CURSOR_KEY + ':' + uid);
    const c = core();
    const n = Number(raw) || 0;
    const base = c && c.cursorFrom
      ? c.cursorFrom(raw)
      : { reading: n, vocab: n, highlights: n, tombstones: n };
    base.events = Number(await AiduOffline.kvGet(EVENT_CURSOR_KEY + ':' + uid)) || 0;
    return base;
  }

  function query(cursors) {
    const c = cursors || {};
    const pairs = [
      'since', 'reading_since', 'vocab_since', 'events_since', 'highlights_since', 'tombstones_since',
    ];
    const values = {
      // 旧客户端的单值 since 仍按四个老实体取最小 (不含事件: 事件游标默认 0,
      // 混进来会让旧版本服务端每次都从 0 开始重发全部数据)。
      since: Math.min(c.reading || 0, c.vocab || 0, c.highlights || 0, c.tombstones || 0),
      reading_since: c.reading || 0,
      vocab_since: c.vocab || 0,
      events_since: c.events || 0,
      highlights_since: c.highlights || 0,
      tombstones_since: c.tombstones || 0,
    };
    return pairs.map((k) => k + '=' + encodeURIComponent(values[k])).join('&');
  }

  /** 拉取增量并合并进本地镜像 + 墓碑清理 + 词事件镜像。 */
  async function pull() {
    const uid = userId();
    if (!enabled() || !uid) return null;
    let lastRes = null;
    for (let page = 0; page < 20; page++) {
      const cursors = await loadCursor(uid);
      const res = await api().request('/api/v1/sync?' + query(cursors));
      if (!res.ok) {
        state.lastError = res.error || '拉取失败';
        if (res.status === 0) state.online = false;
        emit();
        return res;
      }
      const d = res.data || {};
      const vocab = mergeById(await AiduOffline.loadMirror(uid, 'vocab'), d.vocab, (v) => (v.lang || 'en') + ':' + String(v.lemma || '').toLowerCase());
      const highlights = mergeById(await AiduOffline.loadMirror(uid, 'highlights'), d.highlights, (h) => h.id);
      const reading = mergeById(await AiduOffline.loadMirror(uid, 'reading'), d.reading, (r) => r.book_key);

      const tombstones = d.tombstones || [];
      const c = core();
      const vocabRows = c ? c.applyTombstones(vocab, tombstones, 'vocab') : vocab;
      const noteRows = c ? c.applyTombstones(highlights, tombstones, 'highlight') : highlights;
      await AiduOffline.saveMirror(uid, 'vocab', vocabRows);
      await AiduOffline.saveMirror(uid, 'highlights', noteRows);
      await AiduOffline.saveMirror(uid, 'reading', reading);

      const now = Date.now();
      await saveEvents(uid, cursors, d, now, c);

      const next = c && c.nextCursor ? c.nextCursor(cursors, d) : cursors;
      await AiduOffline.kvSet(CURSOR_KEY + ':' + uid, next);
      lastRes = res;
      if (!d.has_more) break;
    }
    state.online = true;
    emit();
    return lastRes;
  }

  /** 事件镜像落库 (按 event_id 幂等) + 推进事件游标。缺接口时静默跳过。 */
  async function saveEvents(uid, cursors, d, now, c) {
    const incoming = Array.isArray(d.word_events) ? d.word_events : [];
    if (incoming.length && AiduOffline.wordEventsPut) {
      const from = c && c.eventsSince ? c.eventsSince(cursors.events, now) : 0;
      const rows = (c && c.filterEventsWindow ? c.filterEventsWindow(incoming, from) : incoming)
        // day 缺失时补 0: 索引 by_uid_lang_day 的任一键为空就不会给这条记录建索引,
        // 补 0 才保证"写进去了就一定能按账户读出来"。
        .map((e) => Object.assign({}, e, { user_id: uid, day: Number(e.day) || 0 }));
      try { await AiduOffline.wordEventsPut(rows); } catch (_) { /* 镜像失败不阻断游标 */ }
    }
    if (c && c.nextEventsCursor) {
      const nextEvents = c.nextEventsCursor(cursors.events, d, now);
      if (nextEvents) await AiduOffline.kvSet(EVENT_CURSOR_KEY + ':' + uid, nextEvents);
    }
  }

  /** 一次完整往返: 先回传 (以防本地有离线改动), 再拉取。 */
  async function syncNow() {
    const fRes = await flush();
    const pRes = await pull();
    const flushErr = fRes && !fRes.ok;
    const pullErr = pRes && !pRes.ok;
    if (!flushErr && !pullErr && state.rejected === 0) {
      state.lastError = '';
      await markSynced();
      emit();
    } else if (flushErr && !pullErr) {
      state.lastError = fRes.error || '回传失败';
      emit();
    }
    return pullErr ? pRes : (flushErr ? fRes : (pRes || fRes));
  }

  function start() {
    if (_started || !enabled()) return;
    _started = true;
    watchNetwork();
    loadLast();
    refreshPending();
    syncNow().catch(() => {});
    _pollTimer = setInterval(() => {
      syncNow().catch(() => {});
    }, 60 * 1000);
    if (_pollTimer && _pollTimer.unref) _pollTimer.unref();
  }

  function stop() {
    if (_debounceTimer) { clearTimeout(_debounceTimer); _debounceTimer = null; }
    if (_pollTimer) { clearInterval(_pollTimer); _pollTimer = null; }
    _started = false;
    state.pending = 0;
    state.lastSync = 0;
    state.lastError = '';
    state.rejected = 0;
    emit();
  }

  function watchNetwork() {
    if (_networkWatched || typeof global.addEventListener !== 'function') return;
    _networkWatched = true;
    global.addEventListener('online', () => {
      state.online = true;
      emit();
      syncNow().catch(() => {});
    });
    global.addEventListener('offline', () => {
      state.online = false;
      emit();
    });
    if (typeof document !== 'undefined' && document.addEventListener) {
      document.addEventListener('visibilitychange', () => {
        if (document.visibilityState === 'visible') {
          syncNow().catch(() => {});
        }
      });
    }
  }

  function summary() {
    return Object.assign({}, state);
  }

  global.AiduSyncEngine = {
    enqueue,
    enqueueWordEvent,
    flush,
    pull,
    syncNow,
    start,
    stop,
    refreshPending,
    summary,
    enabled,
  };
})(window);
