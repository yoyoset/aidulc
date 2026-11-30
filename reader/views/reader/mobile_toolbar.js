/**
 * views/reader/mobile_toolbar.js —— 窄屏阅读器底部工具条 (P3-2b)
 *
 * 桌面有顶栏 + 键盘快捷键; 手机上单手够不到左上角, 键盘也没有。这里只放
 * 五个高频动作 (模式/书签/笔记/搜索/统计), 全部转调 reader_view 已有方法,
 * 不新造第二套行为。
 */
(function (global) {
  'use strict';

  class ReaderMobileToolbar {
    constructor(opts) {
      this.opts = opts || {};
      this.el = document.createElement('div');
      this.el.className = 'rd-mobile-bar';
      this.el.setAttribute('role', 'toolbar');
      this.el.setAttribute('aria-label', '阅读工具');
      const items = [
        ['模式', '切换显示模式', () => this.opts.onMode && this.opts.onMode()],
        ['🔖', '书签', () => this.opts.onBookmarks && this.opts.onBookmarks()],
        ['📕', '笔记', () => this.opts.onNotes && this.opts.onNotes()],
        ['🔍', '搜索', () => this.opts.onSearch && this.opts.onSearch()],
        ['📊', '统计', () => this.opts.onStats && this.opts.onStats()],
      ];
      this.buttons = items.map(([label, aria, fn]) => {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'rd-mobile-bar-btn';
        b.textContent = label;
        b.setAttribute('aria-label', aria);
        b.onclick = (e) => { e.stopPropagation(); fn(); };
        this.el.appendChild(b);
        return b;
      });
    }

    setVisible(v) {
      this.el.classList.toggle('visible', !!v);
      if (typeof document !== 'undefined' && document.body) {
        document.body.classList.toggle('has-mobile-bar', !!v);
      }
    }

    setModeLabel(mode) {
      const map = { guess: '先答后核', silent: '静默正文', bench: '对照台' };
      this.buttons[0].textContent = map[mode] || '模式';
    }
  }

  global.ReaderMobileToolbar = ReaderMobileToolbar;
})(typeof window !== 'undefined' ? window : globalThis);
