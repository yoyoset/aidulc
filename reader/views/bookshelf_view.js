/**
 * views/bookshelf_view.js —— 纯净书架 (Rev.2 §3.2-2, 2026-11-29)
 *
 * 服务端(手机/平板/浏览器)唯一的生产态落点: 只平铺"能读的成品", 没有原书导入、
 * 没有创建译本、没有重跑备料 —— 那些是备料台的事。桌面端不挂载这个视图。
 *
 * 依赖注入: main.js 只在本模块启用时 new 一次; `onOpenBook` 负责进阅读器。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function canOpen(book) {
    return book.status === 'ready' || book.status === 'partial';
  }

  function progressText(book) {
    const chapters = Number(book.chapter_count || 0);
    const cur = book.reading_chapter;
    if (cur == null || !chapters) return '';
    return '读到第 ' + (Number(cur) + 1) + ' 章 · ' + Math.round(((Number(cur) + 1) / chapters) * 100) + '%';
  }

  function minutesText(book) {
    const ms = Number(book.reading_time_ms != null ? book.reading_time_ms : book.time_spent_ms || 0);
    if (ms <= 60000) return '';
    return '已读 ' + Math.round(ms / 60000) + ' 分钟';
  }

  class BookshelfView {
    constructor(store) {
      this.store = store;
      this.onOpenBook = null;
      this._books = [];
      this._offLibChanged = null;
      // P2-4: 搜索/筛选/排序状态 (URL 可恢复)。_search 只保留给旧调用方读取。
      this._query = (global.AiduLibraryQuery ? AiduLibraryQuery.defaults() : { q: '', lang: 'all', tag: 'all', progress: 'all', sort: 'recent' });
      this._search = '';
      this._wrap = null;
      this._lang = 'all';
      this._offline = new Map();
    }

    render(container) {
      this.cleanup();
      container.innerHTML = '';
      // P2-4: 深链接/刷新恢复筛选状态 (#/bookshelf?q=..&sort=..)
      if (global.AiduLibraryQuery) {
        try {
          const qs = (window.location.hash.split('?')[1] || '');
          this._query = AiduLibraryQuery.fromQuery(qs);
          this._search = this._query.q;
          this._lang = this._query.lang;
        } catch (_) { /* 忽略非法 URL */ }
      }
      const caps = global.AiduRuntimeModules ? global.AiduRuntimeModules.getCapabilities() : null;
      const isAdmin = !caps || !caps.scope || caps.scope === 'admin';
      const canUpload = isAdmin && (!global.AiduRuntimeModules || global.AiduRuntimeModules.feature(caps, 'book_upload_import', false));

      const wrap = el('div', 'bookshelf-view');
      this._wrap = wrap;
      const head = el('div', 'bookshelf-head');
      head.appendChild(el('h1', null, '书架'));

      const tools = el('div', 'bookshelf-tools');
      const search = el('input', 'prep-input bookshelf-search');
      search.type = 'search';
      search.placeholder = '搜索书名…';
      search.value = this._query.q || '';
      search.oninput = () => {
        this._query.q = search.value;
        this._search = search.value;
        this._syncUrl();
        this._renderList();
      };
      tools.appendChild(search);
      // 2.1 (docs/04 §3.1): admin 在书库就能直达备料中心, 不用先猜入口在哪
      if (global.AiduAuth && AiduAuth.isAdmin && AiduAuth.isAdmin()) {
        const prep = el('button', 'btn-small btn-primary', '+ 备料/入库');
        prep.type = 'button';
        prep.onclick = () => { window.location.hash = '#/dashboard?tab=prep'; };
        tools.appendChild(prep);
      }
      // P2-4: 排序 (最近读/书名/进度/时长)
      if (global.AiduLibraryQuery) {
        const sort = document.createElement('select');
        sort.className = 'prep-input bookshelf-sort';
        [['recent', '最近读'], ['title', '书名'], ['progress', '进度'], ['duration', '阅读时长']]
          .forEach(([value, label]) => {
            const o = document.createElement('option');
            o.value = value;
            o.textContent = label;
            if (this._query.sort === value) o.selected = true;
            sort.appendChild(o);
          });
        sort.onchange = () => {
          this._query.sort = sort.value;
          this._syncUrl();
          this._renderList();
        };
        tools.appendChild(sort);
      }
      if (canUpload) {
        const upBtn = el('button', 'btn-small', '上传书包');
        upBtn.title = '选择备料台导出的 .zip 书包导入到服务器';
        upBtn.onclick = () => this._upload();
        tools.appendChild(upBtn);
      }
      head.appendChild(tools);

      // 2.0: 多语种账户显示语种筛选胶囊 (单语种隐藏, 保持清爽)
      const langs = (global.AiduAuth && AiduAuth.isWeb && AiduAuth.isWeb()) ? AiduAuth.languages() : [];
      if (langs.length > 1) {
        const bar = el('div', 'bookshelf-langs');
        [['all', '全部']].concat(langs.map((l) => [l, l.toUpperCase()])).forEach(([code, label]) => {
          const b = el('button', 'shelf-lang' + (this._query.lang === code ? ' active' : ''), label);
          b.onclick = () => {
            this._query.lang = code;
            this._lang = code;
            this._syncUrl();
            Array.from(bar.children).forEach((x) => x.classList.toggle('active', x === b));
            this._renderList();
          };
          bar.appendChild(b);
        });
        head.appendChild(bar);
      }
      this._container = container;
      // P2-4: 标签筛选 (书库有标签时才显示); 选项在 _renderList 里按实际书单刷新
      this._tagBar = el('div', 'bookshelf-tags hidden');
      head.appendChild(this._tagBar);
      this._progressBar = el('div', 'bookshelf-progress hidden');
      head.appendChild(this._progressBar);
      wrap.appendChild(head);

      const recent = el('div', 'bookshelf-recent hidden');
      this._recentEl = recent;
      this._offlineNotice = el('div', 'bookshelf-offline hidden', '');
      wrap.append(this._offlineNotice, recent);

      const list = el('div', 'book-list');
      this._listEl = list;
      wrap.appendChild(list);

      container.appendChild(wrap);
      this._renderList();

      // SSE: 推书完成后书架**自动刷新**, 不要求用户手动刷新 (Rev.2 §3.2-2 DoD)
      if (global.AiduBridge && AiduBridge.listen) {
        this._offLibChanged = AiduBridge.listen('library-changed', () => this._load());
        // 转码进度: 攒 1.5s 再刷新一次书架, 避免 28 章各刷一次
        this._offTranscode = AiduBridge.listen('transcode-progress', () => {
          clearTimeout(this._transcodeTimer);
          this._transcodeTimer = setTimeout(() => this._load(), 1500);
        });
      }
      this._load();
    }

    _load() {
      // P2-4b: 请求代数守卫 —— SSE 刷新/转码刷新/手动重进并发时, 旧响应不得覆盖新书单。
      const gen = (this._loadGen = (this._loadGen || 0) + 1);
      const uid = (global.AiduAuth && AiduAuth.user && AiduAuth.user()) ? AiduAuth.user().id : 'me';
      const offlineP = (global.AiduOffline && AiduOffline.available && AiduOffline.available())
        ? AiduOffline.stats().then((rows) => {
          this._offline = new Map((rows || []).map((r) => [r.id, r]));
        }).catch(() => {})
        : Promise.resolve();
      return offlineP.then(() => AiduLibraryService.list('product')).then(async (res) => {
        if (gen !== this._loadGen) return;
        if (!res.ok) {
          // P2-5b: 断网/服务端不可达时用上次成功书单快照, 飞行模式仍能找书、开已缓存书。
          const snap = global.AiduOffline && AiduOffline.kvGet
            ? await AiduOffline.kvGet('catalog:' + uid).catch(() => null)
            : null;
          const rows = snap && Array.isArray(snap.rows) ? snap.rows : null;
          if (rows && rows.length) {
            this._books = rows;
            this._offlineMode = true;
            this._renderList();
            return;
          }
          this._renderError(res.error || '读取书架失败');
          return;
        }
        this._books = res.data || [];
        this._offlineMode = false;
        if (global.AiduOffline && AiduOffline.kvSet) {
          AiduOffline.kvSet('catalog:' + uid, { rows: this._books, at: Date.now() }).catch(() => {});
        }
        this._renderList();
      }).catch(async (err) => {
        if (gen !== this._loadGen) return;
        const snap = global.AiduOffline && AiduOffline.kvGet
          ? await AiduOffline.kvGet('catalog:' + uid).catch(() => null) : null;
        if (snap && Array.isArray(snap.rows) && snap.rows.length) {
          this._books = snap.rows;
          this._offlineMode = true;
          this._renderList();
          return;
        }
        this._renderError(String(err && err.message || err));
      });
    }

    _syncUrl() {
      if (!global.AiduLibraryQuery) return;
      try {
        const qs = AiduLibraryQuery.toQuery(this._query);
        const url = '#/bookshelf' + qs;
        if (window.location.hash !== url) window.history.replaceState(null, '', url);
      } catch (_) { /* 非浏览器环境忽略 */ }
    }

    _filtered() {
      if (global.AiduLibraryQuery) return AiduLibraryQuery.apply(this._books, this._query);
      const q = String(this._search || '').trim().toLowerCase();
      let list = this._books.slice();
      if (this._lang && this._lang !== 'all') {
        list = list.filter((b) => String(b.source_language || 'en').toLowerCase() === this._lang);
      }
      list.sort((a, b) => (b.last_opened_at || 0) - (a.last_opened_at || 0) || String(a.title).localeCompare(String(b.title)));
      if (!q) return list;
      return list.filter((b) => String(b.title || b.id).toLowerCase().includes(q));
    }

    /** 标签筛选条: 只列书单里真实存在的标签; 没有标签就整条隐藏 (不出现空控件)。 */
    _renderTagBar() {
      const bar = this._tagBar;
      if (!bar || !global.AiduLibraryQuery) return;
      const tags = AiduLibraryQuery.facets(this._books).tags;
      bar.innerHTML = '';
      bar.classList.toggle('hidden', tags.length === 0);
      if (!tags.length) return;
      const mk = (value, label) => {
        const b = el('button', 'shelf-tag' + (this._query.tag === value ? ' active' : ''), label);
        b.onclick = () => {
          this._query.tag = value;
          this._syncUrl();
          this._renderList();
        };
        return b;
      };
      bar.appendChild(mk('all', '全部标签'));
      tags.forEach((t) => bar.appendChild(mk(t, t)));
    }

    _renderProgressBar() {
      const bar = this._progressBar;
      if (!bar || !global.AiduLibraryQuery) return;
      bar.innerHTML = '';
      bar.classList.toggle('hidden', this._books.length === 0);
      if (!this._books.length) return;
      [['all', '全部'], ['new', '未读'], ['reading', '在读'], ['finished', '已读完']]
        .forEach(([value, label]) => {
          const b = el('button', 'shelf-progress' + (this._query.progress === value ? ' active' : ''), label);
          b.onclick = () => {
            this._query.progress = value;
            this._syncUrl();
            this._renderList();
          };
          bar.appendChild(b);
        });
    }

    _coverFor(book) {
      const title = book.title || book.id;
      if (global.AiduLibraryCover) return global.AiduLibraryCover.build(title, book.pack_dir || book.id, book.cover_file);
      return el('div', 'book-cover-placeholder', String(title).slice(0, 1));
    }

    _renderCard(book, compact) {
      const card = el('div', compact ? 'shelf-card' : 'book-card');
      card.appendChild(this._coverFor(book));
      const title = global.AiduTitleCleanup
        ? global.AiduTitleCleanup.parseBookTitle(book.title || book.id).title
        : (book.title || book.id);
      card.appendChild(el('div', compact ? 'shelf-card-title' : 'book-card-title', title));
      if (!canOpen(book)) {
        card.classList.add(compact ? 'shelf-card-disabled' : 'book-card-disabled');
        card.title = '这本书还没准备好';
        return card;
      }
      if (!compact) {
        const metaBits = [Number(book.chapter_count || 0) + ' 章'];
        // Rev.2 §3.2-3': 让用户知道 iPhone 兼容音频还在转, 而不是以为播放坏了
        if (book.aac_status === 'pending') metaBits.push('iPhone 音频准备中');
        const meta = el('div', 'book-card-meta', metaBits.join(' · '));
        card.appendChild(meta);
        const stats = el('div', 'book-card-stats');
        const p = progressText(book);
        const m = minutesText(book);
        if (p) stats.appendChild(el('span', 'book-stat', p));
        if (m) stats.appendChild(el('span', 'book-stat', m));
        if (stats.childElementCount) card.appendChild(stats);
        card.appendChild(this._offlineRow(book));
        const detail = el('button', 'btn-small book-detail-btn', '详情');
        detail.onclick = (e) => { e.stopPropagation(); this._detail(book); };
        card.appendChild(detail);
      }
      card.onclick = () => {
        if (this._offlineMode && !this._offline.has(book.id)) {
          if (global.AiduToast) AiduToast.show('当前离线，请先在联网时下载本书', 'info');
          return;
        }
        this._open(book);
      };
      card.setAttribute('role', 'button');
      card.tabIndex = 0;
      card.onkeydown = (e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); this._open(book); } };
      return card;
    }

    _renderList() {
      if (!this._listEl) return;
      this._renderTagBar();
      this._renderProgressBar();
      if (this._offlineNotice) {
        this._offlineNotice.classList.toggle('hidden', !this._offlineMode);
        this._offlineNotice.textContent = this._offlineMode
          ? '当前离线: 显示上次同步的书单, 只有下载过的书能打开。'
          : '';
      }
      const books = this._filtered();
      this._listEl.innerHTML = '';
      this._listEl.classList.toggle('book-list--compact', false);

      // 最近阅读: 只放真正打开过的书, 横滑一条; 没有就整块隐藏
      if (this._recentEl) {
        this._recentEl.innerHTML = '';
        const recent = books.filter((b) => b.last_opened_at && canOpen(b)).slice(0, 8);
        if (recent.length) {
          this._recentEl.classList.remove('hidden');
          this._recentEl.appendChild(el('div', 'library-shelf-title', '继续阅读'));
          const track = el('div', 'library-shelf-track');
          recent.forEach((b) => track.appendChild(this._renderCard(b, true)));
          this._recentEl.appendChild(track);
        } else {
          this._recentEl.classList.add('hidden');
        }
      }

      if (!this._books.length) {
        this._renderEmpty();
        return;
      }
      if (!books.length) {
        const box = el('div', 'book-empty', '没有符合当前筛选的书。');
        const reset = el('button', 'btn-small', '清除筛选');
        reset.onclick = () => {
          this._query = global.AiduLibraryQuery ? AiduLibraryQuery.defaults() : this._query;
          this._search = '';
          this._lang = 'all';
          this._syncUrl();
          this.render(this._container);
        };
        box.appendChild(document.createElement('br'));
        box.appendChild(reset);
        this._listEl.appendChild(box);
        return;
      }
      books.forEach((b) => this._listEl.appendChild(this._renderCard(b, false)));
    }

    _renderEmpty() {
      const empty = el('div', 'bookshelf-empty');
      empty.appendChild(el('div', 'book-empty', '书架还是空的。'));
      const caps = global.AiduRuntimeModules ? global.AiduRuntimeModules.getCapabilities() : null;
      const isAdmin = !caps || !caps.scope || caps.scope === 'admin';
      if (isAdmin) {
        const step1 = el('div', 'bookshelf-step');
        step1.appendChild(el('div', 'bookshelf-step-title', '① 上传一个书包 (.zip)'));
        const up = el('button', 'btn-small btn-primary', '选择文件…');
        up.onclick = () => this._upload();
        step1.appendChild(up);
        empty.appendChild(step1);

        const step2 = el('div', 'bookshelf-step');
        step2.appendChild(el('div', 'bookshelf-step-title', '② 或者从备料台一键推送'));
        const how = el('button', 'btn-small', '怎么推送?');
        how.onclick = () => {
          if (!global.AiduModal) return;
          global.AiduModal.confirm({
            title: '从备料台推送到服务器',
            message: '在备料电脑上打开 aidulc → 设置 → 推送到服务器, 填入这台服务器的地址和推送令牌, 然后点「推送到服务器」。\n\n推开后书架会自动刷新, 不用手动刷。',
            confirmText: '知道了',
            cancelText: '关闭',
            onConfirm: () => {},
          });
        };
        step2.appendChild(how);
        empty.appendChild(step2);
      } else {
        empty.appendChild(el('div', 'settings-hint', '让管理员在备料台推送或上传书包后, 这里就会出现。'));
      }
      this._listEl.appendChild(empty);
    }

    _renderError(msg) {
      if (!this._listEl) return;
      this._listEl.innerHTML = '';
      this._listEl.appendChild(el('div', 'global-error', '读取书架失败: ' + msg));
      const retry = el('button', 'btn-small', '重试');
      retry.onclick = () => this._load();
      this._listEl.appendChild(retry);
    }

    /** 离线下载 / 更新提示 / 释放本机缓存 (G10/G11) */
    _offlineRow(book) {
      const row = el('div', 'book-offline');
      const cached = this._offline.get(book.id);
      const stale = cached && book.content_sha256 && cached.content_sha256
        && cached.content_sha256 !== book.content_sha256;
      const eb = (global.AiduAudioFormat && AiduAudioFormat.canPlayOggOpus && !AiduAudioFormat.canPlayOggOpus()) ? 'aac' : 'opus';
      if (cached) {
        const bad = cached.status === 'partial' || cached.status === 'incomplete';
        row.appendChild(el('span', 'book-offline-badge' + (bad ? ' book-offline-badge--warn' : ''),
          (bad ? '部分缓存' : '已离线') + ' · ' + this._mb(cached.bytes)));
        if (bad) {
          const retry = el('button', 'btn-small', '补全下载');
          retry.onclick = (e) => { e.stopPropagation(); this._download(book, eb); };
          row.appendChild(retry);
        }
        if (stale) {
          const upd = el('button', 'btn-small', '译本已更新 · 点此刷新');
          upd.onclick = (e) => { e.stopPropagation(); this._download(book, eb); };
          row.appendChild(upd);
        }
        const free = el('button', 'btn-small', '释放本机缓存');
        free.onclick = async (e) => {
          e.stopPropagation();
          await AiduOffline.bookRemove(book.id);
          this._offline.delete(book.id);
          AiduToast.show('已释放本机缓存', 'info');
          this._renderList();
        };
        row.appendChild(free);
      } else {
        const dl = el('button', 'btn-small', this._offlineMode ? '离线不可下载' : '离线下载');
        dl.title = this._offlineMode ? '当前离线，无法下载新书' : '整本缓存到本机, 断网也能读';
        dl.disabled = !!this._offlineMode;
        dl.onclick = (e) => { e.stopPropagation(); this._download(book, eb, dl); };
        row.appendChild(dl);
        if (book.pack_size_bytes) row.appendChild(el('span', 'book-offline-size', this._mb(book.pack_size_bytes)));
      }
      return row;
    }

    _mb(bytes) {
      const n = Number(bytes || 0);
      if (n <= 0) return '—';
      return n > 1024 * 1024 ? (n / 1048576).toFixed(1) + ' MB' : Math.round(n / 1024) + ' KB';
    }

    _detail(book) {
      if (!global.AiduBookDetail) return;
      const openWith = (b) => {
        const cached = this._offline.get(b.id) || null;
        const eb = (global.AiduAudioFormat && AiduAudioFormat.canPlayOggOpus && !AiduAudioFormat.canPlayOggOpus()) ? 'aac' : 'opus';
        global.AiduBookDetail.open(b, {
          cached: cached,
          offline: !!this._offlineMode,
          onOpen: (x) => this._open(x),
          onDownload: () => this._download(b, eb),
          onRelease: async () => {
            if (!global.AiduOffline) return;
            await AiduOffline.bookRemove(b.id);
            this._offline.delete(b.id);
            if (global.AiduToast) AiduToast.show('已释放本机缓存', 'info');
            this._renderList();
          },
        });
      };
      // 详情接口失败不阻塞: 列表条目已经带全部只读字段。
      if (!AiduLibraryService.detail) { openWith(book); return; }
      AiduLibraryService.detail(book.id)
        .then((r) => openWith(r && r.ok && r.data ? Object.assign({}, book, r.data) : book))
        .catch(() => openWith(book));
    }

    async _download(book, audio, btn) {
      if (!global.AiduOffline) return;
      if (!this._downloading) this._downloading = new Set();
      if (this._downloading.has(book.id)) return;
      this._downloading.add(book.id);
      if (btn) { btn.disabled = true; btn.textContent = '下载中…'; }
      AiduToast.show('开始下载《' + (book.title || book.id) + '》…', 'info');
      try {
        const r = await AiduOffline.downloadBook(book.id, { audio: audio });
        this._offline.set(book.id, { id: book.id, bytes: r.bytes, content_sha256: book.content_sha256, status: r.status });
        if (r.status === 'ready') AiduToast.show('已离线: ' + this._mb(r.bytes), 'success');
        else AiduToast.show('部分文件下载失败 (' + (r.failed || []).length + ' 个), 可稍后补全', 'error');
        this._renderList();
      } catch (e) {
        if (btn) { btn.disabled = false; btn.textContent = '离线下载'; }
        AiduToast.show('离线下载失败: ' + (e && e.message ? e.message : e), 'error');
      } finally {
        this._downloading.delete(book.id);
      }
    }

    _open(book) {
      if (!canOpen(book)) return;
      if (global.AiduLibraryService) AiduLibraryService.open(book.id).catch(() => {});
      if (this.onOpenBook) this.onOpenBook(book);
    }

    _upload() {
      if (!global.AiduLibraryService) return;
      AiduLibraryService.importBook().then((res) => {
        if (!res.ok) {
          if (global.AiduToast) AiduToast.show('导入失败: ' + res.error, 'error');
          return;
        }
        if (res.data && res.data.cancelled) return;
        if (global.AiduToast) AiduToast.show('书包已导入', 'success');
        this._load();
      }).catch((e) => {
        if (global.AiduToast) AiduToast.show('导入失败: ' + String(e && e.message || e), 'error');
      });
    }

    cleanup() {
      if (this._offLibChanged) {
        this._offLibChanged();
        this._offLibChanged = null;
      }
      if (this._offTranscode) {
        this._offTranscode();
        this._offTranscode = null;
      }
      clearTimeout(this._transcodeTimer);
      this._listEl = null;
      this._recentEl = null;
      this._wrap = null;
    }
  }

  global.BookshelfView = BookshelfView;
})(window);
