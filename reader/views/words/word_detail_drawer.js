/**
 * views/words/word_detail_drawer.js —— 词条详情抽屉 (熟词僻义回溯)
 *
 * docs/03 §6: 点开词条要看"这个词在哪些书/章节里出现过", 点原句直接跳回原书。
 * 浮层统一走 #overlay-root + OverlayManager(若已加载), 不再各自 body.appendChild。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  class WordDetailDrawer {
    constructor(opts) {
      this.onJump = (opts && opts.onJump) || null;
      this.onRemove = (opts && opts.onRemove) || null;
      this._root = null;
    }

    close() {
      if (global.AiduOverlayHost) {
        global.AiduOverlayHost.manager().close('drawer-word');
      } else {
        if (this._root && this._root.parentNode) this._root.parentNode.removeChild(this._root);
        const main = document.getElementById('app-main');
        if (main) main.classList.remove('is-scroll-locked');
      }
      this._root = null;
    }

    /** word: WordItemDTO; occurrences: 已解析的数组 (可空)。 */
    open(word, occurrences) {
      this.close();
      const root = document.getElementById('overlay-root') || document.body;
      const wrap = el('div', 'words-drawer-root');
      const backdrop = el('div', 'words-drawer-backdrop');
      backdrop.onclick = () => this.close();
      wrap.appendChild(backdrop);

      const sheet = el('aside', 'words-drawer');
      const head = el('div', 'words-drawer-head');
      head.appendChild(el('h2', 'words-drawer-title', word.lemma));
      const x = el('button', 'btn-small', '关闭');
      x.type = 'button';
      x.onclick = () => this.close();
      head.appendChild(x);
      sheet.appendChild(head);

      const meta = el('div', 'words-drawer-meta');
      if (word.phonetic) meta.appendChild(el('span', null, word.phonetic));
      if (word.source_book_title) meta.appendChild(el('span', null, word.source_book_title));
      meta.appendChild(el('span', null, '点击 ' + (word.click_count || 0) + ' 次'));
      if (word.in_current_book) meta.appendChild(el('span', 'words-badge', '当前在读'));
      sheet.appendChild(meta);
      if (word.brief_def) sheet.appendChild(el('p', 'words-drawer-def', word.brief_def));
      if (word.example_sentence) {
        const quote = el('blockquote', 'words-drawer-quote', word.example_sentence);
        sheet.appendChild(quote);
      }

      const occ = el('div', 'words-occurrences');
      occ.appendChild(el('div', 'settings-section-title', '原书语境'));
      if (!occurrences || !occurrences.length) {
        occ.appendChild(el('div', 'settings-hint', '还没有带原句的查词记录。'));
      } else {
        occurrences.forEach((o) => {
          const row = el('button', 'words-occ-item');
          row.type = 'button';
          row.appendChild(el('span', 'words-occ-text', o.context_sentence));
          row.appendChild(
            el(
              'span',
              'words-occ-src',
              (o.book_title || o.book_key || '') + (o.chapter >= 0 ? ' · 第 ' + (o.chapter + 1) + ' 章' : '')
            )
          );
          row.onclick = () => {
            if (this.onJump) this.onJump(o);
            this.close();
          };
          occ.appendChild(row);
        });
      }
      sheet.appendChild(occ);

      const actions = el('div', 'words-drawer-actions');
      const remove = el('button', 'btn-small btn-danger', '从词库移除');
      remove.type = 'button';
      remove.onclick = () => {
        if (this.onRemove) this.onRemove(word, remove);
      };
      actions.appendChild(remove);
      sheet.appendChild(actions);

      wrap.appendChild(sheet);
      if (global.AiduOverlayHost) {
        global.AiduOverlayHost.manager().open({
          id: 'drawer-word',
          layer: 'drawer',
          element: wrap,
          onClose: () => {
            this._root = null;
          },
        });
      } else {
        root.appendChild(wrap);
        const main = document.getElementById('app-main');
        if (main) main.classList.add('is-scroll-locked');
      }
      this._root = wrap;
    }
  }

  global.AiduWordDetailDrawer = WordDetailDrawer;
})(typeof window !== 'undefined' ? window : globalThis);
