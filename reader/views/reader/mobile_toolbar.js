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
        ['mode-guess', '先答后核', '切换显示模式', () => this.opts.onMode && this.opts.onMode()],
        ['bookmark', '书签', '书签', () => this.opts.onBookmarks && this.opts.onBookmarks()],
        ['notes', '笔记', '笔记', () => this.opts.onNotes && this.opts.onNotes()],
        ['search', '搜索', '搜索', () => this.opts.onSearch && this.opts.onSearch()],
        ['stats', '统计', '统计', () => this.opts.onStats && this.opts.onStats()],
      ];
      this.buttons = items.map(([iconName, label, aria, fn]) => {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'rd-mobile-bar-btn';
        if (global.AiduIcons) {
          global.AiduIcons.setButton(b, iconName, label, { size: 19, labelClass: 'rd-mobile-bar-label' });
        } else {
          b.textContent = label;
        }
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
      const map = {
        guess: ['mode-guess', '先答后核'],
        silent: ['mode-silent', '静默正文'],
        bench: ['mode-bench', '对照台'],
      };
      const [iconName, label] = map[mode] || ['mode-guess', '模式'];
      if (global.AiduIcons) {
        global.AiduIcons.setButton(this.buttons[0], iconName, label, { size: 19, labelClass: 'rd-mobile-bar-label' });
      } else {
        this.buttons[0].textContent = label;
      }
    }
  }

  global.ReaderMobileToolbar = ReaderMobileToolbar;
})(typeof window !== 'undefined' ? window : globalThis);
