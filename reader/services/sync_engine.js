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

  function storeAvailable() {
    return !!(global.AiduOffline && AiduOffline.available && AiduOffline.available());
  }

  function enabled() {
    return !!(api() && api().isWeb && api().isWeb() && api().isLoggedIn && api().isLoggedIn() && storeAvailable());
  }

  /** 界面侧的唯一入口: 把一次改动放进 Outbox, 并尽快回传。 */
  async function enqueue(op) {
    if (!enabled()) return;
    await AiduOffline.outboxAdd(op);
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
      const ops = await AiduOffline.outboxAll();
      if (!ops.length) { state.pending = 0; emit(); return null; }
      if (typeof navigator !== 'undefined' && navigator.onLine === false) {
        state.online = false;
        state.lastError = '离线';
        emit();
        return null;
      }
      const body = groupOps(ops);
      const res = await api().request('/api/v1/sync', { method: 'POST', body: body });
      if (!res.ok) {
        state.lastError = res.error || '回传失败';
        state.online = res.status === 0 ? false : state.online;
        emit();
        return res;
      }
      state.online = true;
      state.lastError = '';
      state.lastSync = Date.now();
      // 服务器已按字段级规则处理: 接收/拒绝都算"处理完毕", 清掉这批
      await AiduOffline.outboxRemove(ops.map((o) => o.id));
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

  /** 拉取增量并合并进本地镜像 + 墓碑清理。 */
  async function pull() {
    if (!enabled()) return null;
    const uid = userId();
    const since = (await AiduOffline.kvGet(CURSOR_KEY + ':' + uid)) || 0;
    const res = await api().request('/api/v1/sync?since=' + encodeURIComponent(since));
    if (!res.ok) return res;
    const d = res.data || {};
    const vocab = mergeById(await AiduOffline.loadMirror(uid, 'vocab'), d.vocab, (v) => (v.lang || 'en') + ':' + String(v.lemma || '').toLowerCase());
    const highlights = mergeById(await AiduOffline.loadMirror(uid, 'highlights'), d.highlights, (h) => h.id);
    const reading = mergeById(await AiduOffline.loadMirror(uid, 'reading'), d.reading, (r) => r.book_key);

    const tombstones = d.tombstones || [];
    const core = global.AiduSyncOutboxCore;
    const vocabRows = core ? core.applyTombstones(vocab, tombstones, 'vocab') : vocab;
    const noteRows = core ? core.applyTombstones(highlights, tombstones, 'highlight') : highlights;
    await AiduOffline.saveMirror(uid, 'vocab', vocabRows);
    await AiduOffline.saveMirror(uid, 'highlights', noteRows);
    await AiduOffline.saveMirror(uid, 'reading', reading);
    if (d.server_time) await AiduOffline.kvSet(CURSOR_KEY + ':' + uid, d.server_time);
    state.lastSync = Date.now();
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
