/**
 * views/library/book_detail_drawer.js —— 书详情抽屉 (P2-5b)
 *
 * 只读信息 + 离线操作; 不出现管理动作 (删除/改标签/导出是 admin 模块)。
 * 用 AiduModal 的 body 通道复用同一套对话框 (遮罩/Esc/焦点), 不再造第二套浮层。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function mb(n) {
    const v = Number(n || 0);
    if (v <= 0) return '—';
    if (v >= 1024 * 1024 * 1024) return (v / 1073741824).toFixed(2) + ' GB';
    if (v >= 1024 * 1024) return (v / 1048576).toFixed(1) + ' MB';
    return Math.round(v / 1024) + ' KB';
  }

  function duration(sec) {
    const n = Number(sec || 0);
    if (n <= 0) return '—';
    const h = Math.floor(n / 3600);
    const m = Math.round((n % 3600) / 60);
    return (h ? h + ' 小时 ' : '') + m + ' 分钟';
  }

  function timeText(ms) {
    if (!ms) return '未读过';
    try {
      const d = new Date(Number(ms));
      return d.toLocaleDateString() + ' ' + d.toLocaleTimeString().slice(0, 5);
    } catch (_) { return '—'; }
  }

  function progressText(book) {
    const chapter = Number(book.reading_chapter || 0);
    const total = Number(book.chapter_count || 0);
    if (!chapter && !book.last_opened_at) return '未开始';
    if (total && chapter >= total) return '已读完';
    if (total) return '第 ' + Math.max(1, chapter) + ' / ' + total + ' 章';
    return chapter ? '第 ' + chapter + ' 章' : '未开始';
  }

  function row(label, value) {
    const r = el('div', 'book-detail-row');
    r.append(el('span', 'book-detail-label', label), el('span', 'book-detail-value', value));
    return r;
  }

  /**
   * @param {object} book catalog 条目
   * @param {object} opts { cached, offline, onOpen, onDownload, onRelease }
   */
  function open(book, opts) {
    const o = opts || {};
    const body = el('div', 'book-detail');
    const bits = [];
    bits.push(row('作者', book.author || '未提供'));
    bits.push(row('语种', (book.source_language || 'en').toUpperCase() + ' → ' + (book.target_language || 'zh-CN')));
    bits.push(row('标签', Array.isArray(book.tags) && book.tags.length ? book.tags.join('、') : '无'));
    bits.push(row('章节', Number(book.chapter_count || 0) + ' 章' + (book.sentence_count ? ' · ' + Number(book.sentence_count) + ' 句' : '')));
    bits.push(row('音频', duration(book.audio_seconds) + (book.aac_status ? ' · AAC ' + book.aac_status : '')));
    bits.push(row('服务器体积', mb(book.pack_size_bytes)));
    bits.push(row('进度', progressText(book) + (book.reading_time_ms ? ' · 已读 ' + Math.round(book.reading_time_ms / 60000) + ' 分钟' : '')));
    bits.push(row('最近打开', timeText(book.last_opened_at)));
    const cachedLabel = o.cached
      ? (o.cached.status === 'ready' || !o.cached.status ? '已缓存 ' + mb(o.cached.bytes) : '部分缓存 ' + mb(o.cached.bytes))
      : (o.offline ? '未缓存 (离线时不可打开)' : '未缓存');
    bits.push(row('离线', cachedLabel));
    if (book.content_sha256) bits.push(row('内容校验', String(book.content_sha256).slice(0, 16) + '…'));
    bits.forEach((b) => body.appendChild(b));

    const actions = el('div', 'book-detail-actions');
    if (o.onDownload) {
      const dl = el('button', 'btn-small', o.cached ? '重新下载' : '离线下载');
      dl.onclick = () => { dl.disabled = true; Promise.resolve(o.onDownload()).finally(() => { dl.disabled = false; }); };
      actions.appendChild(dl);
    }
    if (o.cached && o.onRelease) {
      const rm = el('button', 'btn-small btn-danger', '释放本机缓存');
      rm.onclick = () => {
        const doRelease = () => {
          rm.disabled = true;
          return Promise.resolve(o.onRelease()).then(() => {
            if (m && m.close) m.close();
          }).finally(() => { rm.disabled = false; });
        };
        if (global.AiduModal && AiduModal.confirm) {
          AiduModal.confirm({
            standalone: true,
            title: '释放本机缓存?',
            message: '仅删除本机离线缓存的音频与章节，不会删除服务器上的书。',
            confirmText: '释放',
            danger: true,
            onConfirm: doRelease,
          });
        } else {
          doRelease();
        }
      };
      actions.appendChild(rm);
    }
    body.appendChild(actions);

    const openBtn = o.offline && !o.cached ? null : '开始阅读';
    const m = global.AiduModal.confirm({
      title: book.title || book.id,
      message: '',
      body,
      confirmText: openBtn || '关闭',
      cancelText: '关闭',
      onConfirm: openBtn && o.onOpen ? () => { o.onOpen(book); m.close(); } : null,
    });
  }

  global.AiduBookDetail = { open };
})(typeof window !== 'undefined' ? window : globalThis);
