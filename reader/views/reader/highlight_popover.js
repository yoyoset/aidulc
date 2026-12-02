/**
 * views/reader/highlight_popover.js —— 摘录面板与行内备注编辑器
 * 从 highlights.js 拆出 (H-05): 负责摘录列表面板、搜索/标签过滤、行内备注编辑；
 * 数据存储、选区捕获与导出协调留在 highlights.js。
 */
(function (global) {
  'use strict';

  function sortedItems(items, query, kindFilter) {
    const q = (query || '').trim().toLowerCase();
    let filtered = items;
    if (q) {
      filtered = filtered.filter((h) => (h.selected_text || '').toLowerCase().includes(q)
        || (h.note || '').toLowerCase().includes(q));
    }
    if (kindFilter && kindFilter !== 'all') {
      filtered = filtered.filter((h) => (h.kind || '') === kindFilter);
    }
    return filtered.slice().sort((a, b) => (a.chapter - b.chapter) || (a.sentence_index - b.sentence_index));
  }

  function appendKindOptions(select, tags, currentKind) {
    const noneOpt = document.createElement('option');
    noneOpt.value = '';
    noneOpt.textContent = '未分类';
    if (!currentKind) noneOpt.selected = true;
    select.appendChild(noneOpt);
    tags.forEach((t) => {
      const opt = document.createElement('option');
      opt.value = t.id;
      opt.textContent = t.label;
      if (currentKind === t.id) opt.selected = true;
      select.appendChild(opt);
    });
  }

  class HighlightPanel {
    constructor(host) {
      this.host = host;
      this.el = null;
      this._searchInput = null;
      this._kindFilter = null;
      this._tagManagerWrap = null;
    }

    isOpen() {
      return !!(this.el && this.el.parentNode);
    }

    close() {
      if (this.el && this.el.parentNode) this.el.parentNode.removeChild(this.el);
      this.el = null;
      this._searchInput = null;
      this._kindFilter = null;
      this._tagManagerWrap = null;
    }

    toggle() {
      if (this.isOpen()) {
        this.close();
        return;
      }
      const panel = document.createElement('div');
      panel.className = 'hl-panel';
      const head = this._buildHead(panel);
      const actions = this._buildActions();
      const list = document.createElement('div');
      list.className = 'hl-panel-list';
      const tagManagerWrap = this._buildTagManager(panel, list);
      const searchWrap = this._buildSearchWrap(panel, list);
      this._fillList(list, panel, '');
      this.host.loadVocabWords().then(() => {
        if (this.el === panel) this._fillList(list, panel, this._searchInput ? this._searchInput.value : '');
      });
      panel.append(head, actions, tagManagerWrap, searchWrap, list);
      document.body.appendChild(panel);
      this.el = panel;
      this._searchInput.focus();
    }

    _buildHead(panel) {
      const head = document.createElement('div');
      head.className = 'hl-panel-head';
      const title = document.createElement('span');
      title.textContent = '摘录 (' + this.host.items.length + ')';
      this._titleEl = title;
      const close = document.createElement('button');
      close.className = 'btn-small';
      close.textContent = '✕';
      close.setAttribute('aria-label', '关闭摘录面板');
      close.onclick = () => {
        if (this.el === panel) this.close();
        else panel.remove();
      };
      head.append(title, close);
      return head;
    }

    _buildActions() {
      const actions = document.createElement('div');
      actions.className = 'hl-panel-actions';
      const mkBtn = (label, title, onClick) => {
        const b = document.createElement('button');
        b.className = 'btn-small';
        b.textContent = label;
        if (title) b.title = title;
        b.onclick = (e) => { e.stopPropagation(); onClick(); };
        return b;
      };
      actions.append(
        mkBtn('导出 Markdown', '', () => this.host._export('md')),
        mkBtn('导出 HTML', '', () => this.host._export('html')),
        mkBtn('打印 / 存为 PDF', '打开系统打印对话框, 选"另存为 PDF"即可存成 PDF 文件(不是应用直接生成 PDF)', () => this.host._export('print')),
        mkBtn('管理标签', '', () => {
          if (this._tagManagerWrap) this._tagManagerWrap.hidden = !this._tagManagerWrap.hidden;
        }),
      );
      return actions;
    }

    _buildTagManager(panel, list) {
      const tagManagerWrap = this.host._tagStore.renderManagerPanel(() => {
        this._reconcileOrphanedTags();
        this._rebuildKindFilterOptions();
        this._fillList(list, panel, this._searchInput ? this._searchInput.value : '');
      });
      tagManagerWrap.hidden = true;
      this._tagManagerWrap = tagManagerWrap;
      return tagManagerWrap;
    }

    _buildSearchWrap(panel, list) {
      const searchWrap = document.createElement('div');
      searchWrap.className = 'hl-panel-search';
      const search = document.createElement('input');
      search.type = 'search';
      search.className = 'hl-search-input';
      search.placeholder = '搜索摘录原文 / 备注…';
      search.oninput = () => this._fillList(list, panel, search.value);
      this._searchInput = search;

      const kindFilter = document.createElement('select');
      kindFilter.className = 'hl-kind-filter';
      this._kindFilter = kindFilter;
      this._rebuildKindFilterOptions();
      kindFilter.onchange = () => this._fillList(list, panel, search.value);

      searchWrap.append(search, kindFilter);
      return searchWrap;
    }

    _reconcileOrphanedTags() {
      const validIds = new Set(this.host._tagStore.tags.map((t) => t.id));
      this.host.items.forEach((h) => {
        if (h.kind && !validIds.has(h.kind)) h.kind = '';
      });
    }

    _rebuildKindFilterOptions() {
      if (!this._kindFilter) return;
      const prevValue = this._kindFilter.value;
      this._kindFilter.innerHTML = '';
      const allOpt = document.createElement('option');
      allOpt.value = 'all';
      allOpt.textContent = '全部分类';
      this._kindFilter.appendChild(allOpt);
      appendKindOptions(this._kindFilter, this.host._tagStore.tags, '');
      this._kindFilter.value = prevValue;
    }

    _fillList(list, panel, query) {
      list.innerHTML = '';
      const kindFilter = this._kindFilter ? this._kindFilter.value : 'all';
      const sorted = sortedItems(this.host.items, query, kindFilter);
      if (!sorted.length) {
        list.appendChild(Object.assign(document.createElement('div'), {
          className: 'hl-panel-empty',
          textContent: this.host.items.length
            ? '没有匹配的摘录/备注/分类。'
            : '这里列出全部笔记。阅读时选中一段文字, 点"摘录"保存, 会出现在这里。',
        }));
        return;
      }
      sorted.forEach((h) => list.appendChild(this._buildRow(h, panel, list)));
    }

    _buildRow(h, panel, list) {
      const row = document.createElement('div');
      row.className = 'hl-row';
      const meta = document.createElement('div');
      meta.className = 'hl-row-meta';
      meta.textContent = `第 ${h.chapter + 1} 章 · 句 ${h.sentence_index + 1}`;
      meta.appendChild(this._buildKindSelect(h));

      const txt = document.createElement('div');
      txt.className = 'hl-row-text';
      txt.textContent = h.selected_text;
      row.append(meta, txt);

      const vocabHits = this.host._vocabHitsFor(h.selected_text);
      if (vocabHits.length) {
        const vocabEl = document.createElement('div');
        vocabEl.className = 'hl-row-vocab';
        vocabEl.textContent = `含 ${vocabHits.length} 个生词: ${vocabHits.join(', ')}`;
        row.appendChild(vocabEl);
      }
      if (h.note) {
        const noteEl = document.createElement('div');
        noteEl.className = 'hl-row-note';
        noteEl.textContent = '✎ ' + h.note;
        row.appendChild(noteEl);
      }
      this._appendRowButtons(row, h, panel, list);
      row.onclick = () => {
        this.host.deps.onJump(h.chapter, h.sentence_index);
        this.close();
      };
      return row;
    }

    _buildKindSelect(h) {
      const kindSelect = document.createElement('select');
      kindSelect.className = 'hl-kind-select' + (h.kind ? ' hl-kind-tagged' : '');
      appendKindOptions(kindSelect, this.host._tagStore.tags, h.kind || '');
      kindSelect.onclick = (e) => e.stopPropagation();
      kindSelect.onchange = (e) => {
        e.stopPropagation();
        const nextKind = kindSelect.value;
        const updated = { ...h, kind: nextKind, updated_at: Date.now() };
        this.host.saveHighlight(updated).then((r) => {
          if (!r.ok) {
            AiduToast.show('标记失败: ' + r.error, 'error');
            kindSelect.value = h.kind || '';
            return;
          }
          const idx = this.host.items.findIndex((x) => x.id === h.id);
          if (idx >= 0) this.host.items[idx] = updated;
          h.kind = nextKind;
          kindSelect.className = 'hl-kind-select' + (nextKind ? ' hl-kind-tagged' : '');
        });
      };
      return kindSelect;
    }

    _appendRowButtons(row, h, panel, list) {
      const noteBtn = document.createElement('button');
      noteBtn.className = 'btn-small hl-note-btn';
      noteBtn.textContent = h.note ? '改备注' : '加备注';
      noteBtn.onclick = (e) => {
        e.stopPropagation();
        this._editNote(h, noteBtn, () => {
          this._fillList(list, panel, this._searchInput ? this._searchInput.value : '');
        });
      };
      const del = document.createElement('button');
      del.className = 'btn-small btn-danger';
      del.textContent = '删除';
      del.onclick = (e) => {
        e.stopPropagation();
        if (del.disabled) return;
        del.disabled = true;
        this.host.deleteHighlight(h.id).then((r) => {
          if (!r.ok) { del.disabled = false; AiduToast.show('删除失败: ' + r.error, 'error'); return; }
          this.host.items = this.host.items.filter((x) => x.id !== h.id);
          if (this._titleEl) this._titleEl.textContent = '摘录 (' + this.host.items.length + ')';
          this.host.deps.onChanged && this.host.deps.onChanged();
          AiduToast.show('已删除摘录', 'info');
          this._fillList(list, panel, this._searchInput ? this._searchInput.value : '');
        }).catch((err) => {
          del.disabled = false;
          AiduToast.show('删除失败: ' + ((err && err.message) || err), 'error');
        });
      };
      row.append(noteBtn, del);
    }

    _editNote(h, btn, onSaved) {
      const textarea = document.createElement('textarea');
      textarea.className = 'hl-note-input';
      textarea.value = h.note || '';
      textarea.placeholder = '写下你为什么摘录这段…';
      const save = document.createElement('button');
      save.className = 'btn-small btn-primary';
      save.textContent = '保存';
      const wrap = document.createElement('div');
      wrap.className = 'hl-note-edit';
      wrap.append(textarea, save);
      btn.parentNode.insertBefore(wrap, btn);
      btn.style.display = 'none';
      textarea.focus();
      save.onclick = (e) => {
        e.stopPropagation();
        if (save.disabled) return;
        save.disabled = true;
        const updated = { ...h, note: textarea.value.trim(), updated_at: Date.now() };
        this.host.saveHighlight(updated).then((r) => {
          if (!r.ok) { save.disabled = false; AiduToast.show('备注保存失败: ' + r.error, 'error'); return; }
          const idx = this.host.items.findIndex((x) => x.id === h.id);
          if (idx >= 0) this.host.items[idx] = updated;
          AiduToast.show('备注已保存', 'success');
          onSaved && onSaved();
        }).catch((err) => {
          save.disabled = false;
          AiduToast.show('备注保存失败: ' + ((err && err.message) || err), 'error');
        });
      };
      textarea.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') { wrap.remove(); btn.style.display = ''; }
      });
    }
  }

  global.AiduHighlightPanel = HighlightPanel;
})(window);
