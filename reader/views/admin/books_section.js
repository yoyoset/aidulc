/**
 * views/admin/books_section.js —— 「我的 → 书包管理」(Rev.2 §3.3/§3.4-5, 2026-11-29)
 *
 * 服务端的书包是"可读成品"目录: 上传 / 清单 / 删除。没有"创建译本" —— 备料在
 * 别的机器上做。删除走 library_asset_service::delete_edition(已有单测锁定的级联
 * 删除), 不在这里另写 SQL。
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

  class AdminBooksSection {
    render(pane) {
      pane.innerHTML = '';
      const wrap = el('div', 'settings-form');
      const head = el('div', 'prep-row');
      const upBtn = el('button', 'btn-small btn-primary', '上传书包 (.zip)');
      const reloadBtn = el('button', 'btn-small', '刷新');
      head.append(upBtn, reloadBtn);
      wrap.appendChild(el('div', 'settings-hint',
        '这里列出的就是手机上书架能看到的书。删除会同时移除阅读进度/摘录/生词出处 (不可撤销)。'));
      wrap.appendChild(head);
      const list = el('div', 'admin-book-list');
      wrap.appendChild(list);
      pane.appendChild(wrap);

      const load = () => {
        list.innerHTML = '';
        AiduLibraryService.list('product').then((res) => {
          if (!res.ok) {
            list.appendChild(el('div', 'global-error', '读取书包失败: ' + res.error));
            return;
          }
          const rows = res.data || [];
          if (!rows.length) {
            list.appendChild(el('div', 'book-empty', '还没有书包。点上面的「上传书包」导入一个 .zip。'));
            return;
          }
          rows.sort((a, b) => (b.last_opened_at || 0) - (a.last_opened_at || 0));
          rows.forEach((b) => list.appendChild(this._row(b, load)));
        }).catch((e) => list.appendChild(el('div', 'global-error', '读取书包失败: ' + String(e))));
      };
      upBtn.onclick = () => {
        AiduLibraryService.importBook().then((res) => {
          if (!res.ok) { if (global.AiduToast) AiduToast.show('导入失败: ' + res.error, 'error'); return; }
          if (res.data && res.data.cancelled) return;
          if (global.AiduToast) AiduToast.show('书包已导入', 'success');
          load();
        });
      };
      reloadBtn.onclick = load;
      load();
    }

    _row(book, reload) {
      const row = el('div', 'admin-book-row');
      const info = el('div', 'admin-book-info');
      info.appendChild(el('div', 'admin-book-title', book.title || book.id));
      const bits = [Number(book.chapter_count || 0) + ' 章'];
      if (book.sentence_count) bits.push(Number(book.sentence_count) + ' 句');
      if (book.last_opened_at) bits.push('最近打开 ' + fmtTime(book.last_opened_at));
      info.appendChild(el('div', 'book-card-meta', bits.join(' · ')));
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
  }

  global.AdminBooksSection = AdminBooksSection;
})(window);
