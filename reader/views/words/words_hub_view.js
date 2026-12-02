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
    ['due', '待复习'],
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
        limit: 200,
        items: [],
        total: 0,
        currentBook: '',
        currentBookTitle: '',
        selectedWord: null,
        selectedOccurrences: [],
        loading: true,
        error: '',
      };
      this._container = null;
      this._stats = null;
      this._drawer = null;
      this._drawerToken = 0;
      this._runner = null;
      this._runnerHost = null;
    }

    render(container) {
      this.cleanup();
      this._container = container;
      container.innerHTML = '';
      const wrap = el('div', 'words-view');
      this._wrap = wrap;
      this._headerHost = el('div', 'words-header-host');
      this._statsHost = el('div', 'words-stats-host');
      this._bannerHost = el('div', 'words-banner-host');
      this._controlsHost = el('div', 'words-controls-host');
      this._controlsHost.appendChild(this._controls());
      this._contentHost = el('div', 'words-content-host');
      wrap.append(this._headerHost, this._statsHost, this._bannerHost, this._controlsHost, this._contentHost);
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
        limit: s.limit || 200,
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
            if (s.items.length && (!s.selectedWord || !s.items.some((x) => x.lemma === s.selectedWord.lemma))) {
              s.selectedWord = s.items[0];
              s.selectedOccurrences = [];
            } else if (!s.items.length) {
              s.selectedWord = null;
            }
          } else if (!(await this._loadOfflineMirror(s))) {
            s.error = (list && list.error) || '词库加载失败';
            s.items = [];
          }
          this._stats = (stats && stats.ok && stats.data) ? stats.data : { error: true };
          s.loading = false;
          this._paint();
        })
        .catch(async (e) => {
          s.loading = false;
          this._stats = { error: true };
          if (!(await this._loadOfflineMirror(s))) {
            s.error = '无法连接服务器: ' + String((e && e.message) || e);
          }
          this._paint();
        });
    }

    async _loadOfflineMirror(s) {
      if (!global.AiduOffline || !AiduOffline.loadMirror || !global.AiduWordSort) return false;
      const u = global.AiduAuth && AiduAuth.user && AiduAuth.user();
      const uid = (u && u.id) || (global.AiduAuth && AiduAuth.userId && AiduAuth.userId()) || 'me';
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
        const item = {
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
          srs_stage: stage,
          next_review: nextRev,
          ease_factor: Number(v.ease_factor) || 2.5,
        };
        item.is_due = AiduWordSort.isDue(item, now);
        item.priority_score = AiduWordSort.priorityScore(item);
        return item;
      });
      let filtered = AiduWordSort.filterItems(mapped, s.filter, { today, now, q: s.q });
      if (s.q) {
        const q = String(s.q).toLowerCase();
        filtered = filtered.filter((it) =>
          String(it.lemma || '').toLowerCase().includes(q)
          || String(it.brief_def || '').toLowerCase().includes(q));
      }
      s.items = AiduWordSort.sortItems(filtered, s.sort, now);
      s.total = s.items.length;
      s.offline = true;
      s.error = '';
      return true;
    }

    _paint() {
      const wrap = this._wrap;
      if (!wrap) return;
      this._headerHost.innerHTML = '';
      this._headerHost.appendChild(this._header());
      const isNotes = this._state.tab === 'notes';
      this._statsHost.hidden = isNotes;
      this._bannerHost.hidden = isNotes;
      this._controlsHost.hidden = isNotes;
      this._contentHost.innerHTML = '';
      if (isNotes) {
        this._contentHost.appendChild(this._notesPanel());
        return;
      }
      this._syncControls();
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
          onSelectWord: (w) => {
            const hit = this._state.items.find((x) => x.lemma === w.lemma) || w;
            this._selectWord(hit);
          },
          onRetry: () => this._load(),
        });
        this._statsBar.render(this._statsHost, this._stats);
      }
      this._bannerHost.innerHTML = '';
      if (this._state.currentBookTitle) {
        const banner = el('div', 'words-current-book');
        banner.appendChild(el('span', null, '当前在读'));
        banner.appendChild(el('strong', null, this._state.currentBookTitle));
        this._bannerHost.appendChild(banner);
      }
      if (this._state.loading) {
        this._contentHost.appendChild(el('div', 'settings-hint', '加载词库…'));
        return;
      }
      if (this._state.error) {
        const box = el('div', 'words-error');
        box.appendChild(el('div', null, this._state.error));
        const retry = el('button', 'btn-small', '重试');
        retry.type = 'button';
        retry.onclick = () => this._load();
        box.appendChild(retry);
        this._contentHost.appendChild(box);
        return;
      }
      const body = el('div', 'words-body');
      body.appendChild(this._list());
      this._detailHost = el('div', 'words-detail-host');
      this._detailHost.appendChild(this._detailPane());
      body.appendChild(this._detailHost);
      this._contentHost.appendChild(body);
    }

    _syncControls() {
      if (!this._controlsHost) return;
      this._controlsHost.querySelectorAll('.words-chip').forEach((b) => {
        b.classList.toggle('is-active', b.dataset.filter === this._state.filter);
      });
      if (this._clearBookBtn) this._clearBookBtn.hidden = !this._state.bookKey;
    }

    _header() {
      const head = el('header', 'words-header');
      const title = el('h1', 'words-title');
      title.appendChild(document.createTextNode('词库 '));
      title.appendChild(el('span', 'words-title-sub', 'Word Library'));
      head.appendChild(title);

      const actions = el('div', 'words-header-actions');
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
      actions.appendChild(tabs);

      if (this._state.tab === 'notes') {
        const quiz = el('button', 'words-start', '开始遮盖自测');
        quiz.type = 'button';
        quiz.onclick = () => {
          if (!global.AiduNotesQuizView) return;
          new AiduNotesQuizView({ rows: (this._notes && this._notes.rows) || [] }).open();
        };
        actions.appendChild(quiz);
      } else {
        const start = el('button', 'words-start', '开始背词 (' + this._state.items.length + ' 词)');
        start.type = 'button';
        start.disabled = !this._state.items.length;
        start.onclick = () => this._startRunner();
        actions.appendChild(start);
      }
      head.appendChild(actions);
      return head;
    }

    _controls() {
      const bar = el('div', 'words-controls');
      const search = el('input', 'words-search');
      search.type = 'search';
      search.placeholder = '搜索单词或释义…';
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

      FILTERS.forEach(([v, label]) => {
        const b = el('button', 'words-chip' + (this._state.filter === v ? ' is-active' : ''), label);
        b.type = 'button';
        b.dataset.filter = v;
        b.onclick = () => {
          this._state.filter = v;
          this._load();
        };
        bar.appendChild(b);
      });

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

      const clear = el('button', 'btn-small', '清除按书筛选');
      clear.type = 'button';
      clear.hidden = !this._state.bookKey;
      clear.onclick = () => {
        this._state.bookKey = '';
        this._load();
      };
      this._clearBookBtn = clear;
      bar.appendChild(clear);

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
      if (this._state.total > items.length || items.length >= (this._state.limit || 200)) {
        const foot = el('div', 'words-list-foot');
        foot.appendChild(el('span', 'settings-hint', '已显示前 ' + items.length + ' 词，使用搜索或筛选缩小范围 '));
        if (this._state.total > items.length) {
          const more = el('button', 'btn-small', '加载更多');
          more.type = 'button';
          more.onclick = () => {
            this._state.limit = (this._state.limit || 200) + 200;
            this._load();
          };
          foot.appendChild(more);
        }
        list.appendChild(foot);
      }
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
      const selected = this._state.selectedWord && this._state.selectedWord.lemma === w.lemma;
      const row = el('button', 'words-item' + (selected ? ' is-selected' : ''));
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
      row.onclick = () => this._selectWord(w);
      return row;
    }

    _selectWord(w) {
      this._state.selectedWord = w;
      this._state.selectedOccurrences = [];
      const isDesktop = typeof window !== 'undefined' && window.innerWidth >= 1024;
      if (isDesktop) {
        if (this._detailHost) {
          this._detailHost.innerHTML = '';
          this._detailHost.appendChild(this._detailPane());
        }
        AiduWordsService.occurrences(w.lang || lang(), w.lemma, 5).then((r) => {
          if (r && r.ok && this._state.selectedWord && this._state.selectedWord.lemma === w.lemma) {
            this._state.selectedOccurrences = (r.data && r.data.occurrences) || [];
            if (this._detailHost) {
              this._detailHost.innerHTML = '';
              this._detailHost.appendChild(this._detailPane());
            }
          }
        }).catch(() => {});
      } else {
        this._openDetail(w);
      }
    }

    _detailPane() {
      const pane = el('aside', 'words-detail-pane');
      const w = this._state.selectedWord || this._state.items[0];
      if (!w) {
        pane.appendChild(el('div', 'settings-hint', '选择左侧单词查看释义、例句与本周点击频次。'));
        return pane;
      }
      const head = el('div', 'words-detail-head');
      const titleBox = el('div');
      titleBox.appendChild(el('h2', 'words-detail-lemma', w.lemma));
      if (w.phonetic) titleBox.appendChild(el('div', 'words-detail-phonetic', w.phonetic));
      head.appendChild(titleBox);
      const more = el('button', 'btn-small', '出现位置');
      more.type = 'button';
      more.onclick = () => this._openDetail(w);
      head.appendChild(more);
      pane.appendChild(head);

      if (w.brief_def) {
        pane.appendChild(el('div', 'words-detail-label', '释义'));
        pane.appendChild(el('p', 'words-detail-def', w.brief_def));
      }
      if (w.example_sentence) {
        pane.appendChild(el('div', 'words-detail-label', '例句'));
        pane.appendChild(el('blockquote', 'words-detail-quote', w.example_sentence));
      }
      const occs = this._state.selectedOccurrences || [];
      if (occs.length) {
        pane.appendChild(el('div', 'words-detail-label', '原书语境'));
        occs.forEach((o) => {
          const item = el('button', 'words-occ-item');
          item.type = 'button';
          item.appendChild(el('span', 'words-occ-text', o.context_sentence || ''));
          item.appendChild(el('span', 'words-occ-src', (o.book_title || o.book_key || '') + (o.chapter >= 0 ? ' · 第 ' + (o.chapter + 1) + ' 章' : '')));
          item.onclick = () => this._jumpToBook({ book_key: o.book_key, book_title: o.book_title, chapter: o.chapter, sentence_index: 0 });
          pane.appendChild(item);
        });
      }

      const freqHead = el('div', 'words-detail-freq-head');
      freqHead.appendChild(el('span', 'words-detail-label', '近 7 天全库查词趋势'));
      freqHead.appendChild(el('span', 'words-click-badge', '本词累计 ' + (w.click_count || 0) + ' 次'));
      pane.appendChild(freqHead);
      pane.appendChild(this._weekBars());
      return pane;
    }

    _weekBars() {
      const chart = el('div', 'words-week-chart');
      const weekNames = ['日', '一', '二', '三', '四', '五', '六'];
      const series = (this._stats && Array.isArray(this._stats.daily_series))
        ? this._stats.daily_series.slice(-7)
        : [];
      const todayDow = new Date().getDay();
      const labels = Array.from({ length: 7 }, (_, i) => weekNames[(todayDow - 6 + i + 7) % 7]);
      const max = Math.max(1, ...series.map((d) => (d.clicks || 0) + (d.added || 0)));
      labels.forEach((lbl, i) => {
        const col = el('div', 'words-week-col');
        const bar = el('div', 'words-week-bar' + (i === labels.length - 1 ? ' is-today' : ''));
        const item = series[i];
        const val = item ? ((item.clicks || 0) + (item.added || 0)) : 0;
        bar.style.height = Math.max(14, Math.round((val / max) * 100)) + '%';
        col.appendChild(bar);
        col.appendChild(el('span', 'words-week-lbl', lbl));
        chart.appendChild(col);
      });
      return chart;
    }

    _openDetail(w) {
      const token = ++this._drawerToken;
      if (!this._drawer) {
        this._drawer = new AiduWordDetailDrawer({
          onJump: (o) => this._jumpToBook({ book_key: o.book_key, book_title: o.book_title, chapter: o.chapter, sentence_index: 0 }),
          onRemove: (word, btn) => {
            const doRemove = () => {
              if (btn) btn.disabled = true;
              AiduWordsService.remove(word.lang || lang(), word.lemma).then((r) => {
                if (!r.ok) {
                  if (btn) btn.disabled = false;
                  if (global.AiduToast) AiduToast.show('移除失败: ' + (r.error || ''), 'error');
                  return;
                }
                if (global.AiduToast) AiduToast.show('已从词库移除', 'info');
                if (this._drawer) this._drawer.close();
                this._load();
              }).catch(() => {
                if (btn) btn.disabled = false;
                if (global.AiduToast) AiduToast.show('移除失败', 'error');
              });
            };
            if (global.AiduModal && AiduModal.confirm) {
              AiduModal.confirm({
                title: '从词库移除',
                message: '确定将「' + word.lemma + '」从词库移除？',
                confirmText: '移除',
                onConfirm: doRemove,
              });
            } else {
              doRemove();
            }
          },
        });
      }
      this._drawer.open(w, []);
      AiduWordsService.occurrences(w.lang || lang(), w.lemma, 5).then((r) => {
        if (token !== this._drawerToken || !this._drawer || !this._drawer._root) return;
        if (r && r.ok) this._drawer.open(w, (r.data && r.data.occurrences) || []);
      }).catch(() => {});
    }

    _jumpToBook(o) {
      if (!o || !o.book_key) return;
      this.store.set({ currentBook: { id: o.book_key, title: o.book_title || o.book_key } });
      this.store.set({ readerBackRoute: 'words' });
      if (typeof o.chapter === 'number' && o.chapter >= 0) {
        this.store.set({ vocabJump: { chapter: o.chapter, sentence: o.sentence_index || 0 } });
      }
      const route = 'reader?book=' + encodeURIComponent(o.book_key);
      if (global.AiduRouter && this._router) this._router.navigate(route);
      else global.location.hash = '#/' + route;
    }

    setRouter(router) {
      this._router = router;
    }

    _startRunner(offset) {
      if (!global.AiduWordRunnerView) return;
      const off = Number(offset) || 0;
      let prefs = {};
      try {
        const u = global.AiduAuth && AiduAuth.user && AiduAuth.user();
        const uid = (u && u.id) || (global.AiduUserService && AiduUserService.currentId && AiduUserService.currentId()) || '';
        const key = uid ? ('aidulc.words.prefs.' + uid) : 'aidulc.words.prefs';
        prefs = JSON.parse(localStorage.getItem(key) || '{}') || {};
      } catch (_) {}
      const d = new Date();
      const today = d.getFullYear() * 10000 + (d.getMonth() + 1) * 100 + d.getDate();
      const ordered = (global.AiduWordSort && AiduWordSort.buildDailyStream)
        ? AiduWordSort.buildDailyStream(this._state.items, { now: Date.now(), today, prefs, limit: this._state.items.length })
        : this._state.items;
      const batch = ordered.slice(off, off + 20);
      if (!batch.length) return;
      if (this._runner) this._runner.close();
      if (this._runnerHost) { this._runnerHost.remove(); this._runnerHost = null; }
      this._runner = new AiduWordRunnerView({
        items: batch,
        lang: lang(),
        onNextRound: (off + 20 < ordered.length) ? () => this._startRunner(off + 20) : null,
        onExit: () => {
          if (this._runnerHost) { this._runnerHost.remove(); this._runnerHost = null; }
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
      this._runnerHost = host;
      this._runner.render(host);
    }

    _notesPanel() {
      const box = el('div', 'words-notes');
      if (!global.NotesPanel) {
        box.appendChild(el('div', 'settings-hint', '学习台组件未加载, 无法展示语料库。'));
        return box;
      }
      const host = el('div', 'words-notes-body');
      box.appendChild(host);
      // 复用学习台同一份语料面板 (分类/按书筛选/挖空自测都在里面), 不复制第二套
      this._notes = new NotesPanel({
        onOpenSource: (h) => this._jumpToBook(h),
      });
      Promise.resolve(this._notes.render(host)).catch(() => {
        host.textContent = '语料加载失败 (网络/会话异常), 稍后重试';
      });
      return box;
    }

    cleanup() {
      if (this._runner) this._runner.close();
      if (this._runnerHost) { this._runnerHost.remove(); this._runnerHost = null; }
      if (this._drawer) this._drawer.close();
      if (this._statsBar && this._statsBar.cleanup) this._statsBar.cleanup();
      this._wrap = null;
      this._container = null;
      this._runner = null;
    }
  }

  global.WordsHubView = WordsHubView;
})(typeof window !== 'undefined' ? window : globalThis);
