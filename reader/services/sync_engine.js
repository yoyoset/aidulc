/**
 * services/sync_engine.js —— 多端拉取/回传调度器 (Aidulc 2.0)
 *
 * 原则: 界面永远只写本地 (镜像 + Outbox), 由这里决定什么时候回传。这样"地铁里背
 * 完单词再连回内网"和"一直在线"走的是同一条代码路径, 不会有两套逻辑。
 *
 * 回传格式对应 `/api/v1/sync` 的字段级合并:
 *   reading / reading_sessions / vocab / vocab_deletes / highlights / highlight_deletes
 */
(function (global) {
  'use strict';

  const CURSOR_KEY = 'sync:cursor';
  const LAST_KEY = 'sync:last';
  const state = {
    pending: 0,
    online: typeof navigator === 'undefined' ? true : navigator.onLine !== false,
    lastSync: 0,
    lastError: '',
    running: false,
  };

  let _timer = null;
  let _started = false;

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
    state.pending = await AiduOffline.outboxCount();
    emit();
  }

  async function loadLast() {
    if (!global.AiduOffline) return;
    try {
      const v = await AiduOffline.kvGet(LAST_KEY);
      if (v) state.lastSync = Number(v) || 0;
      emit();
    } catch (_) { /* 持久化失败不影响当前状态 */ }
  }

  async function markSynced() {
    state.lastSync = Date.now();
    if (global.AiduOffline) {
      try { await AiduOffline.kvSet(LAST_KEY, state.lastSync); } catch (_) { /* 忽略 */ }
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
      }
    } catch (_) { /* 本地镜像失败不阻断 Outbox */ }
  }

  /** 界面侧的唯一入口: 把一次改动放进 Outbox, 并尽快回传。 */
  async function enqueue(op) {
    if (!enabled()) return;
    const data = Object.assign({}, op && op.data ? op.data : {});
    const clientId = (op && op.client_id) || data.client_id || newClientId();
    if (!data.client_id) data.client_id = clientId;
    const withId = Object.assign({}, op, { client_id: clientId, data });
    await AiduOffline.outboxAdd(withId);
    await applyLocal(withId);
    await refreshPending();
    schedule(800);
  }

  function schedule(delay) {
    if (_timer) return;
    _timer = setTimeout(() => {
      _timer = null;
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
        case 'highlight': body.highlights.push(d); break;
        case 'highlight_delete': body.highlight_deletes.push(d); break;
        default: break;
      }
    });
    return body;
  }

  /** 把 Outbox 批量推上去; 成功后删除已确认项。 */
  async function flush() {
    if (!enabled() || state.running) return null;
    state.running = true;
    try {
      const rawOps = await AiduOffline.outboxAll();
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
        const settled = new Set(c.settledIds(results));
        const ids = ops.filter((o) => settled.has(o.client_id)).map((o) => o.id);
        if (ids.length) await AiduOffline.outboxRemove(ids);
        state.lastError = '';
      } else {
        // 旧服务端没有逐项结果：保守保留 Outbox，不用 HTTP 200 猜"全部成功"。
        state.lastError = '服务端未返回逐项结果，已保留 Outbox 待升级';
      }
      state.online = true;
      await markSynced();
      state.pending = await AiduOffline.outboxCount();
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
    if (c && c.cursorFrom) return c.cursorFrom(raw);
    const n = Number(raw) || 0;
    return { reading: n, vocab: n, highlights: n, tombstones: n };
  }

  function query(cursors) {
    const c = cursors || {};
    const pairs = ['since', 'reading_since', 'vocab_since', 'highlights_since', 'tombstones_since'];
    const values = {
      since: Math.min(c.reading || 0, c.vocab || 0, c.highlights || 0, c.tombstones || 0),
      reading_since: c.reading || 0,
      vocab_since: c.vocab || 0,
      highlights_since: c.highlights || 0,
      tombstones_since: c.tombstones || 0,
    };
    return pairs.map((k) => k + '=' + encodeURIComponent(values[k])).join('&');
  }

  /** 拉取增量并合并进本地镜像 + 墓碑清理。 */
  async function pull() {
    if (!enabled()) return null;
    const uid = userId();
    const cursors = await loadCursor(uid);
    const res = await api().request('/api/v1/sync?' + query(cursors));
    if (!res.ok) return res;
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
    const next = c && c.nextCursor ? c.nextCursor(cursors, d) : cursors;
    await AiduOffline.kvSet(CURSOR_KEY + ':' + uid, next);
    await markSynced();
    state.online = true;
    state.lastError = '';
    emit();
    return res;
  }

  /** 一次完整往返: 先回传 (以防本地有离线改动), 再拉取。 */
  async function syncNow() {
    await flush();
    return pull();
  }

  function start() {
    if (_started || !enabled()) return;
    _started = true;
    watchNetwork();
    loadLast();
    refreshPending();
    syncNow().catch(() => {});
    _timer = setInterval(() => {
      if (state.pending > 0) flush().catch(() => {});
    }, 60 * 1000);
    if (_timer && _timer.unref) _timer.unref();
  }

  function watchNetwork() {
    if (typeof global.addEventListener !== 'function') return;
    global.addEventListener('online', () => {
      state.online = true;
      emit();
      flush().catch(() => {});
    });
    global.addEventListener('offline', () => {
      state.online = false;
      emit();
    });
    if (typeof document !== 'undefined' && document.addEventListener) {
      document.addEventListener('visibilitychange', () => {
        if (document.visibilityState === 'visible') {
          flush().catch(() => {});
        }
      });
    }
  }

  function summary() {
    return Object.assign({}, state);
  }

  global.AiduSyncEngine = {
    enqueue,
    flush,
    pull,
    syncNow,
    start,
    refreshPending,
    summary,
    enabled,
  };
})(window);
