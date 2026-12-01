/**
 * views/reader/reader_stats_popover.js —— 阅读统计弹窗与今日时长加载 (H-07)
 */
(function (global) {
  'use strict';

  function loadToday(view) {
    if (!view.todayEl || !view.bookId) return;
    AiduReadingService.stats(view.bookId, 1).then((res) => {
      const d = (res.ok && res.data) || {};
      const mins = Math.floor((d.today_ms || 0) / 60000);
      view.todayEl.textContent = mins > 0 ? `今日 ${mins} 分钟` : '';
    });
  }

  function showPanel(view) {
    const existing = document.getElementById('rd-stats-panel');
    if (existing) { existing.remove(); return; }
    const panel = document.createElement('div');
    panel.id = 'rd-stats-panel';
    panel.className = 'hl-panel';
    const head = document.createElement('div');
    head.className = 'hl-panel-head';
    const title = document.createElement('span');
    title.textContent = '本周阅读';
    const close = document.createElement('button');
    close.className = 'btn-small';
    close.textContent = '✕';
    close.setAttribute('aria-label', '关闭');
    close.onclick = () => panel.remove();
    head.append(title, close);
    const body = document.createElement('div');
    body.className = 'hl-panel-list';
    body.textContent = '加载中…';
    panel.append(head, body);
    if (global.AiduOverlayHost) global.AiduOverlayHost.mount(panel, 'drawer');
    else document.body.appendChild(panel);
    AiduReadingService.stats(view.bookId, 7).then((res) => renderBars(body, res));
  }

  function renderBars(body, res) {
    body.innerHTML = '';
    const d = (res.ok && res.data) || {};
    const days = d.days || [];
    const today = Math.floor(Date.now() / 86400000);
    const bars = [];
    for (let i = 6; i >= 0; i--) {
      const day = today - i;
      const hit = days.find((x) => x.day === day);
      bars.push({ day, ms: hit ? hit.ms : 0 });
    }
    const max = Math.max(1, ...bars.map((b) => b.ms));
    const chart = document.createElement('div');
    chart.className = 'vocab-chart';
    bars.forEach((b) => {
      const bar = document.createElement('div');
      bar.className = 'vocab-chart-bar';
      const mins = Math.round(b.ms / 60000);
      bar.style.height = Math.max(2, Math.round((b.ms / max) * 42)) + 'px';
      bar.title = new Date(b.day * 86400000).toLocaleDateString() + ' ' + mins + ' 分钟';
      chart.appendChild(bar);
    });
    body.appendChild(chart);
    const total = Math.round(bars.reduce((s, b) => s + b.ms, 0) / 60000);
    const totalEl = document.createElement('div');
    totalEl.className = 'preview-meta';
    totalEl.textContent = `本周共读 ${total} 分钟`;
    body.appendChild(totalEl);
  }

  global.AiduReaderStats = { loadToday, showPanel };
})(window);
