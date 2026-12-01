import { describe, it, expect, beforeEach } from 'vitest';

let O;

beforeEach(async () => {
  globalThis.window = globalThis;
  await import('../core/overlay_manager.js');
  O = globalThis.AiduOverlay;
});

/** 记录 host 收到的调用顺序, 用来断言"先 onClose 再卸载" */
function makeHost() {
  const calls = [];
  return {
    calls,
    mount: (el) => calls.push('mount:' + el.id),
    unmount: (el) => calls.push('unmount:' + el.id),
    addClass: (name) => calls.push('add:' + name),
    removeClass: (name) => calls.push('remove:' + name),
  };
}

const el = (id) => ({ id });

describe('AiduOverlay.createManager · 同层互斥', () => {
  it('打开第二个 drawer 会先同步 onClose 并卸载旧的', () => {
    const host = makeHost();
    const mgr = O.createManager({ host });
    const order = [];

    mgr.open({
      id: 'dict', layer: 'drawer', element: el('dict'),
      onClose: () => order.push('close:dict'),
    });
    mgr.open({
      id: 'toc', layer: 'drawer', element: el('toc'),
      onClose: () => order.push('close:toc'),
    });

    expect(mgr.activeIds()).toEqual(['toc']);
    expect(order).toEqual(['close:dict']);
    // 顺序: 旧 drawer 卸载之后才挂新 drawer (不会出现两个抽屉同时在 DOM 里)
    const unmountAt = host.calls.indexOf('unmount:dict');
    const lastMountAt = host.calls.lastIndexOf('mount:toc');
    expect(unmountAt).toBeGreaterThan(-1);
    expect(lastMountAt).toBeGreaterThan(unmountAt);
    expect(mgr.has('dict')).toBe(false);
  });

  it('不同层互不干扰 (drawer + modal 可叠加)', () => {
    const host = makeHost();
    const mgr = O.createManager({ host });
    mgr.open({ id: 'drawer-book', layer: 'drawer', element: el('drawer-book') });
    mgr.open({ id: 'confirm', layer: 'modal', element: el('confirm') });
    expect(mgr.activeIds()).toEqual(['drawer-book', 'confirm']);
    expect(mgr.topId()).toBe('confirm');
  });
});

describe('AiduOverlay.createManager · 高阶清低阶', () => {
  it('打开 modal 自动关掉所有 popover, 但不动 drawer', () => {
    const host = makeHost();
    const mgr = O.createManager({ host });
    const closed = [];
    mgr.open({ id: 'pop-sentence', layer: 'popover', element: el('pop-sentence'), lockScroll: false,
      onClose: () => closed.push('pop-sentence') });
    mgr.open({ id: 'drawer-dict', layer: 'drawer', element: el('drawer-dict') });
    mgr.open({ id: 'modal-tag', layer: 'modal', element: el('modal-tag') });

    expect(closed).toEqual(['pop-sentence']);
    expect(mgr.activeIds()).toEqual(['drawer-dict', 'modal-tag']);
  });

  it('closeLayer 只关那一层', () => {
    const host = makeHost();
    const mgr = O.createManager({ host });
    mgr.open({ id: 'd1', layer: 'drawer', element: el('d1') });
    mgr.open({ id: 'm1', layer: 'modal', element: el('m1') });
    expect(mgr.closeLayer('modal')).toBe(1);
    expect(mgr.activeIds()).toEqual(['d1']);
    expect(mgr.closeLayer('popover')).toBe(0);
    expect(mgr.closeLayer('nope')).toBe(0);
  });
});

