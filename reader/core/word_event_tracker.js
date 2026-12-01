/**
 * core/word_event_tracker.js —— 阅读器词事件采集的 10 秒前端防抖 (docs/03 §3.2)
 *
 * 为什么需要: 手指点词会连点/误触, 同一 (lang, lemma, event_type) 若每次都落一条
 * word_events, click_count 立刻被污染, 背词顺序(priority_score)就失真了。
 * 服务端另有 event_id 主键幂等兜底, 但那是"重放"层面; 这里挡的是"同一动作在
 * 10 秒内被重复触发"。
 *
 * 边界 (都是实测会遇到的):
 *  - 防抖判据是"该 key 最后一次被接受的时间", 不是队列长度 —— 队列被 outbox 取走后
 *    计数清零, 若按队列长度判会立刻又开始放行。
 *  - 系统时间回拨 (device clock 被 NTP 拉回) 时 now < lastSeen。若直接比差值会得到
 *    负数, 永远小于 debounceMs, 于是该词在本进程生命周期内再也记不上。所以判为
 *    "新的时间窗口"直接接受。
 *  - 不在这里发任何网络请求, 也不碰 IndexedDB: 队列交给调用方 (sync outbox) 消费,
 *    这样这支纯逻辑能在 node 里直接断言。
 */
(function (global) {
  'use strict';

  const DEFAULT_DEBOUNCE_MS = 10000;
  const DEFAULT_LANG = 'en';

  function normLemma(v) {
    return String(v == null ? '' : v).trim().toLowerCase();
  }

  /** 防抖 key: 语种 + 词元 + 事件类型 (归一化后的小写, 避免 Bank/bank 分裂) */
  function eventKey(ev) {
    const e = ev || {};
    return normLemma(e.lang || DEFAULT_LANG) + '|' + normLemma(e.lemma) + '|' + String(e.event_type || '');
  }

  /**
   * idFactory 默认实现: `<now>-<序号>`。
   * 只求"同一设备内不重复"——服务端 event_id 是主键, 跨设备重复的概率必须为 0,
   * 所以带上时间戳; 同毫秒内的多次点击靠自增序号区分。
   */
  function createTracker(opts) {
    const o = opts || {};
    const now = typeof o.now === 'function' ? o.now : () => Date.now();
    const emit = typeof o.emit === 'function' ? o.emit : () => {};
    const debounceMs = o.debounceMs != null ? Math.max(0, Number(o.debounceMs) || 0) : DEFAULT_DEBOUNCE_MS;
    const idFactory = typeof o.idFactory === 'function' ? o.idFactory : null;

    const lastSeen = new Map(); // key → 最后一次被接受的时间戳
    let queue = [];
    let seq = 0;

    /** 生成一条待回传事件; 字段与 POST /api/v1/word-events 的 events[] 一致。 */
    function buildEvent(input, at) {
      const ev = input || {};
      seq += 1;
      const eventId = idFactory
        ? String(idFactory(ev, at))
        : String(at) + '-' + seq;
      return {
        event_id: eventId,
        lang: normLemma(ev.lang || DEFAULT_LANG),
        lemma: normLemma(ev.lemma),
        event_type: String(ev.event_type || ''),
        surface_form: String(ev.surface_form || ''),
        context_sentence: String(ev.context_sentence || ''),
        book_key: String(ev.book_key || ''),
        chapter: ev.chapter == null ? -1 : Number(ev.chapter),
        day: ev.day == null ? -1 : Number(ev.day),
        created_at: at,
      };
    }

    /**
     * 记录一次触发。返回 true=真的入队了, false=被防抖吞掉。
     * 调用方据此决定是否给 UI 反馈(例如连点不重复弹浮层)。
     */
    function track(input) {
      const ev = input || {};
      if (!normLemma(ev.lemma)) return false; // 空词条没有意义, 也不该占 key
      const at = Number(now());
      const key = eventKey(ev);
      const seen = lastSeen.get(key);
      if (seen != null) {
        const delta = at - seen;
        // delta < 0: 时间回拨 → 当作新窗口放行 (见文件头注释)
        if (delta >= 0 && delta < debounceMs) return false;
      }
      lastSeen.set(key, at);
      const out = buildEvent(ev, at);
      queue.push(out);
      try {
        emit(out);
      } catch (_) {
        // emit 是外部回调 (UI/outbox), 抛错不能导致事件已入队却没返回 —— 吞掉
      }
      return true;
    }

    /** 队列快照 (不改队列, 供 UI 显示"待回传 N 条") */
    function pending() {
      return queue.slice();
    }

    /** 取走队列 (交给 outbox 落库), 队列清空 */
    function flush() {
      const out = queue;
      queue = [];
      return out;
    }

    return { track, pending, flush };
  }

  /* ---------- 模块级默认实例 (给不方便自己持有 tracker 的视图用) ---------- */

  let _default = null;

  /** 重置(或首次创建)默认 tracker; 返回新实例, 方便测试拿到引用。 */
  function resetTracker(opts) {
    _default = createTracker(opts);
    return _default;
  }

  global.AiduWordTracker = {
    DEFAULT_DEBOUNCE_MS,
    createTracker,
    resetTracker,
    /** 当前默认 tracker (没有则按默认参数建一个) */
    tracker() {
      if (!_default) _default = createTracker();
      return _default;
    },
  };
})(typeof window !== 'undefined' ? window : globalThis);
