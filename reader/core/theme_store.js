/**
 * core/theme_store.js —— 外观设置的归一化与应用 (docs/06 §1, 零 DOM 依赖)
 *
 * 只管三件事: 容错归一化 → 解析最终明暗 → 把结果写到注入的 root 上。
 * 为什么拆出来: 外观设置是"用户可配置 + 会跨设备同步"的状态, 形状写坏一次
 * ({"accent":"clayx"}) 会让整个设置页不渲染。归一化必须是纯函数, 能在 node 里
 * 逐字段断言, 而不是散在设置页的 change 回调里。
 *
 * data-accent vs data-palette 兼容说明 (重要):
 *  - docs/06 的新 Tokens 用 `[data-accent="sage"]` 等选择器;
 *  - 现网 reader/styles/tokens.css 用的是 `body[data-palette="sage"]`
 *    (M7 时代的选择器, 已上线的书都用它)。
 *  两个都写、值相同, 新规范与现有样式表同时生效; 等 tokens.css 迁到 data-accent
 *  之后这里再删掉 data-palette 即可 (单点改动, 不动业务代码)。
 */
(function (global) {
  'use strict';

  const MODES = ['light', 'dark', 'system'];
  const ACCENTS = ['clay', 'sage', 'ocean', 'rose', 'slate'];
  const DEFAULT_MODE = 'light';
  const DEFAULT_ACCENT = 'clay';

  /** 布尔容错: 设置从 localStorage / JSON / 表单来, 可能是 '1' / 'true' / 1 */
  function toBool(v, dflt) {
    if (v === undefined || v === null || v === '') return dflt;
    if (typeof v === 'boolean') return v;
    if (typeof v === 'number') return v !== 0;
    const s = String(v).trim().toLowerCase();
    if (s === '1' || s === 'true' || s === 'yes' || s === 'on') return true;
    if (s === '0' || s === 'false' || s === 'no' || s === 'off') return false;
    return dflt;
  }

  /**
   * 归一化配置。未知取值一律回落默认 (clay / light), 缺字段补默认 ——
   * 库里存着上一版枚举值时, 升级不能白屏。
   */
  function normalize(cfg) {
    const c = cfg || {};
    const mode = MODES.indexOf(c.mode) >= 0 ? c.mode : DEFAULT_MODE;
    const accent = ACCENTS.indexOf(c.accent) >= 0 ? c.accent : DEFAULT_ACCENT;
    return {
      mode,
      accent,
      kid: toBool(c.kid, false),
      grain: toBool(c.grain, true),
    };
  }

  /** 最终明暗: system 跟随系统 (prefersDark 由调用方注入, 保持纯函数) */
  function resolve(cfg, prefersDark) {
    const n = normalize(cfg);
    if (n.mode === 'system') return prefersDark ? 'dark' : 'light';
    return n.mode;
  }

  /** 环境里能问系统偏好吗 (apply 未显式传 prefersDark 时的兜底) */
  function systemPrefersDark() {
    try {
      if (global && typeof global.matchMedia === 'function') {
        return !!global.matchMedia('(prefers-color-scheme: dark)').matches;
      }
    } catch (_) { /* 旧 WebView 没有 matchMedia */ }
    return false;
  }

  /**
   * 写到 root (document.documentElement 或 document.body, 由调用方决定)。
   * root 只需 setAttribute + style.setProperty 两个方法, 所以测试能给假对象。
   * @param {object} cfg 外观配置
   * @param {object} root 目标元素-like
   * @param {object} [opts] { prefersDark }
   * @returns {object} 实际生效的 {mode, accent, kid, grain, theme}
   */
  function apply(cfg, root, opts) {
    const n = normalize(cfg);
    const prefersDark = opts && opts.prefersDark !== undefined
      ? !!opts.prefersDark
      : systemPrefersDark();
    const theme = resolve(n, prefersDark);
    if (root && typeof root.setAttribute === 'function') {
      root.setAttribute('data-theme', theme);
      root.setAttribute('data-accent', n.accent);
      root.setAttribute('data-palette', n.accent); // 兼容现有 tokens.css, 见文件头
      root.setAttribute('data-kid', n.kid ? '1' : '0');
    }
    if (root && root.style && typeof root.style.setProperty === 'function') {
      // 纸纹开关走 CSS 变量 (docs/06 §1.4: body::before 的 opacity)
      root.style.setProperty('--rd-grain-opacity', n.grain ? '1' : '0');
    }
    return Object.assign({}, n, { theme });
  }

  /** 模块命名空间: theme.js 也挂在 AiduTheme 上, 用合并而非覆盖, 谁先加载都不丢 API */
  const api = {
    MODES,
    ACCENTS,
    normalize,
    resolve,
    apply,
  };
  global.AiduTheme = Object.assign(global.AiduTheme || {}, api);
})(typeof window !== 'undefined' ? window : globalThis);
