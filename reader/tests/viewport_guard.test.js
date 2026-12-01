import { describe, it, expect, beforeAll, beforeEach } from 'vitest';

let V;

beforeAll(async () => {
  globalThis.window = globalThis;
  // 先加载旧模块, 再加载 guard: AiduViewport 是两个文件共用的命名空间,
  // 必须合并 (viewport.js 的断点/触控判定不能被覆盖掉)
  await import('../core/viewport.js');
  await import('../core/viewport_guard.js');
  V = globalThis.AiduViewport;
});

beforeEach(() => {
  expect(V).toBeTruthy();
});

/** 假 window: 只实现 start() 用到的三个 API + 一个可手动触发的 event target */
function fakeTarget() {
  const handlers = new Map();
  return {
    handlers,
    addEventListener(type, fn) {
      if (!handlers.has(type)) handlers.set(type, new Set());
      handlers.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      const set = handlers.get(type);
      if (set) set.delete(fn);
    },
    emit(type) {
      const set = handlers.get(type);
      if (set) Array.from(set).forEach((fn) => fn());
    },
    count(type) {
      return (handlers.get(type) || new Set()).size;
    },
    total() {
      let n = 0;
      handlers.forEach((set) => { n += set.size; });
      return n;
    },
  };
}

function fakeEnv(withVV) {
  const vv = fakeTarget();
  vv.height = 800; // 初始与 innerHeight 齐平 → 无键盘
  vv.offsetTop = 0;
  const win = fakeTarget();
  win.innerHeight = 800;
  if (withVV) win.visualViewport = vv;
  const vars = {};
  const doc = {
    documentElement: {
      style: { setProperty: (k, v) => { vars[k] = String(v); } },
    },
  };
  return { win, vv, doc, vars };
}

describe('AiduViewport.computeKbInset', () => {
  it('差值为正时返回键盘高度', () => {
    expect(V.computeKbInset(800, 500, 0)).toBe(300);
    expect(V.computeKbInset(800, 500, 40)).toBe(260);
  });

  it('不缩时返回 0, 绝不返回负数 (地址栏收起等场景会出现 vv 更高)', () => {
    expect(V.computeKbInset(800, 800, 0)).toBe(0);
    expect(V.computeKbInset(800, 900, 0)).toBe(0);
    expect(V.computeKbInset(800, 900, -20)).toBe(0);
  });

  it('脏输入不产生 NaN', () => {
    expect(V.computeKbInset(undefined, undefined, undefined)).toBe(0);
    expect(V.computeKbInset('800', '500', undefined)).toBe(300);
    expect(V.computeKbInset(800, 'abc', 0)).toBe(0);
  });
});

describe('AiduViewport.start', () => {
  it('监听 visualViewport.resize/scroll 与 win.resize, 并立即算一次', () => {
    const env = fakeEnv(true);
    const stop = V.start({ win: env.win, doc: env.doc });
    expect(env.vv.count('resize')).toBe(1);
    expect(env.vv.count('scroll')).toBe(1);
    expect(env.win.count('resize')).toBe(1);
    expect(env.vars['--kb-inset']).toBe('0px');

    // 弹键盘: vv 变矮 300px
    env.vv.height = 500;
    env.vv.emit('resize');
    expect(env.vars['--kb-inset']).toBe('300px');

    // offsetTop 参与计算 (iOS 17 的 offset 位移)
    env.vv.offsetTop = 20;
    env.vv.emit('scroll');
    expect(env.vars['--kb-inset']).toBe('280px');

    stop();
  });

  it('stop() 解绑全部监听且可重复调用', () => {
    const env = fakeEnv(true);
    const stop = V.start({ win: env.win, doc: env.doc });
    stop();
    expect(env.vv.total()).toBe(0);
    expect(env.win.total()).toBe(0);

    // 已解绑: 再触发不会改 CSS 变量
    const before = env.vars['--kb-inset'];
    env.vv.height = 100;
    env.vv.emit('resize');
    expect(env.vars['--kb-inset']).toBe(before);

    expect(() => stop()).not.toThrow();
  });

  it('没有 visualViewport 时安全降级: 只监听 resize 且 inset 归零', () => {
    const env = fakeEnv(false);
    let stop;
    expect(() => { stop = V.start({ win: env.win, doc: env.doc }); }).not.toThrow();
    expect(env.win.count('resize')).toBe(1);
    expect(env.vars['--kb-inset']).toBe('0px');
    env.win.innerHeight = 400;
    env.win.emit('resize');
    expect(env.vars['--kb-inset']).toBe('0px');
    stop();
  });

  it('win/doc 缺失也不抛 (极早启动或已销毁)', () => {
    expect(() => V.start({})).not.toThrow();
    expect(() => V.start({ win: { innerHeight: 800 }, doc: null })).not.toThrow();
    // 返回的 stop 仍然可调
    const stop = V.start({ win: { innerHeight: 800 } });
    expect(() => stop()).not.toThrow();
  });

  it('不覆盖 viewport.js 已有的断点/触控 API', () => {
    // 两个模块共用 AiduViewport 命名空间, 合并加载时谁的 key 都不该丢
    expect(typeof V.start).toBe('function');
    expect(typeof V.computeKbInset).toBe('function');
    expect(V.MOBILE_MAX_WIDTH).toBe(767.98);
    expect(typeof V.isMobile).toBe('function');
    expect(typeof V.onChange).toBe('function');
  });
});
