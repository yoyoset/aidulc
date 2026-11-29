/**
 * core/viewport.js —— 视口/触控判定 (Rev.2 §3.2-1, 2026-11-29)
 *
 * CSS 自定义属性不能用于 `@media` 条件, 所以断点字面量的唯一定义在
 * `styles/mobile.css`; 这里导出**同一个数字**给 JS 用 (matchMedia), 两边不许各写一份。
 * 触控与宽度解耦: 横屏 iPad ≥768px 仍然是触控, 用 `(hover: none) and (pointer: coarse)`。
 */
(function (global) {
  'use strict';

  // 与 mobile.css 的 `@media (max-width: 767.98px)` 保持一致
  const MOBILE_MAX_WIDTH = 767.98;
  const MOBILE_QUERY = '(max-width: 767.98px)';
  const COARSE_POINTER_QUERY = '(hover: none) and (pointer: coarse)';

  function mql(query) {
    try {
      return (global && typeof global.matchMedia === 'function')
        ? global.matchMedia(query)
        : null;
    } catch (_) {
      return null;
    }
  }

  /** 是否窄屏 (<768px)。参数 mql 可注入 (测试/外部已持有的 MediaQueryList)。 */
  function isMobile(injected) {
    const m = injected || mql(MOBILE_QUERY);
    return !!(m && m.matches);
  }

  /** 是否触控设备 (与宽度无关, 横屏平板也算)。 */
  function isCoarsePointer(injected) {
    const m = injected || mql(COARSE_POINTER_QUERY);
    return !!(m && m.matches);
  }

  /**
   * 订阅断点变化, 返回取消函数。旧 WebView 用 addListener, 新标准用 addEventListener。
   * 没有 matchMedia 的环境返回空取消函数 (不抛错)。
   */
  function onChange(cb) {
    const m = mql(MOBILE_QUERY);
    if (!m || typeof cb !== 'function') return function () {};
    const handler = () => cb(!!m.matches);
    if (typeof m.addEventListener === 'function') {
      m.addEventListener('change', handler);
      return function () { m.removeEventListener('change', handler); };
    }
    if (typeof m.addListener === 'function') {
      m.addListener(handler);
      return function () { m.removeListener(handler); };
    }
    return function () {};
  }

  /** iOS 软键盘/地址栏伸缩: 用 visualViewport 的实际高度, 拿不到就退回 innerHeight。 */
  function visibleHeight() {
    const vv = global && global.visualViewport;
    if (vv && typeof vv.height === 'number' && vv.height > 0) return vv.height;
    return (global && typeof global.innerHeight === 'number') ? global.innerHeight : 0;
  }

  global.AiduViewport = {
    MOBILE_MAX_WIDTH,
    MOBILE_QUERY,
    COARSE_POINTER_QUERY,
    isMobile,
    isCoarsePointer,
    onChange,
    visibleHeight,
  };
})(typeof window !== 'undefined' ? window : globalThis);
