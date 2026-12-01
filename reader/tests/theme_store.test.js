import { describe, it, expect, beforeAll } from 'vitest';

let T;

beforeAll(async () => {
  globalThis.window = globalThis;
  // 先加载 theme.js (deriveCustomPalette / resolveTheme), 再加载 theme_store:
  // 两者共用 window.AiduTheme, 合并加载时谁的 API 都不该丢
  await import('../core/theme.js');
  await import('../core/theme_store.js');
  T = globalThis.AiduTheme;
});

/** 假 root: 只需要 setAttribute + style.setProperty 两个方法 */
function fakeRoot() {
  const attrs = {};
  const vars = {};
  return {
    attrs,
    vars,
    setAttribute: (k, v) => { attrs[k] = String(v); },
    style: { setProperty: (k, v) => { vars[k] = String(v); } },
  };
}

describe('AiduTheme.normalize', () => {
  it('缺字段补默认 (light + clay + 不儿童 + 开纸纹)', () => {
    expect(T.normalize()).toEqual({ mode: 'light', accent: 'clay', kid: false, grain: true });
    expect(T.normalize({})).toEqual({ mode: 'light', accent: 'clay', kid: false, grain: true });
  });

  it('未知取值回落默认, 合法取值原样保留', () => {
    expect(T.normalize({ mode: 'neon', accent: 'purple' }))
      .toEqual({ mode: 'light', accent: 'clay', kid: false, grain: true });
    expect(T.normalize({ mode: 'dark', accent: 'ocean', kid: true, grain: false }))
      .toEqual({ mode: 'dark', accent: 'ocean', kid: true, grain: false });
  });

  it('布尔字段容错 (存储/表单里的 0/1/"true" 字面量)', () => {
    expect(T.normalize({ kid: 1, grain: 0 })).toMatchObject({ kid: true, grain: false });
    expect(T.normalize({ kid: 'true', grain: 'false' })).toMatchObject({ kid: true, grain: false });
    expect(T.normalize({ kid: '1' })).toMatchObject({ kid: true });
    // 空串/undefined 视为"没设置", 用默认值而不是 false
    expect(T.normalize({ grain: '' })).toMatchObject({ grain: true });
    expect(T.normalize({ kid: undefined })).toMatchObject({ kid: false });
  });

  it('不返回原对象的引用 (设置页可以就地改结果而不污染 store)', () => {
    const cfg = { mode: 'dark', accent: 'rose' };
    const out = T.normalize(cfg);
    expect(out).not.toBe(cfg);
    out.accent = 'slate';
    expect(cfg.accent).toBe('rose');
  });
});

describe('AiduTheme.resolve', () => {
  it('light / dark 直接返回', () => {
    expect(T.resolve({ mode: 'light' })).toBe('light');
    expect(T.resolve({ mode: 'dark' })).toBe('dark');
  });

  it('system 跟随注入的 prefersDark', () => {
    expect(T.resolve({ mode: 'system' }, true)).toBe('dark');
    expect(T.resolve({ mode: 'system' }, false)).toBe('light');
  });

  it('未设置/未知 → light', () => {
    expect(T.resolve({})).toBe('light');
    expect(T.resolve({ mode: 'midnight' })).toBe('light');
  });
});

describe('AiduTheme.apply', () => {
  it('五套色系都写进 data-accent 与 data-palette (兼容现有 tokens.css)', () => {
    ['clay', 'sage', 'ocean', 'rose', 'slate'].forEach((accent) => {
      const root = fakeRoot();
      const applied = T.apply({ mode: 'light', accent }, root, { prefersDark: false });
      expect(applied.accent).toBe(accent);
      expect(root.attrs['data-accent']).toBe(accent);
      expect(root.attrs['data-palette']).toBe(accent);
    });
  });

  it('system 模式写入解析后的明暗 (不是字面量 system)', () => {
    const dark = fakeRoot();
    const a = T.apply({ mode: 'system', accent: 'sage' }, dark, { prefersDark: true });
    expect(a.theme).toBe('dark');
    expect(dark.attrs['data-theme']).toBe('dark');

    const light = fakeRoot();
    T.apply({ mode: 'system', accent: 'sage' }, light, { prefersDark: false });
    expect(light.attrs['data-theme']).toBe('light');
  });

  it('儿童模式写 data-kid=1/0', () => {
    const on = fakeRoot();
    T.apply({ kid: true }, on, { prefersDark: false });
    expect(on.attrs['data-kid']).toBe('1');
    const off = fakeRoot();
    T.apply({ kid: false }, off, { prefersDark: false });
    expect(off.attrs['data-kid']).toBe('0');
  });

  it('纸纹开关写 --rd-grain-opacity 1/0', () => {
    const on = fakeRoot();
    T.apply({ grain: true }, on, { prefersDark: false });
    expect(on.vars['--rd-grain-opacity']).toBe('1');
    const off = fakeRoot();
    T.apply({ grain: false }, off, { prefersDark: false });
    expect(off.vars['--rd-grain-opacity']).toBe('0');
  });

  it('root 不完整也不抛 (旧 WebView / 只给了一半适配器)', () => {
    expect(() => T.apply({ mode: 'dark' }, null, { prefersDark: false })).not.toThrow();
    expect(() => T.apply({ mode: 'dark' }, {}, { prefersDark: false })).not.toThrow();
    // 未知 accent 落回 clay
    const root = fakeRoot();
    const applied = T.apply({ accent: 'violet' }, root, { prefersDark: false });
    expect(applied.accent).toBe('clay');
    expect(root.attrs['data-palette']).toBe('clay');
  });

  it('不覆盖 theme.js 已有的派生 API (同一命名空间合并)', () => {
    expect(typeof T.deriveCustomPalette).toBe('function');
    expect(typeof T.resolveTheme).toBe('function');
    expect(typeof T.normalize).toBe('function');
    expect(typeof T.apply).toBe('function');
  });
});
