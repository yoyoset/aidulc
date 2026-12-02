/**
 * services/appearance_service.js —— 全局外观设置 (docs/06 §1)
 *
 * 为什么要有全局层: 2.0 的明暗/色系只在**阅读器打开时**由 reader_settings 写到 body,
 * 于是书架/词库/我的永远是默认浅色. 2.1 的外观属于"用户"而不是"这本书":
 * 存在 localStorage, 进站即生效, 阅读器打开时也不再覆盖它.
 *
 * 键位与取值: {mode:'light'|'dark'|'system', accent:'clay'|'sage'|'ocean'|'rose'|'slate',
 * kid:boolean, grain:boolean}; normalize/apply 复用 core/theme_store.js (纯函数).
 * 应用目标是 document.body —— 现有 tokens.css 的深色与色系选择器都写在 body 上.
 */
(function (global) {
  'use strict';

  function storageKey() {
    const u = global.AiduAuth && AiduAuth.user && AiduAuth.user();
    const uid = (u && u.id) || (global.AiduUserService && AiduUserService.currentId && AiduUserService.currentId()) || '';
    return uid ? ('aidulc.appearance.' + uid) : 'aidulc.appearance';
  }
  const listeners = [];

  function raw() {
    try {
      const s = global.localStorage && global.localStorage.getItem(storageKey());
      return s ? JSON.parse(s) : null;
    } catch (_) {
      return null;
    }
  }

  /** 当前生效配置; 用户从未设置过时返回 null (调用方据此保留各自默认). */
  function current() {
    const v = raw();
    if (!v || typeof v !== 'object') return null;
    return global.AiduTheme ? global.AiduTheme.normalize(v) : v;
  }

  function apply(cfg) {
    if (!global.AiduTheme) return null;
    const target = (global.document && (global.document.body || global.document.documentElement)) || null;
    const effective = global.AiduTheme.apply(cfg || current() || {}, target, {
      prefersDark: typeof global.matchMedia === 'function'
        ? !!global.matchMedia('(prefers-color-scheme: dark)').matches
        : false,
    });
    listeners.forEach((fn) => {
      try { fn(effective); } catch (_) { /* 监听方异常不影响其它人 */ }
    });
    return effective;
  }

  /** 保存并立即生效; patch 只覆盖传入字段 (不动其它外观设置). */
  function save(patch) {
    const base = current() || { mode: 'light', accent: 'clay', kid: false, grain: true };
    const next = global.AiduTheme
      ? global.AiduTheme.normalize(Object.assign({}, base, patch || {}))
      : Object.assign({}, base, patch || {});
    try {
      if (global.localStorage) global.localStorage.setItem(storageKey(), JSON.stringify(next));
    } catch (_) { /* 隐私模式写不进去: 本次会话仍生效 */ }
    return apply(next);
  }

  function onChange(fn) {
    if (typeof fn === 'function') listeners.push(fn);
    return () => {
      const i = listeners.indexOf(fn);
      if (i >= 0) listeners.splice(i, 1);
    };
  }

  // 跟随系统: 系统切换深浅时若 mode=system, 重新应用一次
  if (typeof global.matchMedia === 'function') {
    try {
      const mq = global.matchMedia('(prefers-color-scheme: dark)');
      const onChangeMq = () => {
        const cfg = current();
        if (cfg && cfg.mode === 'system') apply(cfg);
      };
      if (mq.addEventListener) mq.addEventListener('change', onChangeMq);
      else if (mq.addListener) mq.addListener(onChangeMq);
    } catch (_) { /* 老 WebView 不支持就不跟随 */ }
  }

  global.AiduAppearance = { current, apply, save, onChange };
})(typeof window !== 'undefined' ? window : globalThis);
