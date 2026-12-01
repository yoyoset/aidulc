/**
 * views/words/words_hub_view.js —— #/words 纯词库主页 (2.1 M3)
 *
 * 「没有歌单，就是词库」: 默认按服务端算好的「当前阅读优先」顺序展示, 只提供
 * 4 种排序 / 4 种筛选; 一键把当前列表交给背词执行器。
 *
 * 离线: 列表与统计都来自服务端接口, 断网时显示明确的错误 + 重试, 不显示空列表
 * (空列表会被误读成"词丢了")。离线词库镜像留给后续 WP, 不在这里假装可用。
 */
(function (global) {
  'use strict';

  const SORTS = [
    ['reading_priority', '当前阅读优先'],
    ['click_desc', '点击最多'],
    ['added_desc', '最近加入'],
    ['due_asc', '到期复习'],
  ];
  const FILTERS = [
    ['all', '全部'],
    ['current_book', '当前在读书'],
    ['today', '今日新加'],
    ['stubborn', '顽固词'],
  ];

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function lang() {
    if (global.AiduAuth && AiduAuth.primaryLang) return AiduAuth.primaryLang();
    return 'en';
  }

  class WordsHubView {
    constructor(store) {
      this.store = store;
      this._state = {
        sort: 'reading_priority',
        filter: 'all',
        bookKey: '',
        q: '',
        tab: 'words',
        items: [],
        total: 0,
        currentBook: '',
        currentBookTitle: '',
        loading: true,
        error: '',
      };
      this._container = null;
      this._stats = null;
      this._drawer = null;
      this._runner = null;
    }

    render(container) {
      this.cleanup();
      this._container = container;
      container.innerHTML = '';
      const wrap = el('div', 'words-view');
      this._wrap = wrap;
      container.appendChild(wrap);
      this._load();
    }

    _load() {
      const s = this._state;
      s.loading = true;
      s.error = '';
      this._paint();
      const params = {
        lang: lang(),
        sort: s.sort,
        filter: s.filter,
        q: s.q,
        book_key: s.bookKey,
        limit: 200,
      };
      Promise.all([AiduWordsService.list(params), AiduWordsService.stats(lang(), '30d')])
        .then(async ([list, stats]) => {
          s.offline = false;
          if (list && list.ok) {
            const d = list.data || {};
            s.items = d.items || [];
            s.total = d.total || s.items.length;
            s.currentBook = d.current_book_key || '';
            s.currentBookTitle = d.current_book_title || '';
          } else if (!(await this._loadOfflineMirror(s))) {
            s.error = (list && list.error) || '词库加载失败';
            s.items = [];
          }
          this._stats = stats && stats.ok ? stats.data : null;
          s.loading = false;
          this._paint();
        })
        .catch(async (e) => {
          s.loading = false;
          if (!(await this._loadOfflineMirror(s))) {
            s.error = '无法连接服务器: ' + String((e && e.message) || e);
          }
          this._paint();
        });
    }

    async _loadOfflineMirror(s) {
      if (!global.AiduOffline || !AiduOffline.loadMirror || !global.AiduWordSort) return false;
      const uid = (global.AiduAuth && AiduAuth.userId && AiduAuth.userId()) || 'me';
      const raw = await AiduOffline.loadMirror(uid, 'vocab').catch(() => []);
      if (!Array.isArray(raw) || !raw.length) return false;
      const now = Date.now();
      const d = new Date(now);
      const today = d.getFullYear() * 10000 + (d.getMonth() + 1) * 100 + d.getDate();
      const mapped = raw.map((v) => {
        const clicks = Number(v.click_count) || 0;
        const recent = Number(v.recent_clicks_7d) || 0;
        const nextRev = Number(v.next_review) || 0;
        const stage = v.stage || v.srs_stage || 'new';
        const due = AiduWordSort.isDue(stage, nextRev, now);
        return {
          lemma: v.lemma || v.word || '',
          lang: v.lang || 'en',
          phonetic: v.phonetic || '',
          brief_def: v.meaning || v.brief_def || '',
          example_sentence: v.context || v.example_sentence || '',
          source_book_key: v.edition_id || v.source_book_key || '',
          source_book_title: v.source_book_title || '',
          added_day: Number(v.added_day) || 0,
          created_at: Number(v.added_at || v.created_at) || 0,
          click_count: clicks,
          recent_clicks_7d: recent,
          play_count: Number(v.play_count) || 0,
          last_clicked_at: Number(v.last_clicked_at) || 0,
          in_current_book: false,
          priority_score: AiduWordSort.priorityScore(false, recent, clicks, due),
          srs_stage: stage,
          next_review: nextRev,
          ease_factor: Number(v.ease_factor) || 2.5,
        };
      });
      const filtered = AiduWordSort.filterItems(mapped, s.filter, today, s.q);
      s.items = AiduWordSort.sortItems(filtered, s.sort, now);
      s.total = s.items.length;
      s.offline = true;
      s.error = '';
      return true;
    }

    _paint() {
      const wrap = this._wrap;
      if (!wrap) return;
      wrap.innerHTML = '';
      wrap.appendChild(this._header());
      if (this._state.tab === 'notes') {
        wrap.appendChild(this._notesPanel());
        return;
      }
      if (global.AiduWordsStatsBar) {
        this._statsBar = this._statsBar || new AiduWordsStatsBar({
          onFilter: (f) => {
            this._state.filter = f;
            this._load();
          },
          onBook: (key) => {
            this._state.bookKey = key;
            this._load();
          },
        });
        this._statsBar.render(wrap, this._stats);
      }
      if (this._state.currentBookTitle) {
        const banner = el('div', 'words-current-book');
        banner.appendChild(el('span', null, '当前在读'));
        banner.appendChild(el('strong', null, this._state.currentBookTitle));
        wrap.appendChild(banner);
      }
      wrap.appendChild(this._controls());
      if (this._state.loading) {
        wrap.appendChild(el('div', 'settings-hint', '加载词库…'));
        return;
      }
      if (this._state.error) {
        const box = el('div', 'words-error');
        box.appendChild(el('div', null, this._state.error));
        const retry = el('button', 'btn-small', '重试');
        retry.type = 'button';
        retry.onclick = () => this._load();
        box.appendChild(retry);
        wrap.appendChild(box);
        return;
      }
      wrap.appendChild(this._list());
    }

    _header() {
      const head = el('header', 'words-header');
      const tabs = el('div', 'words-tabs');
      [['words', '词库'], ['notes', '语料 · 金句 · 语法']].forEach(([key, label]) => {
        const b = el('button', 'words-tab' + (this._state.tab === key ? ' is-active' : ''), label);
        b.type = 'button';
        b.onclick = () => {
          this._state.tab = key;
          this._paint();
        };
        tabs.appendChild(b);
      });
      head.appendChild(tabs);

      const start = el('button', 'words-start', '开始背词 (' + this._state.items.length + ')');
      start.type = 'button';
      start.disabled = !this._state.items.length;
      start.onclick = () => this._startRunner();
      head.appendChild(start);
      return head;
    }

    _controls() {
      const bar = el('div', 'words-controls');
      const select = el('select', 'words-sort');
      SORTS.forEach(([v, label]) => {
        const o = el('option', null, label);
        o.value = v;
        if (v === this._state.sort) o.selected = true;
        select.appendChild(o);
      });
      select.onchange = () => {
        this._state.sort = select.value;
        this._load();
      };
      bar.appendChild(select);

      FILTERS.forEach(([v, label]) => {
        const b = el('button', 'words-chip' + (this._state.filter === v ? ' is-active' : ''), label);
        b.type = 'button';
        b.onclick = () => {
          this._state.filter = v;
          this._load();
        };
        bar.appendChild(b);
      });

      const search = el('input', 'words-search');
      search.type = 'search';
      search.placeholder = '搜索词或释义';
      search.value = this._state.q;
      let t = null;
      search.oninput = () => {
        if (t) clearTimeout(t);
        t = setTimeout(() => {
          this._state.q = search.value.trim();
          this._load();
        }, 300);
      };
      bar.appendChild(search);

      if (this._state.bookKey) {
        const clear = el('button', 'btn-small', '清除按书筛选');
        clear.type = 'button';
        clear.onclick = () => {
          this._state.bookKey = '';
          this._load();
        };
        bar.appendChild(clear);
      }

      // 旧生词本仍保留: 词频清理/SRS 队列/批量导出这些维护动作新页没有等价物,
      // 直接砍掉入口会让现有用户"功能消失"; 给一条显式路径而不是静默重定向。
      const legacy = el('button', 'btn-small words-legacy', '经典生词本');
      legacy.type = 'button';
      legacy.title = '词频清理 / SRS 队列 / 批量导出';
      legacy.onclick = () => {
        if (this._router) this._router.navigate('vocab');
        else global.location.hash = '#/vocab';
      };
      bar.appendChild(legacy);
      return bar;
    }

    _list() {
      const items = this._state.items;
      if (!items.length) {
        const empty = el('div', 'words-empty');
        empty.appendChild(el('div', null, '这个词库里还没有词。'));
        empty.appendChild(el('div', 'settings-hint', '在阅读器里点词查释义, 会自动记录点击与例句。'));
        return empty;
      }
      const list = el('div', 'words-list');
      const grouped = this._state.sort === 'added_desc';
      let currentDay = null;
      items.forEach((w) => {
        if (grouped && w.added_day !== currentDay) {
          currentDay = w.added_day;
          list.appendChild(el('div', 'words-day', this._dayLabel(currentDay)));
        }
        list.appendChild(this._row(w));
      });
      return list;
    }

    _dayLabel(day) {
      if (!day) return '日期未知';
      const y = Math.floor(day / 10000);
      const m = Math.floor(day / 100) % 100;
      const d = day % 100;
      const now = new Date();
      const ymd = (dt) => dt.getFullYear() * 10000 + (dt.getMonth() + 1) * 100 + dt.getDate();
      if (day === ymd(now)) return '今天';
      // 用真实日历回退一天: 直接对 YYYYMMDD 做 today-1 会在月初/年初算出 20261200
      const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
      if (day === ymd(yesterday)) return '昨天';
      return y + ' 年 ' + m + ' 月 ' + d + ' 日';
    }

    _row(w) {
      const row = el('button', 'words-item');
      row.type = 'button';
      const main = el('div', 'words-item-main');
      main.appendChild(el('span', 'words-item-lemma', w.lemma));
      if (w.phonetic) main.appendChild(el('span', 'words-item-phonetic', w.phonetic));
      if (w.brief_def) main.appendChild(el('span', 'words-item-def', w.brief_def));
      row.appendChild(main);

      const side = el('div', 'words-item-side');
      if (w.in_current_book) side.appendChild(el('span', 'words-badge', '当前在读'));
      if (w.click_count) side.appendChild(el('span', 'words-click-badge', '点 ' + w.click_count + ' 次'));
      if (w.srs_stage === 'mastered') side.appendChild(el('span', 'words-badge is-mastered', '已掌握'));
      row.appendChild(side);

      if (w.example_sentence) {
        row.appendChild(el('div', 'words-item-quote', w.example_sentence));
      }
      row.onclick = () => this._openDetail(w);
      return row;
    }

    _openDetail(w) {
      if (!this._drawer) {
        this._drawer = new AiduWordDetailDrawer({
          onJump: (o) => {
            if (!o.book_key) return;
            this.store.set({ currentBook: { id: o.book_key, title: o.book_title || o.book_key } });
            this.store.set({ readerBackRoute: 'words' });
            if (typeof o.chapter === 'number' && o.chapter >= 0) {
              this.store.set({ vocabJump: { chapter: o.chapter, sentence: 0 } });
            }
            const hash = '#/reader?book=' + encodeURIComponent(o.book_key);
            if (global.AiduRouter && this._router) this._router.navigate('reader');
            else global.location.hash = hash;
          },
          onRemove: (word) => {
            AiduWordsService.remove(word.lang || lang(), word.lemma).then((r) => {
              if (!r.ok) {
                if (global.AiduToast) AiduToast.show('移除失败: ' + (r.error || ''), 'error');
                return;
              }
              if (this._drawer) this._drawer.close();
              this._load();
            });
          },
        });
      }
      this._drawer.open(w, []);
      AiduWordsService.occurrences(w.lang || lang(), w.lemma, 5).then((r) => {
        if (r && r.ok && this._drawer) this._drawer.open(w, (r.data && r.data.occurrences) || []);
      });
    }

    setRouter(router) {
      this._router = router;
    }

    _startRunner() {
      if (!global.AiduWordRunnerView) return;
      this._runner = new AiduWordRunnerView({
        items: this._state.items.slice(),
        lang: lang(),
        onExit: () => {
          this._runner = null;
          this._load();
        },
        onGraded: (w, g) => {
          if (g.key === 'again' || g.key === 'hard') {
            w.click_count = (w.click_count || 0) + 1;
          }
        },
      });
      const host = document.createElement('div');
      host.className = 'words-runner-host';
      document.body.appendChild(host);
      this._runner.onExit = () => {
        if (host.parentNode) host.parentNode.removeChild(host);
        this._runner = null;
        this._load();
      };
      this._runner.render(host);
    }

    _notesPanel() {
      const box = el('div', 'words-notes');
      const head = el('div', 'words-notes-head');
      const quiz = el('button', 'btn-primary', '开始遮盖自测');
      quiz.type = 'button';
      quiz.onclick = () => {
        if (!global.AiduNotesQuizView) return;
        new AiduNotesQuizView({ rows: (this._notes && this._notes.rows) || [] }).open();
      };
      head.appendChild(quiz);
      box.appendChild(head);

      if (!global.NotesPanel) {
        box.appendChild(el('div', 'settings-hint', '学习台组件未加载, 无法展示语料库。'));
        return box;
      }
      const host = el('div', 'words-notes-body');
      box.appendChild(host);
      // 复用学习台同一份语料面板 (分类/按书筛选/挖空自测都在里面), 不复制第二套
      this._notes = new NotesPanel();
      Promise.resolve(this._notes.render(host)).catch(() => {
        host.textContent = '语料加载失败 (网络/会话异常), 稍后重试';
      });
      return box;
    }

    cleanup() {
      if (this._runner) this._runner.close();
      if (this._drawer) this._drawer.close();
      if (this._statsBar && this._statsBar.cleanup) this._statsBar.cleanup();
      this._wrap = null;
      this._container = null;
      this._runner = null;
    }
  }

  global.WordsHubView = WordsHubView;
})(typeof window !== 'undefined' ? window : globalThis);
