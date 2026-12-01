/**
 * core/viewport_guard.js —— iOS 软键盘/地址栏避让 (docs/04 §2 铁律第 3 条)
 *
 * 问题: iOS Safari 弹键盘时不改 window.innerHeight (改的是 visualViewport.height),
 * 底部固定的输入框/浮层会被键盘盖住, 用户看不到自己打的字。CSS 拿不到这个差值,
 * 只能由 JS 算出来写成 --kb-inset, 底部元素统一 padding-bottom: var(--kb-inset)。
 *
 * 为什么注入 win/doc: 这样纯逻辑能在 node 里断言, 不必为了两个事件监听装 jsdom;
 * 顺带让 start() 可以被测试用假 window 直接驱动。
 *
 * 已知取舍: Android Chrome 在 resize 模式下 innerHeight 本身会缩, 算出来是 0 (正确).
 * 若两种模式叠加 (少数机型的 behavior=overlays-content + 地址栏收起), 差值可能略大,
 * 用 max(0, ...) 兜住负值, 宁可少让一点也不要凭空把内容顶上去。
 */
(function (global) {
  'use strict';

  const VARIABLE = '--kb-inset';

  /**
   * kb = max(0, innerHeight - visualViewport.height - visualViewport.offsetTop)
   * offsetTop 是"页面被键盘顶起后可视区相对布局视口的偏移", 漏掉它会在部分机型
   * 上算小一截 (iOS 17 实测), 导致输入框仍被压住一半。
   */
  function computeKbInset(innerHeight, vvHeight, vvOffsetTop) {
    const nh = Number(innerHeight);
    const vh = Number(vvHeight);
    const off = Number(vvOffsetTop);
    if (!Number.isFinite(nh) || !Number.isFinite(vh)) return 0;
    const top = Number.isFinite(off) ? off : 0;
    return Math.max(0, Math.round(nh - vh - top));
  }

  /** 写入 CSS 变量 (root 缺失时静默跳过: doc.documentElement 在极端时序下可能为 null) */
  function writeInset(doc, value) {
    const rootEl = doc && doc.documentElement;
    if (!rootEl || !rootEl.style || typeof rootEl.style.setProperty !== 'function') return;
    rootEl.style.setProperty(VARIABLE, value + 'px');
  }

  /**
   * 开始监听, 返回 stop()。
   * 无 visualViewport (桌面 WebView / 老 Safari) 时安全降级: 只监听 resize,
   * 并且把 inset 归零 —— 没有 visualViewport 的环境本来就没有这个偏移可算。
   * stop() 可重复调用 (路由切走 + 组件卸载都可能各调一次)。
   */
  function start(opts) {
    const o = opts || {};
    const win = o.win || (typeof global !== 'undefined' ? global : null);
    const doc = o.doc || (win && win.document) || null;
    let stopped = false;

    function measure() {
      if (stopped || !win) return 0;
      const vv = win.visualViewport;
      if (!vv || typeof vv.height !== 'number' || vv.height <= 0) {
        writeInset(doc, 0);
        return 0;
      }
      const kb = computeKbInset(win.innerHeight, vv.height, vv.offsetTop);
      writeInset(doc, kb);
      return kb;
    }

    const listeners = [];
    function on(target, type, fn) {
      if (!target || typeof target.addEventListener !== 'function') return;
      target.addEventListener(type, fn);
      listeners.push({ target, type, fn });
    }

    if (win && win.visualViewport) {
      on(win.visualViewport, 'resize', measure);
      on(win.visualViewport, 'scroll', measure);
    }
    // innerHeight 变化 (横竖屏切换 / Android resize 模式) 也走一遍
    on(win, 'resize', measure);

    measure();

    function stop() {
      if (stopped) return;
      stopped = true;
      listeners.forEach((l) => {
        try {
          l.target.removeEventListener(l.type, l.fn);
        } catch (_) { /* 目标已销毁, 忽略 */ }
      });
      listeners.length = 0;
    }

    // 调用方需要一个"立刻重算"的入口时 (打开输入框前) 可以直接调
    stop.measure = measure;
    return stop;
  }

  const api = { VARIABLE, computeKbInset, start };
  // viewport.js 也挂在 AiduViewport 上 (断点/触控判定), 合并而非覆盖
  global.AiduViewport = Object.assign(global.AiduViewport || {}, api);
})(typeof window !== 'undefined' ? window : globalThis);
