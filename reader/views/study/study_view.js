/**
 * views/study/study_view.js —— 独立学习域 (#/study)
 *
 * 「读归读, 学归学」: 阅读器只负责读与一键沉淀; 这里才是复习/回译/查找的场所。
 * 顶部语种胶囊只在账户配置了多门语言时出现 (单语种保持极简)。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  const LANG_LABEL = { en: 'EN', ja: 'JA', fr: 'FR', de: 'DE', es: 'ES', ko: 'KO', ru: 'RU' };

  class StudyView {
    constructor(store) {
      this.store = store;
      this.tab = 'vocab';
      this.lang = (global.AiduAuth && AiduAuth.primaryLang && AiduAuth.primaryLang()) || 'en';
      this.router = null;
      this.onOpenSource = null;
    }

    setRouter(router) {
      this.router = router;
    }

    cleanup() {
      this.container = null;
    }

    render(container) {
      this.container = container;
      container.innerHTML = '';
      const root = el('div', 'study-view');
      this.root = root;
      container.appendChild(root);

      const head = el('div', 'study-head');
      head.appendChild(el('h2', 'study-title', '学习'));
      const langs = (global.AiduAuth && AiduAuth.languages && AiduAuth.languages()) || ['en'];
      if (langs.length > 1) {
        const capsule = el('div', 'study-langs');
        langs.forEach((code) => {
          const b = el('button', 'study-lang' + (code === this.lang ? ' active' : ''), LANG_LABEL[code] || code.toUpperCase());
          b.onclick = () => {
            this.lang = code;
            this._paint();
          };
          capsule.appendChild(b);
        });
        head.appendChild(capsule);
      }
      const tabs = el('div', 'study-tabs');
      [['vocab', '词汇复习'], ['notes', '语料笔记']].forEach(([key, label]) => {
        const b = el('button', 'study-tab' + (this.tab === key ? ' active' : ''), label);
        b.onclick = () => { this.tab = key; this._paint(); };
        tabs.appendChild(b);
      });
      head.appendChild(tabs);
      root.appendChild(head);

      this.bodyEl = el('div', 'study-body');
      root.appendChild(this.bodyEl);
      this._paint();
    }

    _paint() {
      if (!this.root || !this.bodyEl) return;
      // 语种胶囊/Tab 的选中态
      this.root.querySelectorAll('.study-lang').forEach((b) => {
        const label = b.textContent;
        const code = Object.keys(LANG_LABEL).find((k) => LANG_LABEL[k] === label) || label.toLowerCase();
        b.classList.toggle('active', code === this.lang);
      });
      this.root.querySelectorAll('.study-tab').forEach((b) => {
        b.classList.toggle('active', b.textContent === (this.tab === 'vocab' ? '词汇复习' : '语料笔记'));
      });

      this.bodyEl.innerHTML = '';
      if (this.tab === 'vocab') {
        const panel = new VocabPanel({
          onStartReview: () => this.router && this.router.navigate('vocab'),
        });
        panel.setLang(this.lang);
        panel.render(this.bodyEl);
      } else {
        const panel = new NotesPanel({
          onOpenSource: (h) => this.onOpenSource && this.onOpenSource(h),
        });
        panel.load(this.lang).then(() => panel.render(this.bodyEl));
      }
    }
  }

  global.StudyView = StudyView;
})(window);
