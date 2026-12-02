/**
 * views/reader/sentence_action_bar.js —— 单实例复用的句下操作微条
 *
 * 手机端无 hover、无键盘快捷键，左侧悬浮 .tools 窄屏放不下。
 * 改为全章仅维护 1 个微条 DOM，选中任意句子时挂载到该句下方，提供：
 *   ▶ 朗读 | ↻ 跟读 | 译 解说 | 🔖 书签
 */
(function (global) {
  'use strict';

  class SentenceActionBar {
    constructor(deps) {
      this.deps = deps || {};
      this.index = -1;
      this.el = document.createElement('div');
      this.el.className = 'rd-sent-bar';
      this.el.setAttribute('role', 'toolbar');
      this.el.setAttribute('aria-label', '当前句操作');

      this._playBtn = this._mk('rd-sent-btn', 'play', '朗读', () => {
        if (this.index >= 0 && this.deps.onPlay) this.deps.onPlay(this.index);
      });
      this._followBtn = this._mk('rd-sent-btn', 'follow', '跟读', () => {
        if (this.index >= 0 && this.deps.onFollow) this.deps.onFollow(this.index);
      });
      this._revealBtn = this._mk('rd-sent-btn', 'translate', '解说', () => {
        if (this.index >= 0 && this.deps.onReveal) this.deps.onReveal(this.index);
      });
      this._bmBtn = this._mk('rd-sent-btn rd-sent-bm', 'bookmark', '', () => {
        if (this.index >= 0 && this.deps.onBookmark) this.deps.onBookmark(this.index);
      });
      this._bmBtn.setAttribute('aria-label', '书签');

      this.el.append(this._playBtn, this._followBtn, this._revealBtn, this._bmBtn);
      this.el.addEventListener('click', (e) => e.stopPropagation());
    }

    _mk(cls, iconName, text, onClick) {
      const b = document.createElement('button');
      b.type = 'button';
      b.className = cls;
      this._paintBtn(b, iconName, text);
      b.onclick = (e) => { e.stopPropagation(); onClick(); };
      return b;
    }

    _paintBtn(btn, iconName, text) {
      if (global.AiduIcons) {
        global.AiduIcons.setButton(btn, iconName, text, { size: 15 });
      } else {
        btn.textContent = text || iconName;
      }
    }

    mountTo(blockEl, index, state) {
      if (!blockEl) return;
      this.index = index;
      this.updateState(state || {});
      if (this.el.parentNode !== blockEl) {
        blockEl.appendChild(this.el);
      }
      this.el.hidden = false;
    }

    updateState(state) {
      if (!state) return;
      this._playBtn.classList.toggle('active', !!state.playing);
      this._paintBtn(this._playBtn, state.playing ? 'pause' : 'play', state.playing ? '暂停' : '朗读');
      this._followBtn.classList.toggle('active', !!state.following);
      this._revealBtn.classList.toggle('active', !!state.revealed);
      this._paintBtn(this._revealBtn, 'translate', state.revealed ? '收起' : '解说');
      this._bmBtn.classList.toggle('active', !!state.bookmarked);
      this._paintBtn(this._bmBtn, state.bookmarked ? 'bookmark-filled' : 'bookmark', '');
    }

    hide() {
      this.el.hidden = true;
      this.index = -1;
      if (this.el.parentNode) this.el.parentNode.removeChild(this.el);
    }

    destroy() {
      this.hide();
    }
  }

  global.AiduSentenceActionBar = SentenceActionBar;
})(typeof window !== 'undefined' ? window : globalThis);