describe('AiduOverlay.createManager · 底层锁滚', () => {
  it('drawer/modal 打开加锁, 全关后解锁, 且只加一次', () => {
    const host = makeHost();
    const mgr = O.createManager({ host });
    mgr.open({ id: 'd1', layer: 'drawer', element: el('d1') });
    mgr.open({ id: 'm1', layer: 'modal', element: el('m1') });
    expect(host.calls.filter((c) => c === 'add:is-scroll-locked')).toHaveLength(1);

    mgr.close('m1');
    // 还有一个 drawer 开着 → 不能解锁
    expect(host.calls.filter((c) => c === 'remove:is-scroll-locked')).toHaveLength(0);

    mgr.close('d1');
    expect(host.calls.filter((c) => c === 'remove:is-scroll-locked')).toHaveLength(1);
  });

  it('lockScroll:false 与 popover 不锁滚', () => {
    const host = makeHost();
    const mgr = O.createManager({ host });
    mgr.open({ id: 'd1', layer: 'drawer', element: el('d1'), lockScroll: false });
    mgr.open({ id: 'p1', layer: 'popover', element: el('p1') });
    expect(host.calls.some((c) => c.startsWith('add:'))).toBe(false);
  });
});

describe('AiduOverlay.createManager · 清场与幂等', () => {
  it('closeAll 后 activeIds().length === 0, 再调一次不报错也不重复 onClose', () => {
    const host = makeHost();
    const mgr = O.createManager({ host });
    let closed = 0;
    mgr.open({ id: 'd1', layer: 'drawer', element: el('d1'), onClose: () => { closed += 1; } });
    mgr.open({ id: 'p1', layer: 'popover', element: el('p1') });

    expect(mgr.closeAll()).toBe(2);
    expect(mgr.activeIds()).toHaveLength(0);
    expect(closed).toBe(1);
    expect(mgr.closeAll()).toBe(0);
    expect(closed).toBe(1);
    expect(host.calls.filter((c) => c === 'remove:is-scroll-locked')).toHaveLength(1);
    // 无浮层时 close 也是幂等的
    expect(mgr.close('d1')).toBe(false);
  });

  it('closeAll 按后开先关的顺序收尾', () => {
    const host = makeHost();
    const mgr = O.createManager({ host });
    const order = [];
    mgr.open({ id: 'a', layer: 'drawer', element: el('a'), onClose: () => order.push('a') });
    mgr.open({ id: 'b', layer: 'popover', element: el('b'), onClose: () => order.push('b') });
    mgr.closeAll();
    expect(order).toEqual(['b', 'a']);
  });
});

describe('AiduOverlay.createManager · 重复 id', () => {
  it('重复 open 同 id 先关旧的 (触发旧 onClose, DOM 只留一份)', () => {
    const host = makeHost();
    const mgr = O.createManager({ host });
    const closed = [];
    mgr.open({ id: 'dict', layer: 'drawer', element: el('dict'), onClose: () => closed.push('old') });
    mgr.open({ id: 'dict', layer: 'drawer', element: el('dict'), onClose: () => closed.push('new') });

    expect(closed).toEqual(['old']);
    expect(mgr.activeIds()).toEqual(['dict']);
    expect(host.calls.filter((c) => c === 'mount:dict')).toHaveLength(2);
    expect(host.calls.filter((c) => c === 'unmount:dict')).toHaveLength(1);
  });

  it('同 id 换层时旧的那条也关掉', () => {
    const mgr = O.createManager({ host: makeHost() });
    mgr.open({ id: 'x', layer: 'drawer', element: el('x') });
    mgr.open({ id: 'x', layer: 'modal', element: el('x') });
    expect(mgr.activeIds()).toEqual(['x']);
    expect(mgr.topId()).toBe('x');
    expect(mgr.close('x')).toBe(true);
    expect(mgr.activeIds()).toHaveLength(0);
  });

  it('onClose 抛错不影响状态机', () => {
    const host = makeHost();
    const mgr = O.createManager({ host });
    mgr.open({ id: 'bad', layer: 'drawer', element: el('bad'), onClose: () => { throw new Error('boom'); } });
    mgr.open({ id: 'next', layer: 'drawer', element: el('next') });
    expect(mgr.activeIds()).toEqual(['next']);
  });

  it('不传 host 也不炸 (状态机可单独使用)', () => {
    const mgr = O.createManager({});
    mgr.open({ id: 'a', layer: 'modal', element: el('a') });
    expect(mgr.activeIds()).toEqual(['a']);
    expect(mgr.closeAll()).toBe(1);
  });
});
