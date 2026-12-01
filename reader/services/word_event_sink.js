/**
 * services/word_event_sink.js —— 点击事件落点 (2.1 M3)
 *
 * 为什么单独一层: 事件产生在词典面板/背词执行器, 而"什么时候能发到服务器"由网络决定。
 * 这里做最小可用的事: 在线直接 POST /api/v1/word-events; 失败/离线先存 localStorage,
 * 网络恢复时补发。服务端按 event_id 幂等, 重发不会双计, 因此不需要客户端去重账本。
 *
 * 不把这层塞进 sync_engine: 那边管的是全量镜像与 Outbox 游标, 事件只是其中一类;
 * 在它还没接 word_events 之前, 事件也不能丢。
 */
(function (global) {
  'use strict';

  const KEY = 'aidulc.word_events.pending';
  const MAX_PENDING = 200;

  function readQueue() {
    try {
      const raw = global.localStorage && global.localStorage.getItem(KEY);
      const arr = raw ? JSON.parse(raw) : [];
      return Array.isArray(arr) ? arr : [];
    } catch (_) {
      return [];
    }
  }

  function writeQueue(arr) {
    try {
      if (!global.localStorage) return;
      if (!arr.length) global.localStorage.removeItem(KEY);
      else global.localStorage.setItem(KEY, JSON.stringify(arr.slice(-MAX_PENDING)));
    } catch (_) { /* 存不下就只保留内存里这一批, 不阻塞阅读 */ }
  }

  function send(events) {
    if (!events.length) return Promise.resolve({ ok: true });
    if (!global.AiduWordsService) return Promise.resolve({ ok: false });
    return AiduWordsService.events(events);
  }

  const Sink = {
    /** 入队 + 尝试发送。永远 resolve, 调用方不需要 catch。 */
    submit(events) {
      const list = (events || []).filter((e) => e && e.event_id);
      if (!list.length) return Promise.resolve();
      return send(list).then((r) => {
        if (r && r.ok) {
          // 服务端逐项 results: accepted/duplicate 都算已处理; rejected 才留着重试
          const results = (r.data && r.data.results) || [];
          const rejected = new Set(
            results.filter((x) => x.status === 'rejected').map((x) => x.event_id)
          );
          const keep = list.filter((e) => rejected.has(e.event_id));
          if (keep.length) writeQueue(readQueue().concat(keep));
          return r;
        }
        writeQueue(readQueue().concat(list));
        return r;
      }).catch(() => {
        writeQueue(readQueue().concat(list));
      });
    },

    /** 网络恢复/启动时补发。返回补发条数。 */
    flush() {
      const queued = readQueue();
      if (!queued.length) return Promise.resolve(0);
      writeQueue([]);
      return send(queued).then((r) => {
        if (r && r.ok) return queued.length;
        writeQueue(queued);
        return 0;
      }).catch(() => {
        writeQueue(queued);
        return 0;
      });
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
