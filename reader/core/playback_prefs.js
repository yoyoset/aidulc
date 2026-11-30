/**
 * core/playback_prefs.js —— 本设备的播放偏好 (P1-3)
 *
 * 只存"这台设备自己的选择"(连播开关 / 上次睡眠定时), 不进账户同步: 手机上想连播、
 * 桌面做精读时不想, 是设备语义而不是用户数据。存储可注入, 便于单测与私密窗口下退化。
 */
(function (global) {
  'use strict';

  const KEY = 'aidulc.playback.prefs';

  function defaults() {
    return { autoNext: true, sleepMinutes: 30, lastSleep: 'off' };
  }

  function memoryStorage() {
    const m = new Map();
    return {
      getItem: (k) => (m.has(k) ? m.get(k) : null),
      setItem: (k, v) => { m.set(k, String(v)); },
      removeItem: (k) => { m.delete(k); },
    };
  }

  function pick(storage) {
    if (storage) return storage;
    try {
      if (typeof global.localStorage !== 'undefined' && global.localStorage) return global.localStorage;
    } catch (_) { /* 私密模式/被禁用 */ }
    return memoryStorage();
  }

  function read(storage) {
    const s = pick(storage);
    try {
      const raw = s.getItem(KEY);
      const parsed = raw ? JSON.parse(raw) : null;
      return Object.assign(defaults(), parsed && typeof parsed === 'object' ? parsed : {});
    } catch (_) {
      return defaults();
    }
  }

  function write(patch, storage) {
    const s = pick(storage);
    const next = Object.assign(read(s), patch || {});
    try { s.setItem(KEY, JSON.stringify(next)); } catch (_) { /* 写失败按默认值工作 */ }
    return next;
  }

  global.AiduPlaybackPrefs = { KEY, defaults, read, write, memoryStorage };
})(typeof window !== 'undefined' ? window : globalThis);
