/**
 * views/reader/play_menu.js —— 顶栏「🌙」连播/睡眠定时面板 (P1-1 / P1-2)
 *
 * 只做 DOM 与事件转发: 状态在 core/continuous_playback.js, 播放动作在 player。
 * 放在独立文件而不是塞进 reader_view: 阅读器组合根已经有 10+ 个模块, 再往
 * 顶栏里堆浮层逻辑会让"章末/定时"这种可以纯测的行为混进 DOM 代码。
 */
(function (global) {
  'use strict';

  const MINUTE_CHOICES = [15, 30, 45];

  class PlayMenu {
    /**
     * @param {object} opts
     *   getState(): {enabled, sleepMode, remainingMs}
     *   onToggleAutoNext(enabled): void
     *   onSleep(value): void  value = 'off' | 'chapter-end' | 分钟数
     */
    constructor(opts) {
      this.opts = opts || {};
      this._open = false;
      this.el = document.createElement('div');
      this.el.className = 'rd-playmenu';
      this.el.hidden = true;
      this.el.setAttribute('role', 'dialog');
      this.el.setAttribute('aria-label', '连播与睡眠定时');

      const title = document.createElement('div');
      title.className = 'rd-playmenu-title';
      title.textContent = '播放';

      this.autoBtn = document.createElement('button');
      this.autoBtn.className = 'rd-playmenu-row';
      this.autoBtn.type = 'button';
      this.autoBtn.onclick = () => {
        const st = this._state();
        this.opts.onToggleAutoNext && this.opts.onToggleAutoNext(!st.enabled);
        this.refresh();
      };

      const sleepLabel = document.createElement('div');
      sleepLabel.className = 'rd-playmenu-label';
      sleepLabel.textContent = '睡眠定时';

      const sleepRow = document.createElement('div');
      sleepRow.className = 'rd-playmenu-chips';
      const mk = (label, value) => {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'rd-playmenu-chip';
        b.textContent = label;
        b.dataset.value = String(value);
        b.onclick = () => {
          this.opts.onSleep && this.opts.onSleep(value);
          this.refresh();
        };
        return b;
      };
      this.chips = [mk('关', 'off')]
        .concat(MINUTE_CHOICES.map((m) => mk(m + ' 分', m)))
        .concat([mk('本章末', 'chapter-end')]);
      sleepRow.append(...this.chips);

      this.remainingEl = document.createElement('div');
      this.remainingEl.className = 'rd-playmenu-remaining';

      this.el.append(title, this.autoBtn, sleepLabel, sleepRow, this.remainingEl);
      this.refresh();
    }

    _state() {
      if (this.opts.getState) return this.opts.getState() || {};
      return { enabled: true, sleepMode: 'off', remainingMs: 0 };
    }

    get isOpen() { return this._open; }

    open() {
      this._open = true;
      this.el.hidden = false;
      this.refresh();
      if (global.AiduOverlayHost) {
        global.AiduOverlayHost.manager().open({
          id: 'popover-play-menu',
          layer: 'popover',
          element: this.el,
          onClose: () => { this._open = false; this.el.hidden = true; },
        });
      }
    }

    close() {
      if (global.AiduOverlayHost) {
        global.AiduOverlayHost.manager().close('popover-play-menu');
      }
      this._open = false;
      this.el.hidden = true;
    }

    toggle() { if (this._open) this.close(); else this.open(); }

    /** 外部每次状态变化 (章末/定时到点) 调一次, 面板文字才跟得上 */
    refresh() {
      const st = this._state();
      const on = st.enabled !== false;
      this.autoBtn.textContent = on ? '自动连播: 开' : '自动连播: 关';
      this.autoBtn.setAttribute('aria-pressed', on ? 'true' : 'false');
      this.chips.forEach((b) => {
        const v = b.dataset.value;
        const active = String(st.sleepValue != null ? st.sleepValue : 'off') === v;
        b.classList.toggle('active', active);
      });
      if (st.sleepMode === 'minutes' && st.remainingMs > 0) {
        const m = Math.ceil(st.remainingMs / 60000);
        this.remainingEl.textContent = '还有约 ' + m + ' 分钟自动暂停';
      } else if (st.sleepMode === 'chapter-end') {
        this.remainingEl.textContent = '本章播完后自动暂停';
      } else {
        this.remainingEl.textContent = '';
      }
    }
  }

  global.ReaderPlayMenu = PlayMenu;
})(typeof window !== 'undefined' ? window : globalThis);
