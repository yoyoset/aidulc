/**
 * core/reading_session.js —— 阅读时长账单的纯逻辑（零 DOM，vitest 直测）
 *
 * 播放器维护累计 timeSpentMs；这里只把“本次落盘比上次多了多少”切成一条
 * 稳定 session_id 的账单项，交给 Outbox。重试同一项不会重复计时。
 */
(function (global) {
  'use strict';

  let seq = 0;

  function create(bookKey, startedAtMs) {
    seq += 1;
    return {
      id: 'rs-' + String(bookKey || 'book') + '-' + Date.now().toString(36) + '-' + seq,
      bookKey: String(bookKey || ''),
      lastTotalMs: Math.max(0, Number(startedAtMs) || 0),
      seq: 0,
    };
  }

  /**
   * 返回一条 {session_id, delta_ms}，没有增量时返回 null。
   * 每次增量单独一个 session_id；同一条重试由服务端 INSERT OR IGNORE 幂等。
   */
  function take(session, totalMs) {
    if (!session) return null;
    const total = Math.max(0, Number(totalMs) || 0);
    const delta = total - session.lastTotalMs;
    if (delta <= 0) return null;
    session.lastTotalMs = total;
    session.seq += 1;
    return {
      session_id: session.id + '-' + session.seq,
      delta_ms: delta,
    };
  }

  function reset(session, totalMs) {
    if (!session) return;
    session.lastTotalMs = Math.max(0, Number(totalMs) || 0);
  }

  global.AiduReadingSession = { create, take, reset };
})(typeof window !== 'undefined' ? window : globalThis);
