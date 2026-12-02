/**
 * views/reader/highlights.js —— 摘录标注 (M7 R16/R17): 选中文字 → "摘录" → 句块标记+
 * 面板与备注编辑在 highlight_popover.js，导出在 highlights_export.js，AI 精析在 highlight_ai.js。
 */
(function (global) {
  'use strict';

  function currentUser() {
    return global.AiduUserService ? AiduUserService.currentId() : 'me';
  }

  function webSync() {
    return !!(global.AiduSyncEngine && AiduSyncEngine.enabled && AiduSyncEngine.enabled());
  }

  function wordTokens(text) {
    return (text || '').match(/[A-Za-z']+/g) || [];
  }

  class ReaderHighlights {
    constructor(deps) {
      this.deps = deps;
      this.items = [];
      this._btn = null;
      this._vocabSet = null;
      this._tagStore = new HighlightTagsStore(currentUser());
      this._panelMgr = global.AiduHighlightPanel ? new global.AiduHighlightPanel(this) : null;
      this._onMouseUp = (e) => this._onSelection(e);
      this._onMouseDown = (e) => this._onClickAway(e);
      this._onTouchEnd = (e) => setTimeout(() => this._onSelection(e), 60);
      this._onTouchStart = (e) => this._onClickAway(e);
      this._selTimer = null;
      this._onSelectionChange = () => {
        if (this._selTimer) clearTimeout(this._selTimer);
        this._selTimer = setTimeout(() => this._onSelection(), 200);
      };
      this._onScroll = () => this._hideButton();
    }

    saveHighlight(h) {
      if (webSync()) return AiduSyncEngine.enqueue({ kind: 'highlight', data: h }).then(() => ({ ok: true, data: h }));
      return AiduBridge.highlights.save(h);
    }

    deleteHighlight(id) {
      if (webSync()) {
        return AiduSyncEngine.enqueue({ kind: 'highlight_delete', data: { id, deleted_at: Date.now() } })
          .then(() => ({ ok: true, data: null }));
      }
      return AiduBridge.highlights.remove(id, currentUser());
    }

    _container() {
      const c = this.deps.getContainer && this.deps.getContainer();
      return c || document;
    }

    async loadVocabWords() {
      const profileId = this.deps.getProfileId ? this.deps.getProfileId() : 'default';
      const res = await global.AiduDictionaryService.vocabAll(profileId);
      const set = new Set();
      if (res && res.ok && Array.isArray(res.data)) {
        res.data.forEach((v) => {
          if (v.word) set.add(v.word.toLowerCase());
          if (v.lemma) set.add(v.lemma.toLowerCase());
        });
      }
      this._vocabSet = set;
    }

    _vocabHitsFor(selectedText) {
      if (!this._vocabSet || !this._vocabSet.size) return [];
      const seen = new Set();
      const hits = [];
      wordTokens(selectedText).forEach((w) => {
        const lower = w.toLowerCase();
        if (this._vocabSet.has(lower) && !seen.has(lower)) {
          seen.add(lower);
          hits.push(w);
        }
      });
      return hits;
    }

    async load(bookKey) {
      this.bookKey = bookKey;
      const res = await AiduBridge.highlights.list(bookKey, currentUser());
      this.items = (res.ok && Array.isArray(res.data)) ? res.data : [];
      return this.items;
    }

    itemsForChapter(chapterIndex) {
      return this.items.filter((h) => h.chapter === chapterIndex);
    }

    attach() {
      document.addEventListener('mouseup', this._onMouseUp);
      document.addEventListener('mousedown', this._onMouseDown);
      document.addEventListener('touchend', this._onTouchEnd, { passive: true });
      document.addEventListener('touchstart', this._onTouchStart, { passive: true });
      document.addEventListener('selectionchange', this._onSelectionChange);
      document.addEventListener('scroll', this._onScroll, { passive: true });
      this._tagStore.load();
    }

    detach() {
      if (this._selTimer) { clearTimeout(this._selTimer); this._selTimer = null; }
      document.removeEventListener('mouseup', this._onMouseUp);
      document.removeEventListener('mousedown', this._onMouseDown);
      document.removeEventListener('touchend', this._onTouchEnd);
      document.removeEventListener('touchstart', this._onTouchStart);
      document.removeEventListener('selectionchange', this._onSelectionChange);
      document.removeEventListener('scroll', this._onScroll);
      this._hideButton();
      if (this._panelMgr) this._panelMgr.close();
    }

    _onClickAway(e) {
      if (this._btn && e && e.target && this._btn.contains(e.target)) return;
      this._hideButton();
    }

    _onSelection(e) {
      const root = this._container();
      if (root !== document && e && e.target && !root.contains(e.target)) return;
      const sel = window.getSelection && window.getSelection();
      if (!sel || sel.isCollapsed || !sel.toString().trim()) { this._hideButton(); return; }
      const block = this._blockFromSelection(sel);
      if (!block) { this._hideButton(); return; }
      const range = sel.getRangeAt(0);
      const rect = range.getBoundingClientRect();
      let segs = [];
      block.querySelectorAll('.bubble[data-seg-idx]').forEach((t) => {
        const idx = parseInt(t.dataset.segIdx, 10);
        if (!Number.isNaN(idx) && range.intersectsNode(t)) segs.push(idx);
      });
      const segRange = segs.length ? { start: Math.min(...segs), end: Math.max(...segs) } : null;
      this._showButton(rect, block, sel.toString().trim(), segRange);
    }

    _blockFromSelection(sel) {
      const node = sel.anchorNode && sel.anchorNode.parentElement;
      return node ? node.closest('.atomic-block') : null;
    }

    _showButton(rect, block, text, segRange) {
      this._hideButton();
      const bar = document.createElement('div');
      bar.className = 'hl-tool hl-capture-bar';
      bar.style.top = (rect.bottom + 6) + 'px';
      bar.style.left = rect.left + 'px';
      const make = (label, category, cls) => {
        const b = document.createElement('button');
        b.className = 'hl-capture-btn' + (cls ? ' ' + cls : '');
        b.textContent = label;
        b.onclick = (e) => {
          e.stopPropagation();
          this._save(block, text, segRange, rect, category);
        };
        bar.appendChild(b);
        return b;
      };
      make('收短语/俚语', 'idiom');
      make('收金句', 'quote');
      make('记语法', 'grammar');
      make('写批注', 'note');
      if (global.AiduAuth && AiduAuth.isWeb && AiduAuth.isWeb()) {
        const ai = make('AI 精析', null, 'hl-capture-ai');
        if (global.AiduIcons) global.AiduIcons.setButton(ai, 'sparkle', 'AI 精析', { size: 14 });
        ai.onclick = (e) => {
          e.stopPropagation();
          this._aiAnalyze(ai, block, text, rect);
        };
      }
      document.body.appendChild(bar);
      const vw = window.innerWidth || 375;
      const vh = window.innerHeight || 667;
      const bw = bar.offsetWidth || 240;
      const bh = bar.offsetHeight || 40;
      const left = Math.max(8, Math.min(rect.left, vw - bw - 8));
      let top = rect.bottom + 6;
      if (top + bh > vh - 8) top = Math.max(8, rect.top - bh - 6);
      bar.style.left = left + 'px';
      bar.style.top = top + 'px';
      this._btn = bar;
    }

    _hideButton() {
      if (this._btn && this._btn.parentNode) this._btn.parentNode.removeChild(this._btn);
      this._btn = null;
    }

    _save(block, text, segRange, rect, category) {
      const index = parseInt(block.dataset.index, 10);
      if (Number.isNaN(index)) return;
      const now = Date.now();
      const h = {
        id: 'hl-' + now + '-' + Math.random().toString(36).slice(2, 6),
        user_id: currentUser(),
        book_key: this.deps.bookKey(),
        chapter: this.deps.getChapterIndex(),
        sentence_index: index,
        selected_text: text.slice(0, 500),
        note: '',
        start_seg: segRange ? segRange.start : null,
        end_seg: segRange ? segRange.end : null,
        kind: '',
        lang: this._lang(),
        category: category || 'note',
        context_sentence: (block.textContent || '').trim().slice(0, 1000),
        translation: '',
        explanation: '',
        book_title: this.deps.getBookTitle ? (this.deps.getBookTitle() || '') : '',
        srs_stage: 'none',
        next_review: null,
        created_at: now,
        updated_at: now,
      };
      this.saveHighlight(h).then((r) => {
        if (!r.ok) { this._hideButton(); AiduToast.show('保存失败: ' + r.error, 'error'); return; }
        this.items.push(h);
        this._markBlock(block, h);
        this.deps.onChanged && this.deps.onChanged();
        const label = category === 'idiom' ? '已收进短语/俚语' : category === 'quote' ? '已收进金句' : category === 'grammar' ? '已记进语法' : '已保存笔记';
        AiduToast.show(label + '（学习中心可复习）', 'success');
        this._hideButton();
      }).catch((e) => {
        this._hideButton();
        AiduToast.show('保存失败: ' + ((e && e.message) || e), 'error');
      });
    }

    _lang() {
      if (this.deps.getLang) {
        const l = this.deps.getLang();
        if (l) return String(l).toLowerCase();
      }
      if (global.AiduAuth && AiduAuth.isWeb && AiduAuth.isWeb()) return AiduAuth.primaryLang();
      return 'en';
    }

    async _aiAnalyze(btn, block, text) {
      if (btn.disabled) return;
      btn.disabled = true;
      btn.textContent = '分析中…';
      const lang = this._lang();
      const snap = {
        bookKey: this.deps.bookKey(),
        chapter: this.deps.getChapterIndex(),
        sentenceIndex: parseInt(block.dataset.index, 10) || 0,
        contextSentence: (block.textContent || '').trim().slice(0, 1000),
        bookTitle: this.deps.getBookTitle ? (this.deps.getBookTitle() || '') : '',
      };
      try {
        const card = await global.AiduHighlightAI.analyze(this.deps, lang, block, text);
        if (!card) return;
        const h = global.AiduHighlightAI.buildCard(this.deps, lang, block, text, card, currentUser(), snap);
        const save = await this.saveHighlight(h);
        if (!save.ok) { AiduToast.show('保存失败: ' + save.error, 'error'); return; }
        this.items.push(h);
        if (snap.chapter === this.deps.getChapterIndex() && snap.bookKey === this.deps.bookKey()) {
          this._markBlock(block, h);
        }
        this.deps.onChanged && this.deps.onChanged();
        this._hideButton();
        AiduToast.show('AI 已精析并存入学习中心', 'success');
      } catch (e) {
        AiduToast.show('AI 精析失败: ' + ((e && e.message) || e), 'error');
      } finally {
        btn.disabled = false;
        if (global.AiduIcons) global.AiduIcons.setButton(btn, 'sparkle', 'AI 精析', { size: 14 });
        else btn.textContent = '✨ AI 精析';
      }
    }

    _markBlock(block, h) {
      block.classList.add('highlighted');
      if (h.start_seg != null && h.end_seg != null) {
        for (let i = h.start_seg; i <= h.end_seg; i++) {
          const t = block.querySelector(`.bubble[data-seg-idx="${i}"]`);
          if (t) t.classList.add('hl-span');
        }
      }
    }

    togglePanel() {
      if (this._panelMgr) this._panelMgr.toggle();
    }

    _exportGroups() {
      return HighlightsExport.buildGroups(this.items, {
        labelForKind: (k) => this._tagStore.labelFor(k),
        vocabHitsFor: (t) => this._vocabHitsFor(t),
      });
    }

    _export(kind) {
      return HighlightsExport.run(kind, {
        items: this.items,
        bookKey: () => this.deps.bookKey(),
        labelForKind: (k) => this._tagStore.labelFor(k),
        vocabHitsFor: (t) => this._vocabHitsFor(t),
      });
    }
  }

  global.ReaderHighlights = ReaderHighlights;
})(window);
