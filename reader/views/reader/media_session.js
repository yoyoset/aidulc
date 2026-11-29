/**
 * views/reader/media_session.js —— 锁屏/耳机线控的播放控制 (Rev.2 §3.2-3, 2026-11-29)
 *
 * 全部调用都做能力判断: Media Session API 在桌面/旧 WebView 不存在时静默跳过,
 * 不能让"锁屏控制"这个增强把阅读主流程带崩。
 */
(function (global) {
  'use strict';

  function supported() {
    return typeof navigator !== 'undefined' && 'mediaSession' in navigator;
  }

  function setTrack(meta, handlers) {
    if (!supported()) return;
    try {
      const m = meta || {};
      if (typeof global.MediaMetadata === 'function') {
        navigator.mediaSession.metadata = new global.MediaMetadata({
          title: m.title || '',
          artist: m.artist || 'aidulc',
          album: m.album || '',
        });
      }
      const h = handlers || {};
      const set = (action, fn) => {
        try { navigator.mediaSession.setActionHandler(action, fn || null); } catch (_) { /* 未知动作忽略 */ }
      };
      set('play', h.play);
      set('pause', h.pause);
      set('previoustrack', h.prev);
      set('nexttrack', h.next);
    } catch (_) { /* 不支持就不增强 */ }
  }

  function setPlaybackState(state) {
    if (!supported()) return;
    try { navigator.mediaSession.playbackState = state; } catch (_) { /* 忽略 */ }
  }

  function clear() {
    if (!supported()) return;
    try {
      navigator.mediaSession.metadata = null;
      ['play', 'pause', 'previoustrack', 'nexttrack'].forEach((a) => {
        try { navigator.mediaSession.setActionHandler(a, null); } catch (_) { /* 忽略 */ }
      });
    } catch (_) { /* 忽略 */ }
  }

  global.AiduMediaSession = { supported, setTrack, setPlaybackState, clear };
})(typeof window !== 'undefined' ? window : globalThis);
