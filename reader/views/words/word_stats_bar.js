/**
 * views/words/word_stats_bar.js —— 词库顶部频次统计条 (docs/03 §4)
 *
 * 默认只给 4 个数字卡 (总数/今日新加/今日点击/待复习), 点"展开统计详情"才显示
 * 近 7/30 天趋势与点击榜 —— 统计不该抢占词表主屏。数字卡本身就是 filter 快捷入口。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function kpi(label, value, filter, onFilter) {
    const card = el('button', 'words-kpi');
    card.type = 'button';
    card.appendChild(el('span', 'words-kpi-value', String(value)));
    card.appendChild(el('span', 'words-kpi-label', label));
    if (filter && onFilter) card.onclick = () => onFilter(filter);
    return card;
  }

  class WordsStatsBar {
    constructor(opts) {
      this.onFilter = (opts && opts.onFilter) || null;
      this.onBook = (opts && opts.onBook) || null;
      this.onSelectWord = (opts && opts.onSelectWord) || null;
      this.onRetry = (opts && opts.onRetry) || null;
      this._expanded = false;
      this._stats = null;
      this._root = null;
    }

    /** 数据到位后原地重绘 (展开状态保留)。 */
    render(container, stats) {
      this._stats = stats || null;
      const box = this._root || el('section', 'words-stats');
      box.innerHTML = '';
      const s = this._stats;
      if (!s) {
        box.appendChild(el('div', 'settings-hint', '统计加载中…'));
        if (box.parentNode !== container) container.appendChild(box);
        this._root = box;
        return;
      }
      if (s.error) {
        const err = el('div', 'words-stats-err');
        err.appendChild(el('span', 'settings-hint', '统计暂不可用 '));
        if (this.onRetry) {
          const btn = el('button', 'btn-small', '重试');
          btn.type = 'button';
          btn.onclick = () => this.onRetry();
          err.appendChild(btn);
        }
        box.appendChild(err);
        if (box.parentNode !== container) container.appendChild(box);
        this._root = box;
        return;
      }
      const row = el('div', 'words-kpi-row');
      row.appendChild(kpi('词库总数', s.total_words || 0, 'all', this.onFilter));
      row.appendChild(kpi('今日新加', s.added_today || 0, 'today', this.onFilter));
      row.appendChild(kpi('今日点击', s.clicks_today || 0, null, null));
      row.appendChild(kpi('待复习', s.due_count || 0, 'due', this.onFilter));
      box.appendChild(row);

      const more = el('button', 'btn-small words-stats-toggle', this._expanded ? '收起统计' : '展开统计详情');
      more.type = 'button';
      more.onclick = () => {
        this._expanded = !this._expanded;
        this.render(container, this._stats);
      };
      box.appendChild(more);
      if (this._expanded) box.appendChild(this._detail(s));

      // wrap.innerHTML 每次重建后, 旧节点已脱离文档: 必须重新挂到新容器
      if (box.parentNode !== container) container.appendChild(box);
      this._root = box;
    }

    _detail(s) {
      const wrap = el('div', 'words-stats-detail');
      const series = (s.daily_series || []).slice(-14);
      if (series.length) {
        wrap.appendChild(el('div', 'settings-section-title', '近 14 天'));
        const chart = el('div', 'words-chart');
        const max = Math.max(1, ...series.map((d) => (d.clicks || 0) + (d.added || 0)));
        series.forEach((d, i) => {
          const bar = el('div', 'words-chart-bar');
          const h = Math.round((((d.clicks || 0) + (d.added || 0)) / max) * 100);
          bar.style.height = Math.max(4, h) + '%';
          bar.title = d.day + ' · 点击 ' + (d.clicks || 0) + ' · 新增 ' + (d.added || 0);
          // 一屏一色: 只有当天柱用强调色, 其余用轨道底 (docs/06 页面 4)
          if (i === series.length - 1) bar.classList.add('is-today');
          chart.appendChild(bar);
        });
        wrap.appendChild(chart);
      }
      const top = s.top_clicked || [];
      if (top.length) {
        wrap.appendChild(el('div', 'settings-section-title', '点击最多'));
        const list = el('div', 'words-top-list');
        top.slice(0, 10).forEach((w) => {
          const row = el('button', 'words-top-item');
          row.type = 'button';
          row.appendChild(el('span', 'words-top-lemma', w.lemma));
          row.appendChild(el('span', 'words-top-count', '点 ' + (w.click_count || 0) + ' 次'));
          if (this.onSelectWord) row.onclick = () => this.onSelectWord(w);
          list.appendChild(row);
        });
        wrap.appendChild(list);
      }
      const books = s.by_book || [];
      if (books.length && this.onBook) {
        wrap.appendChild(el('div', 'settings-section-title', '按书分布'));
        books.forEach((b) => {
          const btn = el(
            'button',
            'btn-small words-book-chip',
            (b.book_title || b.book_key) + ' · ' + b.word_count + ' 词 / ' + b.click_count + ' 次'
          );
          btn.type = 'button';
          btn.onclick = () => this.onBook(b.book_key);
          wrap.appendChild(btn);
        });
      }
      const t = s.study_time_today_ms || {};
      const mins = (ms) => Math.round((ms || 0) / 60000);
      wrap.appendChild(
        el(
          'div',
          'settings-hint',
          '今日学习: 精读 ' + mins(t.read) + ' 分钟 · 跟读 ' + mins(t.shadow) +
            ' 分钟 · 听书 ' + mins(t.listen) + ' 分钟 · 连续 ' + (s.streak_days || 0) + ' 天'
        )
      );
      return wrap;
    }

    cleanup() {
      this._root = null;
    }
  }

  global.AiduWordsStatsBar = WordsStatsBar;
})(typeof window !== 'undefined' ? window : globalThis);
