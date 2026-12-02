/**
 * services/word_event_sink.js —— 点击事件统一出站落点 (H-13)
 *
 * 在线优先直发 `/api/v1/word-events` (保留 nudge_promote 即时反馈);
 * 离线或失败时统一写入 IndexedDB Outbox (AiduSyncEngine.enqueueWordEvent),
 * 联网后由 sync_engine 批量推 `/api/v1/sync`, 不再维护第二套 localStorage 队列。
 * 仅在未启用 sync_engine 的环境中回退 localStorage。
 */
(function (global) {
  'use strict';

  function queueKey() {
    const u = global.AiduAuth && AiduAuth.user && AiduAuth.user();
    const uid = (u && u.id) || (global.AiduUserService && AiduUserService.currentId && AiduUserService.currentId()) || '';
    return uid ? ('aidulc.word_events.pending.' + uid) : 'aidulc.word_events.pending';
  }
  const MAX_PENDING = 200;

  function syncEnabled() {
    return !!(global.AiduSyncEngine && AiduSyncEngine.enabled && AiduSyncEngine.enabled()
      && AiduSyncEngine.enqueueWordEvent);
  }

  function readQueue() {
    try {
      const raw = global.localStorage && global.localStorage.getItem(queueKey());
      const arr = raw ? JSON.parse(raw) : [];
      return Array.isArray(arr) ? arr : [];
    } catch (_) {
      return [];
    }
  }

  function writeQueue(arr) {
    try {
      if (!global.localStorage) return;
      if (!arr.length) global.localStorage.removeItem(queueKey());
      else global.localStorage.setItem(queueKey(), JSON.stringify(arr.slice(-MAX_PENDING)));
    } catch (_) { /* 忽略 */ }
  }

  function enqueueAll(events) {
    if (syncEnabled()) {
      return Promise.all(events.map((ev) => AiduSyncEngine.enqueueWordEvent(ev).catch(() => false)))
        .then(() => ({ ok: false, queued: true }));
    }
    writeQueue(readQueue().concat(events));
    return Promise.resolve({ ok: false, queued: true });
  }

  function send(events) {
    if (!events.length) return Promise.resolve({ ok: true });
    if (global.navigator && global.navigator.onLine === false) return Promise.resolve({ ok: false });
    if (!global.AiduWordsService) return Promise.resolve({ ok: false });
    return AiduWordsService.events(events);
  }

  const Sink = {
    submit(events) {
      const list = (events || []).filter((e) => e && e.event_id);
      if (!list.length) return Promise.resolve();
      return send(list).then((r) => {
        if (r && r.ok) {
          const results = (r.data && r.data.results) || [];
          const rejected = new Set(
            results.filter((x) => x.status === 'rejected').map((x) => x.event_id)
          );
          const keep = list.filter((e) => rejected.has(e.event_id));
          return keep.length ? enqueueAll(keep).then(() => r) : r;
        }
        return enqueueAll(list);
      }).catch(() => enqueueAll(list));
    },

    flush() {
      if (syncEnabled()) {
        return AiduSyncEngine.flush().then(() => 0).catch(() => 0);
      }
      const queued = readQueue();
      if (!queued.length) return Promise.resolve(0);
      const sentIds = new Set(queued.map((e) => e.event_id));
      return send(queued).then((r) => {
        if (r && r.ok) {
          const rest = readQueue().filter((e) => !sentIds.has(e.event_id));
          writeQueue(rest);
          return queued.length;
        }
        return 0;
      }).catch(() => 0);
    },

    pendingCount() {
      return readQueue().length;
    },
  };

  if (global.addEventListener) {
    global.addEventListener('online', () => { Sink.flush(); });
  }

  global.AiduWordEventSink = Sink;
})(typeof window !== 'undefined' ? window : globalThis);
