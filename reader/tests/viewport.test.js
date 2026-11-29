import { describe, it, expect, beforeAll } from 'vitest';

let V;

beforeAll(async () => {
  await import('../core/viewport.js');
  V = globalThis.AiduViewport;
});

describe('AiduViewport', () => {
  it('断点与 mobile.css 一致 (<768px)', () => {
    expect(V.MOBILE_MAX_WIDTH).toBe(767.98);
    expect(V.MOBILE_QUERY).toBe('(max-width: 767.98px)');
  });

  it('isMobile 只认注入的 MediaQueryList.matches', () => {
    expect(V.isMobile({ matches: true })).toBe(true);
    expect(V.isMobile({ matches: false })).toBe(false);
    expect(V.isMobile(null)).toBe(false); // 无 matchMedia 的环境不误判
  });

  it('触控判定与宽度解耦', () => {
    expect(V.isCoarsePointer({ matches: true })).toBe(true);
    expect(V.isCoarsePointer({ matches: false })).toBe(false);
    expect(V.COARSE_POINTER_QUERY).toContain('pointer: coarse');
  });

  it('onChange 在无 matchMedia 时返回可调用的取消函数', () => {
    const off = V.onChange(() => {});
    expect(typeof off).toBe('function');
    expect(() => off()).not.toThrow();
  });

  it('visibleHeight 在无 visualViewport 时退回 innerHeight', () => {
    expect(typeof V.visibleHeight()).toBe('number');
  });
});
