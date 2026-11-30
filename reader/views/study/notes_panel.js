/**
 * views/study/notes_panel.js —— 学习中心 · 语料与笔记库
 *
 * 短语俚语 / 金句表达 / 语法母语 / 随笔 四类卡片, 全部来自阅读时的一键沉淀。
 * 关键性质 (G12): 卡片带书名/原句/译文快照 —— 原书从服务器删除后依然完整可复习。
 *
 * 「卡片自测」= 先只看中文/挖空原句, 想出来再翻开; 防"收藏夹吃灰"。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function webSync() {
    return !!(global.AiduSyncEngine && AiduSyncEngine.enabled && AiduSyncEngine.enabled());
  }

  function saveNote(h) {
    if (webSync()) return AiduSyncEngine.enqueue({ kind: 'highlight', data: h }).then(() => ({ ok: true, data: h }));
    return AiduBridge.invoke('highlights_save', { highlight: h });
  }

  function removeNote(h) {
    if (webSync()) {
      const at = Date.now();
      return AiduSyncEngine.enqueue({ kind: 'highlight_delete', data: { id: h.id, deleted_at: at } })
        .then(() => ({ ok: true, data: null }));
    }
    return AiduBridge.highlights.remove(h.id);
  }

  const CATEGORIES = [
    ['all', '全部'],
    ['idiom', '短语/俚语'],
    ['quote', '金句表达'],
    ['grammar', '语法母语'],
    ['note', '随笔'],
  ];

  class NotesPanel {
    constructor(opts) {
      this.opts = opts || {};
      this.rows = [];
      this.category = 'all';
      this.book = 'all';
      this.query = '';
      this.selfTest = false;
      this.revealed = new Set();
    }

    async load(lang) {
      this.lang = lang || null;
      const res = await AiduBridge.highlights.all(this.lang);
      this.rows = res && res.ok ? (res.data || []) : [];
      if (!this.rows.length && window.AiduOffline) {
        const u = global.AiduAuth && AiduAuth.user() ? AiduAuth.user().id : 'me';
        const mirror = await AiduOffline.loadMirror(u, 'highlights');
        this.rows = (mirror || []).filter((h) => !this.lang || !h.lang || h.lang === this.lang);
      }
      return this.rows;
    }

    render(container) {
      container.innerHTML = '';
      this.root = el('div', 'study-panel');
      container.appendChild(this.root);
      return this.load(this.lang).then(() => this._paint());
    }

    _paint() {
      if (!this.root) return;
      this.root.innerHTML = '';

      const filters = el('div', 'notes-filters');
      const catBar = el('div', 'notes-cats');
      CATEGORIES.forEach(([key, label]) => {
        const b = el('button', 'notes-cat' + (this.category === key ? ' active' : ''), label);
        b.onclick = () => { this.category = key; this._paint(); };
        catBar.appendChild(b);
      });
      filters.appendChild(catBar);

      const books = Array.from(new Set(this.rows.map((h) => h.book_key).filter(Boolean)));
      const bookSel = el('select', 'notes-book');
      const allOpt = el('option', null, '全部来源书籍');
      allOpt.value = 'all';
      bookSel.appendChild(allOpt);
      books.forEach((bk) => {
        const t = (this.rows.find((h) => h.book_key === bk && h.book_title) || {}).book_title || bk;
        const o = el('option', null, t);
        o.value = bk;
        bookSel.appendChild(o);
      });
      bookSel.value = this.book;
      bookSel.onchange = () => { this.book = bookSel.value; this._paint(); };
      filters.appendChild(bookSel);

      const search = el('input', 'notes-search');
      search.type = 'search';
      search.placeholder = '搜索原句 / 解释';
      search.value = this.query;
      search.oninput = () => { this.query = search.value; this._paintList(); };
      filters.appendChild(search);

      const testBtn = el('button', 'btn-small' + (this.selfTest ? ' active' : ''), this.selfTest ? '退出自测' : '卡片自测');
      testBtn.onclick = () => {
        this.selfTest = !this.selfTest;
        this.revealed.clear();
        this._paint();
      };
      filters.appendChild(testBtn);
      this.root.appendChild(filters);

      this.listEl = el('div', 'notes-list');
      this.root.appendChild(this.listEl);
      this._paintList();
    }

    _paintList() {
      if (!this.listEl) return;
      this.listEl.innerHTML = '';
      const q = this.query.trim().toLowerCase();
      const rows = this.rows
        .filter((h) => this.category === 'all' || h.category === this.category)
        .filter((h) => this.book === 'all' || h.book_key === this.book)
        .filter((h) => !q
          || String(h.selected_text || '').toLowerCase().includes(q)
          || String(h.context_sentence || '').toLowerCase().includes(q)
          || String(h.explanation || '').toLowerCase().includes(q)
          || String(h.translation || '').toLowerCase().includes(q))
        .sort((a, b) => (b.created_at || 0) - (a.created_at || 0));

      if (!rows.length) {
        this.listEl.appendChild(el('div', 'study-empty',
          '还没有语料笔记。阅读时选中短语/句子, 点「收短语/俚语」「收金句」「记语法」就会出现在这里。'));
        return;
      }
      rows.forEach((h) => this.listEl.appendChild(this._card(h)));
    }

    _card(h) {
      const card = el('div', 'note-card');
      const head = el('div', 'note-head');
      const cat = (CATEGORIES.find((c) => c[0] === h.category) || CATEGORIES[4])[1];
      head.appendChild(el('span', 'note-cat note-cat-' + (h.category || 'note'), cat));
      if (h.book_title || h.book_key) head.appendChild(el('span', 'note-source', h.book_title || h.book_key));
      if (h.srs_stage && h.srs_stage !== 'none') head.appendChild(el('span', 'note-srs', '复习中'));
      card.appendChild(head);

      const hidden = this.selfTest && !this.revealed.has(h.id);
      const text = el('div', 'note-text', hidden ? this._mask(h.selected_text) : (h.selected_text || ''));
      card.appendChild(text);

      if (hidden) {
        if (h.translation) card.appendChild(el('div', 'note-translation', h.translation));
        const reveal = el('button', 'btn-small', '翻开核对');
        reveal.onclick = () => { this.revealed.add(h.id); this._paintList(); };
        card.appendChild(reveal);
        return card;
      }

      if (h.translation) card.appendChild(el('div', 'note-translation', h.translation));
      if (h.explanation) card.appendChild(el('div', 'note-explain', h.explanation));

      const actions = el('div', 'note-actions');
      const jump = el('button', 'btn-small', '回到原书');
      jump.onclick = () => this.opts.onOpenSource && this.opts.onOpenSource(h);
      actions.appendChild(jump);

      const review = el('button', 'btn-small', h.srs_stage && h.srs_stage !== 'none' ? '移出复习' : '加入复习');
      review.onclick = async () => {
        const active = !(h.srs_stage && h.srs_stage !== 'none');
        const next = Object.assign({}, h, {
          srs_stage: active ? 'active' : 'none',
          next_review: active ? Date.now() : null,
          updated_at: Date.now(),
        });
        const res = await saveNote(next);
        if (!res.ok) { AiduToast.show('保存失败: ' + res.error, 'error'); return; }
        h.srs_stage = next.srs_stage;
        this._paintList();
        
      };
      actions.appendChild(review);

      const del = el('button', 'btn-small danger', '删除');
      del.onclick = () => {
        AiduModal.confirm({
          title: '删除这条笔记?',
          message: '删除会同步到其它设备 (其它设备下次联网时会一起移除)。',
          confirmText: '删除',
          danger: true,
          onConfirm: async () => {
            const at = Date.now();
            const res = await removeNote(h);
            if (!res.ok) { AiduToast.show('删除失败: ' + res.error, 'error'); return; }
            this.rows = this.rows.filter((x) => x.id !== h.id);
            this._paintList();
          },
        });
      };
      actions.appendChild(del);
      card.appendChild(actions);
      return card;
    }

    _mask(text) {
      const s = String(text || '');
      // 挖空: 保留每个词的首字母, 其余用 _ 代替 (比整句黑掉更容易回想)
      return s.replace(/[A-Za-zÀ-ÿ']{2,}/g, (w) => w[0] + '_'.repeat(Math.min(w.length - 1, 8)));
    }
  }

  global.NotesPanel = NotesPanel;
})(window);
