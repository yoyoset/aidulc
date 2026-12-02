/**
 * views/reader/mode_bar.js —— 阅读器显式三模式胶囊 (docs/04 §4)
 *
 * 为什么要有这一条: 2.0 的"精读/跟读/听书"混在同一视图里, 用户看不出当前是什么模式,
 * 也找不到夜间听书入口。2.1 规定顶栏固定「精读 | 跟读 | 听书」三态, 三模式共享
 * 章节与播放位置, 但呈现不同界面。
 *
 * 这里只管按钮与选中态; 真正的行为在 reader_view._setReaderMode (它要动 pace、
 * follow bar、夜间浮层与暂停策略)。
 */
(function (global) {
  'use strict';

  const MODES = [
    ['read', '精读', 'read'],
    ['shadow', '跟读', 'follow'],
    ['listen', '听书', 'headphones'],
  ];

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  class ReaderModeBar {
    constructor(opts) {
      const o = opts || {};
      this.onSelect = o.onSelect || null;
      this.current = o.mode || 'read';
      this.el = el('div', 'rd-mode-bar');
      this.el.setAttribute('role', 'tablist');
      this._buttons = {};
      MODES.forEach(([key, label, iconName]) => {
        const b = el('button', 'rd-mode-chip');
        if (global.AiduIcons) {
          global.AiduIcons.setButton(b, iconName, label, { size: 15 });
        } else {
          b.textContent = label;
        }
        b.type = 'button';
        b.setAttribute('role', 'tab');
        b.onclick = () => {
          if (key === this.current) return;
          this.set(key, true);
          if (this.onSelect) this.onSelect(key);
        };
        this._buttons[key] = b;
        this.el.appendChild(b);
      });
      this.set(this.current, true);
    }

    set(mode, silent) {
      if (!this._buttons[mode]) return;
      this.current = mode;
      Object.keys(this._buttons).forEach((k) => {
        const on = k === mode;
        this._buttons[k].classList.toggle('is-active', on);
        this._buttons[k].setAttribute('aria-selected', on ? 'true' : 'false');
      });
      if (!silent && this.onSelect) this.onSelect(mode);
    }
  }

  global.AiduReaderModeBar = ReaderModeBar;
})(typeof window !== 'undefined' ? window : globalThis);
