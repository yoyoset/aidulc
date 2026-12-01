/**
 * core/overlay_manager.js —— 全局浮层互斥管理器 (docs/04 §1.2)
 *
 * 为什么要一个统一管理器: 2.0 每个浮层各自 appendChild / 各自删, 结果抽屉叠在弹窗
 * 下面、遮罩层数量对不上、iOS 上底层还能滚动 (错层 bug 的根)。2.1 规定所有浮层
 * 统一挂 #overlay-root, 由这里管"谁在上面、谁该被关"。
 *
 * 为什么这支不碰 DOM: 5 条状态机规则是纯逻辑 (同层互斥/高阶清低阶/锁滚计数/清场/幂等),
 * 只有"挂载节点 / 加类名"必须落地到 DOM。把那 4 个动作收进注入的 host 适配器,
 * 测试就能用假 host 断言顺序 (特别是"先同步 onClose 再卸载"这种顺序敏感的规则),
 * 不必为了一个浮层状态机引入 jsdom。
 *
 * 层级数值仍只在 tokens.css 定义 (--z-drawer/--z-modal/--z-popover), 这里只管语义层级:
 * 'drawer' | 'modal' | 'popover'。
 */
(function (global) {
  'use strict';

  const LAYERS = ['drawer', 'modal', 'popover'];
  const LOCK_CLASS = 'is-scroll-locked';
  // 锁滚只对"占据整层"的浮层生效: popover (划句采集条) 只是浮在正文上的小条,
  // 锁死滚动反而让用户点不到后面的句子。
  const SCROLL_LOCK_LAYERS = ['drawer', 'modal'];

  /**
   * 打开某一层时要先清掉哪些层 (docs/04 §1.2 的 5 条规则逐条落成表):
   *  - 同层互斥: 每层都清自己那一层
   *  - 高阶清低阶: 只有 modal → popover 一条被明文要求
   *    (drawer 打开时不清 modal: 从抽屉里拉起确认框/表单是正当叠加;
   *     modal 打开时不清 drawer: 查词抽屉上盖确认框同样是纵深, 不是错层)
   */
  const CLEARS_ON_OPEN = {
    drawer: ['drawer'],
    modal: ['modal', 'popover'],
    popover: ['popover'],
  };

  function noop() {}

  function isLayer(v) {
    return LAYERS.indexOf(v) >= 0;
  }

  /** 空 host: 调用方只关心状态机 (或忘了传) 时也不炸 */
  function fallbackHost() {
    return { mount: noop, unmount: noop, addClass: noop, removeClass: noop };
  }

  /**
 * 打开浮层 (从 createManager 拆出: 管理器本体接近 150 行门禁)。
 * ctx 提供 host / stack / syncLock / closeLayers / removeAt —— 都是闭包;
 * 这里只做"按规则清场 + 挂载 + 入栈"这一件事。
 */
function mountEntry(ctx, cfg) {
  const c = cfg || {};
  const layer = isLayer(c.layer) ? c.layer : 'drawer';
  const id = String(c.id == null ? '' : c.id);
  // 先清本层 (及规则要求清的低阶层): onClose 必须在卸载前同步跑, 视图还要读自己的 DOM
  ctx.closeLayers(CLEARS_ON_OPEN[layer], true);
  // 同 id 若挂在别的层上, 也一并关掉, 保证 id 唯一
  for (let i = ctx.stack.length - 1; i >= 0; i--) {
    if (ctx.stack[i].id === id) ctx.removeAt(i, true);
  }
  const entry = {
    id,
    layer,
    element: c.element || null,
    onClose: c.onClose,
    lockScroll: c.lockScroll !== false && SCROLL_LOCK_LAYERS.indexOf(layer) >= 0,
  };
  if (entry.element) {
    try {
      ctx.host.mount(entry.element);
    } catch (_) { /* 挂载失败也要留住状态, 便于 close 时清理 */ }
  }
  ctx.stack.push(entry);
  ctx.syncLock();
  return id;
}

function createManager(opts) {
    const o = opts || {};
    const host = Object.assign(fallbackHost(), o.host || {});
    const stack = []; // [{id, layer, element, onClose, lockScroll}] 打开顺序, 末尾是 top
    let locked = false;

    function safeClose(entry) {
      // onClose 是外部回调 (视图收尾/取消订阅), 抛错不能把管理器卡在半关状态
      if (entry && typeof entry.onClose === 'function') {
        try {
          entry.onClose();
        } catch (_) { /* 忽略 */ }
      }
    }

    function unmount(entry) {
      if (entry && entry.element) {
        try {
          host.unmount(entry.element);
        } catch (_) { /* 忽略 */ }
      }
    }

    function syncLock() {
      const want = stack.some((e) => e.lockScroll);
      if (want && !locked) {
        locked = true;
        host.addClass(LOCK_CLASS);
      } else if (!want && locked) {
        locked = false;
        host.removeClass(LOCK_CLASS);
      }
    }

    function removeAt(index, callOnClose) {
      const [entry] = stack.splice(index, 1);
      if (!entry) return null;
      if (callOnClose) safeClose(entry);
      unmount(entry);
      return entry;
    }

    /** 关闭某一层 (或若干层) 的所有实例; 返回关掉的数量 */
    function closeLayers(layers, callOnClose) {
      let count = 0;
      // 从栈顶往下走, 保持"后开先关"的收尾顺序
      for (let i = stack.length - 1; i >= 0; i--) {
        if (layers.indexOf(stack[i].layer) >= 0) {
          removeAt(i, callOnClose);
          count += 1;
        }
      }
      if (count) syncLock();
      return count;
    }

    /**
     * 打开浮层。同一 id 重复 open 视为"换内容"; 清场/挂载/入栈在 mountEntry。
     * lockScroll 只对 drawer/modal 生效 (见 SCROLL_LOCK_LAYERS)。
     */
    function open(cfg) {
      return mountEntry({ host, stack, syncLock, closeLayers, removeAt }, cfg);
    }

    function closeByElement(element) {
      for (let i = stack.length - 1; i >= 0; i--) {
        if (stack[i].element === element) {
          removeAt(i, true);
          syncLock();
          return true;
        }
      }
      return false;
    }

  /** 关一个 id; 不存在返回 false (幂等, 便于"返回键/手势/路由"三处都无脑调) */
    function close(id) {
      const key = String(id == null ? '' : id);
      for (let i = stack.length - 1; i >= 0; i--) {
        if (stack[i].id === key) {
          removeAt(i, true);
          syncLock();
          return true;
        }
      }
      return false;
    }

    /** 关整层, 返回数量 */
    function closeLayer(layer) {
      if (!isLayer(layer)) return 0;
      return closeLayers([layer], true);
    }

    /** 路由切换前的无条件清场 (docs/04 第 4 条); 幂等: 再调一次就是 0 条 */
    function closeAll() {
      if (!stack.length) {
        if (locked) { locked = false; host.removeClass(LOCK_CLASS); }
        return 0;
      }
      let count = 0;
      for (let i = stack.length - 1; i >= 0; i--) {
        removeAt(i, true);
        count += 1;
      }
      syncLock();
      return count;
    }

    /** 当前打开的顺序 id 列表 (CDP 验收断言 activeIds().length === 0) */
    function activeIds() {
      return stack.map((e) => e.id);
    }

    /** 栈顶 id (Escape/backdrop/下滑手势统一关它), 无浮层返回 null */
    function topId() {
      return stack.length ? stack[stack.length - 1].id : null;
    }

    /** 某 id 是否打开 */
    function has(id) {
      const key = String(id == null ? '' : id);
      return stack.some((e) => e.id === key);
    }

    return { open, close, closeLayer, closeAll, activeIds, topId, has, closeByElement };
  }

  global.AiduOverlay = { createManager, LAYERS, LOCK_CLASS };
})(typeof window !== 'undefined' ? window : globalThis);
