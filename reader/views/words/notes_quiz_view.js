/**
 * views/words/notes_quiz_view.js —— 语料 · 金句 · 语法「遮盖回译自测」(docs/03 §6, UI-06)
 *
 * 闭环: 先只给中文译文 + 挖空的英文原句 (核心短语/句型留白), 用户脑中回译或口头
 * 造句后翻开核对, 底部「再练一次 / 已掌握」。数据来自阅读时沉淀的 highlights
 * (带译文/讲解快照), 原书删了也能练 (G12)。
 *
 * 只做纯前端: 不调 AI、不写进度 —— "已掌握"只是本轮的翻页动作, 不虚报 SRS 状态。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  /** 挖空: 每个英文词保留首字母, 其余下划线 (与学习台卡片自测同一算法, 不重复实现两套) */
  function mask(text) {
    return String(text || '').replace(/[A-Za-z\u00c0-\u024f']{2,}/g, (w) =>
      w[0] + '_'.repeat(Math.min(w.length - 1, 8))
    );
  }

  class NotesQuizView {
    constructor(opts) {
      const o = opts || {};
      this.rows = (o.rows || []).filter((h) => h && (h.selected_text || h.context_sentence));
      this.onExit = o.onExit || null;
      this.index = 0;
      this.revealed = false;
      this.el = null;
      this._done = 0;
    }

    open() {
      this.close();
      if (!this.rows.length) {
        if (global.AiduToast) AiduToast.show('还没有可自测的语料, 先去阅读器划几句', 'info');
        if (this.onExit) this.onExit();
        return;
      }
      const root = el('div', 'notes-quiz');
      const top = el('div', 'nq-top');
      const exit = el('button', 'btn-small', '退出');
      exit.type = 'button';
      exit.onclick = () => {
        this.close();
        if (this.onExit) this.onExit();
      };
      top.appendChild(exit);
      this._progress = el('span', 'nq-progress');
      top.appendChild(this._progress);
      root.appendChild(top);

      this._stage = el('div', 'nq-stage');
      root.appendChild(this._stage);
      if (global.AiduOverlayHost) global.AiduOverlayHost.mount(root, 'modal');
      else document.body.appendChild(root);
      this.el = root;
      this._draw();
    }

    _draw() {
      if (!this._stage) return;
      this._stage.innerHTML = '';
      const row = this.rows[this.index];
      if (!row) {
        this._stage.appendChild(el('div', 'nq-done', '这一轮练完了。回原文再划几句吧。'));
        this._progress.textContent = '已完成 ' + this._done;
        return;
      }
      this._progress.textContent = (this.index + 1) + ' / ' + this.rows.length;

      const card = el('div', 'nq-card');
      const source = row.selected_text || row.context_sentence || '';
      const sentence = row.context_sentence && row.selected_text
        && row.context_sentence.includes(row.selected_text)
        ? row.context_sentence
        : source;
      // 先看中文: 没有译文时明确说"这条没有译文", 不用英文冒充理解材料
      card.appendChild(el('div', 'nq-zh', row.translation || '(这条语料没有译文, 先凭原句回忆)'));
      const en = el('div', 'nq-en', this.revealed ? sentence : mask(sentence));
      card.appendChild(en);
      if (this.revealed && row.explanation) {
        card.appendChild(el('div', 'nq-explain', row.explanation));
      }
      this._stage.appendChild(card);

      const actions = el('div', 'nq-actions');
      if (!this.revealed) {
        const flip = el('button', 'btn-primary', '翻开核对');
        flip.type = 'button';
        flip.onclick = () => { this.revealed = true; this._draw(); };
        actions.appendChild(flip);
      } else {
        const again = el('button', 'btn-small', '再练一次');
        again.type = 'button';
        again.onclick = () => { this.revealed = false; this._draw(); };
        const next = el('button', 'btn-primary', '已掌握 · 下一句');
        next.type = 'button';
        next.onclick = () => {
          this._done += 1;
          this.index += 1;
          this.revealed = false;
          this._draw();
        };
        actions.append(again, next);
      }
      this._stage.appendChild(actions);
    }

    close() {
      if (this.el) {
        if (global.AiduOverlayHost) global.AiduOverlayHost.manager().closeByElement(this.el);
        else if (this.el.parentNode) this.el.parentNode.removeChild(this.el);
      }
      this.el = null;
    }
  }

  global.AiduNotesQuizView = NotesQuizView;
  global.AiduNotesQuizMask = mask;
})(typeof window !== 'undefined' ? window : globalThis);
