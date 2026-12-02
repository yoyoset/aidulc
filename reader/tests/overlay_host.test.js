/**
 * overlay_host.test.js —— OverlayManager 的 DOM 适配器 (docs/04 §1.2)
 *
 * 状态机本身已在 overlay_manager.test.js 覆盖; 这里只锁三件真实 DOM 行为:
 * 1) 挂载点是 #overlay-root (不再散落 body);
 * 2) 锁滚写的是 overflow:hidden + .is-scroll-locked, 全关后恢复原值;
 * 3) 路由清场用同一个 manager (activeIds 归零)。
 * 用最小元素 stub, 不引 jsdom (与项目其它 core 测试同一约定)。
 */
import { describe, it, expect, beforeAll, beforeEach } from 'vitest';

function fakeEl(tag) {
  const classes = new Set();
  const el = {
    tagName: tag.toUpperCase(),
    children: [],
    parentNode: null,
    classList: {
      add: (c) => classes.add(c),
      remove: (c) => classes.delete(c),
      contains: (c) => classes.has(c),
    },
    style: {
      _v: {},
      get overflow() { return this._v.overflow || ''; },
      set overflow(v) { this._v.overflow = v; },
      removeProperty(k) { delete this._v[k]; },
    },
    appendChild(child) {
      if (child.parentNode) child.parentNode.children = child.parentNode.children.filter((c) => c !== child);
      child.parentNode = el;
      el.children.push(child);
      return child;
    },
    removeChild(child) {
      el.children = el.children.filter((c) => c !== child);
      child.parentNode = null;
      return child;
    },
  };
  return el;
}

const byId = new Map();

beforeAll(async () => {
  globalThis.document = {
    createElement: (tag) => fakeEl(tag),
    getElementById: (id) => byId.get(id) || null,
    body: fakeEl('body'),
    documentElement: fakeEl('html'),
  };
  globalThis.window = globalThis;
  await import('../core/overlay_manager.js');
  await import('../core/overlay_host.js');
});

beforeEach(() => {
  byId.clear();
  byId.set('overlay-root', fakeEl('div'));
  byId.set('app-main', fakeEl('main'));
  globalThis.document.documentElement.style._v = {};
  globalThis.AiduOverlayHost.manager().closeAll();
});

describe('AiduOverlayHost', () => {
  it('把浮层挂到 #overlay-root, 关闭后移除', () => {
    const root = byId.get('overlay-root');
    const el = fakeEl('aside');
    const m = globalThis.AiduOverlayHost.manager();
    m.open({ id: 'd1', layer: 'drawer', element: el });
    expect(el.parentNode).toBe(root);
    expect(m.activeIds()).toEqual(['d1']);
    m.close('d1');
    expect(el.parentNode).toBeNull();
    expect(m.activeIds()).toEqual([]);
  });

  it('drawer/modal 锁滚写 overflow, 全关后恢复原值', () => {
    const main = byId.get('app-main');
    main.style._v.overflow = 'auto';
    const m = globalThis.AiduOverlayHost.manager();
    const el = fakeEl('div');
    m.open({ id: 'm1', layer: 'modal', element: el });
    expect(main.style.overflow).toBe('hidden');
    expect(globalThis.document.documentElement.classList.contains('is-scroll-locked')).toBe(true);
    m.closeAll();
    expect(main.style.overflow).toBe('auto', '关闭后恢复原 inline 值, 不写死');
    expect(globalThis.document.documentElement.classList.contains('is-scroll-locked')).toBe(false);
    expect(m.activeIds().length).toBe(0);
  });

  it('同层互斥: 第二个 drawer 打开前先关掉第一个 (onClose 同步触发)', () => {
    const m = globalThis.AiduOverlayHost.manager();
    const closed = [];
    const a = fakeEl('aside');
    const b = fakeEl('aside');
    m.open({ id: 'a', layer: 'drawer', element: a, onClose: () => closed.push('a') });
    m.open({ id: 'b', layer: 'drawer', element: b, onClose: () => closed.push('b') });
    expect(closed).toEqual(['a']);
    expect(m.activeIds()).toEqual(['b']);
  });

  it('activeCount 是 CDP 验收用的零残留断言', () => {
    const m = globalThis.AiduOverlayHost.manager();
    m.open({ id: 'x', layer: 'drawer', element: fakeEl('div') });
    expect(globalThis.AiduOverlayHost.activeCount()).toBe(1);
    m.closeAll();
    expect(globalThis.AiduOverlayHost.activeCount()).toBe(0);
  });

  it('mount(el, modal, { onClose }) 在同层互斥或 closeAll() 时触发 onClose', () => {
    const closed = [];
    const el1 = fakeEl('div');
    const el2 = fakeEl('div');
    globalThis.AiduOverlayHost.mount(el1, 'modal', { onClose: () => closed.push('m1') });
    globalThis.AiduOverlayHost.mount(el2, 'modal', { onClose: () => closed.push('m2') });
    expect(closed).toEqual(['m1']);
    globalThis.AiduOverlayHost.manager().closeAll();
    expect(closed).toEqual(['m1', 'm2']);
  });
});
