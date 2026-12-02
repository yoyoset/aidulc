/**
 * views/admin/books_section.js —— 「我的 → 书库与标签」(Rev.2 §3.3/§3.4-5, P2-6b/P2-7b)
 *
 * 服务端的书包是"可读成品"目录: 上传 / 清单 / 批量标签 / 删除。
 * 存储用量来自 `/api/v1/admin/storage` (真实目录体积, 共享 pack_dir 只计一次);
 * 批量标签走 `/api/v1/admin/books/batch-tags` (服务端单事务, 未知 id 全失败)。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function fmtTime(ms) {
    if (!ms) return '—';
    try {
      const d = new Date(Number(ms));
      const p = (n) => String(n).padStart(2, '0');
      return d.getFullYear() + '-' + p(d.getMonth() + 1) + '-' + p(d.getDate()) + ' ' + p(d.getHours()) + ':' + p(d.getMinutes());
    } catch (_) { return '—'; }
  }

  function fmtBytes(n) {
    const v = Number(n) || 0;
    if (v < 1024) return v + ' B';
    if (v < 1024 * 1024) return (v / 1024).toFixed(1) + ' KB';
    if (v < 1024 * 1024 * 1024) return (v / 1024 / 1024).toFixed(1) + ' MB';
    return (v / 1024 / 1024 / 1024).toFixed(2) + ' GB';
  }

  function api(path, options) {
    if (global.AiduAuth && AiduAuth.request) return AiduAuth.request(path, options);
    return Promise.resolve({ ok: false, error: '当前形态没有管理 API' });
  }

  class AdminBooksSection {
    constructor() {
      this._selected = new Set();
      this._tagVocab = [];
    }

    render(pane) {
      pane.innerHTML = '';
      this._selected = new Set();
      const wrap = el('div', 'settings-form');
      const head = el('div', 'prep-row');
      const upBtn = el('button', 'btn-small btn-primary', '上传书包 (.zip)');
      const reloadBtn = el('button', 'btn-small', '刷新');
      this._selectAllBtn = el('button', 'btn-small', '全选');
      this._batchBtn = el('button', 'btn-small', '批量标签');
      head.append(upBtn, reloadBtn, this._selectAllBtn, this._batchBtn);
      wrap.appendChild(el('div', 'settings-hint',
        '这里列出的就是手机上书架能看到的书。标签决定受限账户能否看到这本书。'));
      this._storageEl = el('div', 'settings-hint admin-storage-summary', '存储: 读取中…');
      wrap.append(this._storageEl, head);
      const list = el('div', 'admin-book-list');
      wrap.appendChild(list);
      pane.appendChild(wrap);

      const load = () => {
        list.innerHTML = '';
        this._selected.clear();
        this._paintBatchBtn();
        Promise.all([
          AiduLibraryService.list('product'),
          api('/api/v1/admin/storage'),
          api('/api/v1/admin/book-tags'),
        ]).then(([res, storage, tags]) => {
          if (!res.ok) {
            list.appendChild(el('div', 'global-error', '读取书包失败: ' + res.error));
            return;
          }
          this._paintStorage(storage);
          this._tagVocab = (tags && tags.ok && tags.data && tags.data.tags) || [];
          const sizes = new Map();
          if (storage && storage.ok && storage.data) {
            (storage.data.books || []).forEach((b) => sizes.set(b.id, b));
          }
          const rows = res.data || [];
          if (!rows.length) {
            list.appendChild(el('div', 'book-empty', '还没有书包。点上面的「上传书包」导入一个 .zip。'));
            return;
          }
          rows.sort((a, b) => (b.last_opened_at || 0) - (a.last_opened_at || 0));
          rows.forEach((b) => list.appendChild(this._row(b, sizes.get(b.id), load)));
        }).catch((e) => list.appendChild(el('div', 'global-error', '读取书包失败: ' + String(e))));
      };
      upBtn.onclick = () => {
        if (upBtn.disabled) return;
        upBtn.disabled = true;
        const orig = upBtn.textContent;
        upBtn.textContent = '上传中…';
        AiduLibraryService.importBook().then((res) => {
          if (!res.ok) { if (global.AiduToast) AiduToast.show('导入失败: ' + res.error, 'error'); return; }
          if (res.data && res.data.cancelled) return;
          if (global.AiduToast) AiduToast.show('书包已导入', 'success');
          load();
        }).catch((e) => {
          if (global.AiduToast) AiduToast.show('导入失败: ' + ((e && e.message) || e), 'error');
        }).finally(() => {
          upBtn.disabled = false;
          upBtn.textContent = orig;
        });
      };
      reloadBtn.onclick = load;
      this._selectAllBtn.onclick = () => {
        const boxes = list.querySelectorAll('button[data-book-id]');
        const allOn = Array.from(boxes).every((c) => c.getAttribute('aria-pressed') === 'true');
        boxes.forEach((c) => {
          this._setSelected(c, !allOn);
        });
        this._paintBatchBtn();
      };
      this._batchBtn.onclick = () => this._batch(load);
      load();
    }

    _paintStorage(storage) {
      if (!this._storageEl) return;
      if (!storage || !storage.ok || !storage.data) {
        this._storageEl.textContent = '存储: 读取失败 (不影响书架)';
        return;
      }
      const d = storage.data;
      const bits = ['书库占用 ' + fmtBytes(d.total_bytes)];
      if (d.disk_free_known) bits.push('磁盘剩余 ' + fmtBytes(d.disk_free_bytes));
      bits.push('共享书包目录 ' + (d.shared_pack_dirs || 0) + ' 个');
      this._storageEl.textContent = '存储: ' + bits.join(' · ');
    }

    _setSelected(btn, on) {
      btn.setAttribute('aria-pressed', on ? 'true' : 'false');
      btn.textContent = on ? '已选' : '选择';
      if (on) this._selected.add(btn.dataset.bookId);
      else this._selected.delete(btn.dataset.bookId);
    }

    _paintBatchBtn() {
      if (!this._batchBtn) return;
      this._batchBtn.textContent = this._selected.size ? '批量标签 (' + this._selected.size + ')' : '批量标签';
      this._batchBtn.disabled = this._selected.size === 0;
    }

    _row(book, size, reload) {
      const row = el('div', 'admin-book-row');
      // P3-3b: 用 44px 按钮做行选择 (原生 checkbox 触控面积只有 20px)。
      const cb = document.createElement('button');
      cb.className = 'btn-small admin-book-select';
      cb.type = 'button';
      cb.dataset.bookId = book.id;
      cb.setAttribute('aria-pressed', 'false');
      cb.setAttribute('aria-label', '选择《' + (book.title || book.id) + '》');
      cb.textContent = '选择';
      cb.onclick = () => {
        this._setSelected(cb, cb.getAttribute('aria-pressed') !== 'true');
        this._paintBatchBtn();
      };
      row.appendChild(cb);

      const info = el('div', 'admin-book-info');
      info.appendChild(el('div', 'admin-book-title', book.title || book.id));
      const bits = [Number(book.chapter_count || 0) + ' 章'];
      if (book.sentence_count) bits.push(Number(book.sentence_count) + ' 句');
      if (size) bits.push(fmtBytes(size.bytes));
      if (book.last_opened_at) bits.push('最近打开 ' + fmtTime(book.last_opened_at));
      info.appendChild(el('div', 'book-card-meta', bits.join(' · ')));
      const tags = Array.isArray(book.tags) ? book.tags : [];
      if (tags.length) {
        const chips = el('div', 'admin-book-tags');
        tags.forEach((t) => chips.appendChild(el('span', 'admin-book-tag', t)));
        info.appendChild(chips);
      }
      row.appendChild(info);

      const del = el('button', 'btn-small btn-danger', '删除');
      del.onclick = () => {
        if (!global.AiduModal) return;
        const modalOpts = {
          title: '删除《' + (book.title || book.id) + '》?',
          message: '会同时删除这本书的阅读进度、书签、摘录和相关生词出处, 且不能恢复。',
          confirmText: '删除',
          danger: true,
          checkboxLabel: '同时删除服务器上的书包文件',
          checkboxDefault: true,
          onConfirm: () => AiduLibraryService.remove(book.id, !!(modalOpts.checkboxRef && modalOpts.checkboxRef.checked)).then((r) => {
            if (!r.ok) throw new Error(r.error);
            if (global.AiduToast) AiduToast.show('已删除', 'info');
            reload();
          }),
        };
        AiduModal.confirm(modalOpts);
      };
      row.appendChild(del);
      return row;
    }

    _batch(reload) {
      if (!global.AiduModal || !this._selected.size) return;
      const ids = Array.from(this._selected);
      const form = el('div', 'settings-form');
      const opSel = document.createElement('select');
      opSel.className = 'prep-input';
      [['add', '添加标签'], ['remove', '移除标签'], ['replace', '替换为']].forEach(([v, label]) => {
        const o = document.createElement('option');
        o.value = v;
        o.textContent = label;
        opSel.appendChild(o);
      });
      const input = document.createElement('input');
      input.className = 'prep-input';
      input.placeholder = '标签, 用逗号分隔 (如 儿童, 分级A1)';
      const dl = document.createElement('datalist');
      dl.id = 'admin-tag-vocab';
      (this._tagVocab || []).forEach((t) => {
        const o = document.createElement('option');
        o.value = t.tag;
        dl.appendChild(o);
      });
      input.setAttribute('list', 'admin-tag-vocab');
      const warn = el('div', 'settings-hint admin-tag-warning');
      form.append(opSel, input, dl, warn);
      opSel.onchange = () => { this._paintWarn(warn, opSel.value); };
      this._paintWarn(warn, 'add');

      AiduModal.confirm({
        title: '批量修改 ' + ids.length + ' 本书的标签',
        message: '标签直接决定受限账户能否看到这些书。操作要么全部成功, 要么一本都不改。',
        body: form,
        confirmText: '应用',
        onConfirm: () => {
          const tags = input.value.split(',').map((s) => s.trim()).filter(Boolean);
          if (!tags.length && opSel.value !== 'remove') throw new Error('请填写至少一个标签');
          return api('/api/v1/admin/books/batch-tags', {
            method: 'POST',
            body: { op: opSel.value, ids, tags },
          }).then((r) => {
            if (!r.ok) throw new Error((r.error && (r.error.message || r.error)) || '批量标签失败');
            const d = r.data || {};
            if (global.AiduToast) {
              AiduToast.show('已更新 ' + (d.updated || 0) + ' 本书', 'success');
              if (opSel.value === 'remove') {
                AiduToast.show('移除标签后, 只允许这些标签的账户将看不到对应书。', 'info');
              }
            }
            reload();
          });
        },
      });
    }

    _paintWarn(node, op) {
      if (!node) return;
      node.textContent = op === 'remove'
        ? '移除后, 只允许这些标签的受限账户将看不到对应书目。'
        : op === 'replace'
          ? '替换会覆盖这些书原有的全部标签。'
          : '同一标签大小写不敏感去重; 已有标签不会重复添加。';
    }
  }

  global.AdminBooksSection = AdminBooksSection;
})(window);
