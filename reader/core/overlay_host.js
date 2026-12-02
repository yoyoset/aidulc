/**
 * core/overlay_host.js —— OverlayManager 的 DOM 适配器 (docs/04 §1.2)
 *
 * `core/overlay_manager.js` 只管状态机; 真正的"挂到哪 / 锁哪个滚动容器"在这里。
 * 唯一挂载点是 `#overlay-root` (index.html), 锁滚加在 `#app-main` 与
 * `document.documentElement` 上 (iOS 需要同时锁 html, 否则橡皮筋滚动仍在)。
 *
 * 为什么锁滚要赋值 overflow 而不是只加类: 阅读器自己会改 `#app-main` 的样式,
 * 只加类可能与它冲突; 这里记录原值, 全部关闭后原样恢复 (不把 inline 样式写死)。
 */
(function (global) {
  'use strict';

  const LOCK_CLASS = 'is-scroll-locked';
  let manager = null;
  const saved = new Map(); // element → 原 inline overflow

  function root() {
    let el = document.getElementById('overlay-root');
    if (!el) {
      el = document.createElement('div');
      el.id = 'overlay-root';
      document.body.appendChild(el);
    }
    return el;
  }

  function lockTargets() {
    const list = [document.documentElement];
    const main = document.getElementById('app-main');
    if (main) list.push(main);
    return list;
  }

  const host = {
    mount(el) {
      if (!el) return;
      root().appendChild(el);
    },
    unmount(el) {
      if (el && el.parentNode) el.parentNode.removeChild(el);
    },
    addClass(name) {
      if (name !== LOCK_CLASS) {
        document.body.classList.add(name);
        return;
      }
      lockTargets().forEach((el) => {
        if (!saved.has(el)) saved.set(el, el.style.overflow || '');
        el.style.overflow = 'hidden';
        el.classList.add(LOCK_CLASS);
      });
    },
    removeClass(name) {
      if (name !== LOCK_CLASS) {
        document.body.classList.remove(name);
        return;
      }
      lockTargets().forEach((el) => {
        const prev = saved.has(el) ? saved.get(el) : '';
        if (prev) el.style.overflow = prev;
        else el.style.removeProperty('overflow');
        el.classList.remove(LOCK_CLASS);
      });
      saved.clear();
    },
  };

  function getManager() {
    if (!manager) {
      manager = global.AiduOverlay.createManager({ host });
      // 旧组件仍会自己 `ov.remove()`。节点被直接摘掉时把栈条目同步清掉,
      // 否则 activeIds() 会留下幽灵条目、closeAll 会去卸载已经不存在的节点。
      if (typeof global.MutationObserver === 'function') {
        new global.MutationObserver((records) => {
          records.forEach((r) => {
            Array.from(r.removedNodes || []).forEach((n) => manager.closeByElement(n));
          });
        }).observe(root(), { childList: true });
      }
    }
    return manager;
  }

  /**
   * 把一个**自建浮层**挂到 #overlay-root (docs/04 §1.2)。返回层 id;
   * 组件可以继续用自己的关闭逻辑 (直接 remove 节点), 栈由 MutationObserver 同步。
   * layer: 'modal' | 'drawer' | 'popover'
   */
  let seq = 0;
  function mount(element, layer, opts) {
    if (!element) return null;
    if (!global.AiduOverlay) {
      root().appendChild(element);
      return null;
    }
    const id = 'ov-' + (++seq);
    const onClose = opts && typeof opts.onClose === 'function' ? opts.onClose : undefined;
    getManager().open({ id, layer: layer || 'modal', element, onClose });
    return id;
  }

  global.AiduOverlayHost = {
    manager: getManager,
    mount,
    LOCK_CLASS,
    /** 供 CDP 断言: 路由切换后必须为 0 */
    activeCount() {
      return getManager().activeIds().length;
    },
  };
})(typeof window !== 'undefined' ? window : globalThis);
