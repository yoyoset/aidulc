/**
 * views/study/vocab_panel.js —— 学习中心 · 词汇复习 (SRS)
 *
 * 这里只做"概览 + 入口": 真正的翻卡复习仍是既有的 #/vocab 专注模式 (一套实现,
 * 不在学习中心重复写第二套评分逻辑)。面板提供: 今日待背、掌握度分布、全词表检索、
 * Anki CSV 导出、按语种切换。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  const STAGES = [
    ['new', '未学', 'stage-new'],
    ['learning', '学习中', 'stage-learning'],
    ['review', '复习中', 'stage-review'],
    ['mastered', '已掌握', 'stage-mastered'],
  ];

  class VocabPanel {
    constructor(opts) {
      this.opts = opts || {};
      this.entries = [];
      this.lang = (global.AiduAuth && AiduAuth.primaryLang && AiduAuth.primaryLang()) || 'en';
      this.query = '';
    }

    setLang(lang) {
      this.lang = lang || this.lang;
    }

    async load() {
      this._error = '';
      try {
        const res = await AiduDictionaryService.vocabAll('default', this.lang);
        if (!res || !res.ok) {
          this._error = (res && res.error) || '加载词汇失败';
          this.entries = [];
        } else {
          this.entries = res.data || [];
        }
      } catch (e) {
        this._error = (e && e.message) || '加载词汇失败';
        this.entries = [];
      }
      return this.entries;
    }

    render(container) {
      container.innerHTML = '';
      this.root = el('div', 'study-panel');
      container.appendChild(this.root);
      return this.load().then(() => this._paint());
    }

    _paint() {
      if (!this.root) return;
      this.root.innerHTML = '';
      if (this._error) {
        const box = el('div', 'global-error', this._error + ' ');
        const retry = el('button', 'btn-small', '重试');
        retry.type = 'button';
        retry.onclick = () => this.load().then(() => this._paint());
        box.appendChild(retry);
        this.root.appendChild(box);
        return;
      }
      const now = Date.now();
      let due = 0;
      const counts = { new: 0, learning: 0, review: 0, mastered: 0 };
      this.entries.forEach((e) => {
        counts[e.stage] = (counts[e.stage] || 0) + 1;
        if (global.AiduReviewCore && AiduReviewCore.classify) {
          const cls = AiduReviewCore.classify(e, now);
          if (cls === 'new' || cls === 'learning_due' || cls === 'review_due') due += 1;
        }
      });

      const head = el('div', 'study-summary');
      const dueCard = el('div', 'study-due-card');
      dueCard.appendChild(el('div', 'study-due-num', String(due)));
      dueCard.appendChild(el('div', 'study-due-label', '今日待背'));
      const start = el('button', 'btn-primary', due > 0 ? '开始复习' : '看看全词表');
      start.onclick = () => {
        if (this.opts.onStartReview) this.opts.onStartReview();
      };
      dueCard.appendChild(start);
      head.appendChild(dueCard);

      const dist = el('div', 'study-dist');
      STAGES.forEach(([key, label, cls]) => {
        const row = el('div', 'study-dist-row');
        row.appendChild(el('span', 'study-dist-label', label));
        const bar = el('div', 'study-dist-bar');
        const fill = el('div', 'study-dist-fill ' + cls);
        const total = this.entries.length || 1;
        fill.style.width = Math.round((counts[key] || 0) * 100 / total) + '%';
        bar.appendChild(fill);
        row.appendChild(bar);
        row.appendChild(el('span', 'study-dist-num', String(counts[key] || 0)));
        dist.appendChild(row);
      });
      head.appendChild(dist);
      this.root.appendChild(head);

      const tools = el('div', 'study-tools');
      const search = el('input', 'study-search');
      search.type = 'search';
      search.placeholder = '搜索单词 / 释义';
      search.value = this.query;
      search.oninput = () => { this.query = search.value; this._paintList(); };
      tools.appendChild(search);
      const exportBtn = el('button', 'btn-small', '导出 Anki CSV');
      exportBtn.onclick = () => this._exportCsv();
      tools.appendChild(exportBtn);
      this.root.appendChild(tools);

      this.listEl = el('div', 'study-word-list');
      this.root.appendChild(this.listEl);
      this._paintList();
    }

    _paintList() {
      if (!this.listEl) return;
      this.listEl.innerHTML = '';
      const q = this.query.trim().toLowerCase();
      const rows = this.entries
        .filter((e) => !q || String(e.word || '').toLowerCase().includes(q) || String(e.meaning || '').toLowerCase().includes(q))
        .slice(0, 300);
      if (!rows.length) {
        this.listEl.appendChild(el('div', 'study-empty', this.entries.length ? '没有匹配的词' : '还没有生词。阅读时点单词旁的「＋ 生词」就会收进来。'));
        return;
      }
      rows.forEach((e) => {
        const row = el('div', 'study-word');
        row.appendChild(el('span', 'study-word-head', e.word || e.lemma));
        row.appendChild(el('span', 'study-word-meaning', e.meaning || ''));
        const stage = STAGES.find((s) => s[0] === e.stage) || STAGES[0];
        row.appendChild(el('span', 'study-word-stage ' + stage[2], stage[1]));
        this.listEl.appendChild(row);
      });
    }

    _exportCsv() {
      const esc = (v) => '"' + String(v == null ? '' : v).replace(/"/g, '""') + '"';
      const lines = ['word,meaning,phonetic,context,stage'];
      this.entries.forEach((e) => {
        lines.push([e.word || e.lemma, e.meaning, e.phonetic, e.context, e.stage].map(esc).join(','));
      });
      const blob = new Blob(['\ufeff' + lines.join('\n')], { type: 'text/csv;charset=utf-8' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = 'aidulc-vocab-' + this.lang + '.csv';
      a.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      if (typeof AiduToast !== 'undefined') AiduToast.show('已导出 ' + this.entries.length + ' 个词', 'success');
    }
  }

  global.VocabPanel = VocabPanel;
})(window);
