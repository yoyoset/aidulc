/**
 * main.js —— 应用入口: 探测运行能力 → 按后端 modules 装配 → 路由
 *
 * 2026-11-29 (Rev.2 §3.1-4): 启动状态机改为
 *   Probe(公开 capabilities) → Login(需要时) → Caps(runtime_capabilities) → Mount(只注册启用模块)
 *   → 桌面端额外的数据根/向导检查 → Route(defaultRoute)
 * 关键规则: 桌面端探测失败回退 desktop-full (保持现状可用); Web 端探测失败**显示错误与重试**,
 * 绝不回退成完整桌面界面 —— 那会让手机看到一个没有可读内容的"我的书"页面。
 *
 * 结构: mount() 只做壳与上下文; 路由按用途分三组安装 (书库/阅读/设置);
 * 每个函数保持在 150 行内 (scripts/check.ps1 的 fn-size 门禁)。
 */
(function () {
  'use strict';

  // ---- 前端全局错误 → 应用日志 (排查反馈全靠它) ----
  (function installErrorLogging() {
    const seen = new Set();
    const send = (level, message) => {
      if (!window.AiduBridge) return;
      if (seen.has(message)) return; // 去重: 循环报错不刷屏
      seen.add(message);
      if (seen.size > 100) seen.clear();
      window.AiduBridge.invoke('log_from_frontend', { level, module: 'frontend', message }).catch(() => {});
    };
    window.addEventListener('error', (e) => {
      send('error', `[${e.filename || ''}:${e.lineno}] ${e.message}`);
    });
    window.addEventListener('unhandledrejection', (e) => {
      send('error', `[unhandledrejection] ${String(e.reason && e.reason.stack || e.reason)}`);
    });
  })();

  const app = document.getElementById('app');
  const store = new AiduStore();
  let started = false;

  function isDesktop() {
    return !!window.__TAURI__;
  }

  function showStartupLoading(text) {
    app.innerHTML = '';
    const loading = document.createElement('div');
    loading.className = 'app-loading';
    loading.textContent = text || '正在启动 aidulc…';
    app.appendChild(loading);
  }

  function showFatal(message) {
    app.innerHTML = '';
    const box = document.createElement('div');
    box.className = 'global-error';
    box.textContent = message;
    const retry = document.createElement('button');
    retry.className = 'btn-small';
    retry.textContent = '重试';
    retry.onclick = () => boot();
    box.appendChild(document.createElement('br'));
    box.appendChild(retry);
    app.appendChild(box);
  }

  function desktopFallback() {
    const f = AiduRuntimeModules.DESKTOP_FALLBACK;
    return JSON.parse(JSON.stringify(f));
  }

  // ---- 1. 探测 ----
  async function probe() {
    let publicCaps = null;
    if (!isDesktop()) {
      if (!AiduAuth.isLoggedIn()) throw new Error('需要登录后才能继续');
      const pub = await AiduMiscService.publicCapabilities();
      if (!pub || !pub.ok) throw new Error((pub && pub.error) || '无法连接服务端');
      publicCaps = pub.data || {};
    }
    const res = await AiduMiscService.runtimeCapabilities();
    if (!res || !res.ok || !res.data) {
      if (isDesktop()) {
        // 旧后端 / 命令缺失: 保持现状可用, 不能让升级把桌面端关在门外。
        return { caps: desktopFallback(), publicCaps };
      }
      throw new Error((res && res.error) || '服务端没有返回运行能力声明');
    }
    return { caps: res.data, publicCaps };
  }

  /** 2.0: 没登录就整页显示登录/建管界面 (不套应用壳, 不泄露任何数据面)。 */
  function showLogin() {
    app.innerHTML = '';
    document.body.classList.add('auth-mode');
    const lv = new LoginView(app);
    lv.onDone = () => {
      document.body.classList.remove('auth-mode');
      if ((window.location.hash || '').startsWith('#/login')) {
        window.location.hash = '#/';
      }
      window.location.reload();
    };
    lv.render();
  }

  // ---- 2. 视图注册表 (按需实例化) ----
  const VIEW_FACTORIES = {
    library: (s) => new LibraryView(s, 'original'),
    bookshelf: (s) => new BookshelfView(s),
    words: (s) => new WordsHubView(s),
    study: (s) => new StudyView(s),
    prep: (s) => new PrepView(s),
    settings: (s) => new SettingsView(s),
    reader: (s) => new ReaderView(s),
    wizard: (s) => new WizardView(s),
    vocab: (s) => new VocabView(s),
    review: (s) => new ReviewView(s),
    me: (s) => new MeView(s),
    admin: (s) => new AdminView(s),
  };

  function viewOf(ctx, name) {
    if (!VIEW_FACTORIES[name]) return null;
    if (!ctx.views[name]) {
      const v = VIEW_FACTORIES[name](ctx.store);
      ctx.views[name] = v;
      configureView(ctx, name, v);
    }
    return ctx.views[name];
  }

  function configureView(ctx, name, v) {
    switch (name) {
      case 'library':
        v.setWizardIncomplete(ctx.wizardIncomplete);
        v.onImported = (count) => ctx.store.set({ importedNotice: { count, ts: Date.now() } });
        v.onImportError = (err) => ctx.shell.showError('导入失败: ' + err);
        v.onOpenBook = (book) => openBook(ctx, book, 'library');
        break;
      case 'prep':
        v.onOpenBook = (bookId, packDir) => {
          ctx.store.set({ currentBook: { id: bookId, title: packDir.split(/[\\/]/).pop() || bookId } });
          ctx.store.set({ readerBackRoute: 'library' });
          ctx.router.navigate('reader');
        };
        break;
      case 'vocab':
        // L3 (2026-08-11): 「开始复习」要"同路由强制重渲染"进专注模式
        v.setRouter(ctx.router);
        break;
      case 'words':
        // 2.1: 词库页需要路由跳回原书 (熟词僻义原句)
        if (v.setRouter) v.setRouter(ctx.router);
        break;
      case 'review':
        // V4: 背单词右栏"在阅读器中打开" → 打开该书并跳到记录位置
        v.onOpenInReader = (entry) => {
          ctx.store.set({ currentBook: { id: entry.edition_id, title: entry.edition_id } });
          ctx.store.set({ readerBackRoute: 'vocab' });
          ctx.store.set({ vocabJump: { chapter: entry.chapter_index, sentence: entry.sentence_index } });
          ctx.router.navigate('reader');
        };
        break;
      case 'bookshelf':
        v.onOpenBook = (book) => openBook(ctx, book, 'bookshelf');
        break;
      case 'study':
        v.setRouter(ctx.router);
        v.onOpenSource = (h) => {
          const bookId = h.book_key;
          if (!bookId) return;
          ctx.store.set({ currentBook: { id: bookId, title: h.book_title || bookId } });
          ctx.store.set({ readerBackRoute: 'study' });
          ctx.store.set({ vocabJump: { chapter: h.chapter, sentence: h.sentence_index } });
          ctx.router.navigate('reader');
        };
        break;
      default:
        break;
    }
  }

  /** 离开当前页时清掉其它视图的常驻资源 (轮询/键盘监听/DOM 订阅)。 */
  function cleanupOthers(ctx, keep) {
    if (keep !== 'vocab' && ctx.shell && ctx.shell.getNavEl) {
      const nav = ctx.shell.getNavEl();
      if (nav) nav.classList.remove('focus-hidden');
    }
    Object.keys(ctx.views).forEach((name) => {
      if (name === keep) return;
      const v = ctx.views[name];
      if (v && typeof v.cleanup === 'function') v.cleanup();
    });
  }

  /** 打开书籍 → 阅读器 (书库/书架共用) */
  function openBook(ctx, book, backRoute) {
    ctx.store.set({ currentBook: book });
    ctx.store.set({ readerBackRoute: backRoute });
    // F30 (2026-08-08): 登记打开时间 → "最近阅读"有数据源 (last_opened_at)
    AiduLibraryService.open(book.id).then((r) => {
      if (r.ok) {
        const updated = { ...book, last_opened_at: Date.now() };
        ctx.store.set({ books: ctx.store.state.books.map((b) => (b.id === book.id ? updated : b)) });
      }
    });
    ctx.router.navigate('reader?book=' + encodeURIComponent(book.id));
  }

  // ---- 3. 路由安装 (所有 handler 都过模块守卫; 未启用 → 静默回默认落点) ----
  function registerGuarded(ctx, route, handler) {
    ctx.router.register(route, (container) => {
      // 默认显示底部 Tab; 阅读器/专注复习会自己关掉 (Rev.2 §3.2-1)
      if (ctx.shell.setTabbarVisible) ctx.shell.setTabbarVisible(true);
      const safe = AiduRuntimeModules.guardRoute(ctx.caps, route);
      if (safe !== route) { ctx.router.navigate(safe); return; }
      handler(container);
    });
  }

  function installLibraryRoutes(ctx) {
    const { shell } = ctx;
    registerGuarded(ctx, 'library', (container) => {
      shell.setActiveNav('library');
      cleanupOthers(ctx, 'library');
      const lv = viewOf(ctx, 'library');
      if (lv._jobTimer) clearInterval(lv._jobTimer);
      lv.render(container);
      AiduLibraryService.list('original').then((res) => {
        if (res.ok) ctx.store.set({ books: res.data });
        else shell.showError('读书库失败: ' + res.error);
      });
    });

    // 旧成品架路由只做兼容重定向；译本现在统一显示在"我的书"的原书卡下。
    registerGuarded(ctx, 'products', () => ctx.router.navigate('library'));

    registerGuarded(ctx, 'bookshelf', (container) => {
      shell.setActiveNav('bookshelf');
      cleanupOthers(ctx, 'bookshelf');
      viewOf(ctx, 'bookshelf').render(container);
    });

    registerGuarded(ctx, 'prep', (container) => {
      shell.setActiveNav('prep');
      cleanupOthers(ctx, 'prep');
      viewOf(ctx, 'prep').render(container);
    });
  }

  function installLearningRoutes(ctx) {
    const { shell } = ctx;
    // 2.1: 纯词库 (#/words)。旧 #/vocab / #/study 保留 (兼容直达, 不砍在用的入口)。
    registerGuarded(ctx, 'words', (container) => {
      shell.setActiveNav('words');
      cleanupOthers(ctx, 'words');
      viewOf(ctx, 'words').render(container);
    });
    registerGuarded(ctx, 'study', (container) => {
      shell.setActiveNav('study');
      cleanupOthers(ctx, 'study');
      viewOf(ctx, 'study').render(container);
    });
    registerGuarded(ctx, 'vocab', (container) => {
      shell.setActiveNav('vocab');
      cleanupOthers(ctx, 'vocab');
      // H1 (2026-08-11): 生词本页上半「今日队列」+ 下半「词表」; 点「开始复习」
      // 进入专注模式 (隐藏顶栏与词表), Esc/下滑退出、进度保留。
      if (ctx.store.state.reviewFocus) {
        ctx.store.set({ reviewFocus: false });
        shell.setTabbarVisible(false);
        shell.getNavEl() && shell.getNavEl().classList.add('focus-hidden');
        const rv = viewOf(ctx, 'review');
        rv.render(container);
        rv.onExit = () => {
          const nav = shell.getNavEl && shell.getNavEl();
          if (nav) nav.classList.remove('focus-hidden');
          shell.setTabbarVisible(true);
          ctx.router.navigate('vocab');
        };
      } else {
        viewOf(ctx, 'vocab').render(container);
      }
    });

    // V3 (2026-08-09): 桌面三栏背单词 —— 现在是生词本的模式; 路由保留做重定向。
    registerGuarded(ctx, 'review', () => {
      ctx.store.set({ reviewFocus: true });
      ctx.router.navigate('vocab');
    });
  }

  function installSettingsRoutes(ctx) {
    const { shell } = ctx;
    registerGuarded(ctx, 'settings', (container) => {
      shell.setActiveNav('settings');
      cleanupOthers(ctx, 'settings');
      viewOf(ctx, 'settings').render(container);
    });

    // 阶段6 设计交付 §10: 模型中心并入设置 → 旧 models 路由重定向到设置
    registerGuarded(ctx, 'models', () => {
      ctx.store.set({ settingsTab: 'models' });
      ctx.router.navigate('settings');
    });

    registerGuarded(ctx, 'admin', (container) => {
      shell.setActiveNav('admin');
      cleanupOthers(ctx, 'admin');
      viewOf(ctx, 'admin').render(container);
    });

    // P3-3a: 阅读者的「我的」—— 账户/可见范围/连接状态/退出登录
    registerGuarded(ctx, 'me', (container) => {
      shell.setActiveNav('me');
      cleanupOthers(ctx, 'me');
      viewOf(ctx, 'me').render(container);
    });

    // 2.0: 管理面板的正式地址 #/dashboard (旧 #/admin 保留同一页)
    registerGuarded(ctx, 'dashboard', (container) => {
      shell.setActiveNav('admin');
      cleanupOthers(ctx, 'admin');
      viewOf(ctx, 'admin').render(container);
    });

    // N1 (2026-08-12): 向导可重入 —— 设置页「重新运行首次向导」跳到 #/wizard
    registerGuarded(ctx, 'wizard', (container) => {
      shell.setActiveNav('');
      shell.setNavEnabled(false);
      cleanupOthers(ctx, 'wizard');
      const wv = viewOf(ctx, 'wizard');
      wv.onDone = () => {
        ctx.wizardIncomplete = false;
        const lv = ctx.views.library;
        if (lv && lv.setWizardIncomplete) lv.setWizardIncomplete(false);
        shell.setNavEnabled(true);
        ctx.router.navigate('library');
      };
      wv.render(container);
    });
  }

  function installReaderRoute(ctx) {
    registerGuarded(ctx, 'reader', (container) => {
      ctx.shell.setActiveNav('reader');
      ctx.shell.setTabbarVisible(false);
      let current = ctx.store.state.currentBook;
      if (!current) {
        // 深链接: #/reader?book=<edition_id> 可直接打开一本书 (刷新/分享不丢上下文)
        let bookId = '';
        try {
          const qs = new URLSearchParams((window.location.hash.split('?')[1] || ''));
          bookId = qs.get('book') || '';
        } catch (_) { /* 忽略 */ }
        if (!bookId) {
          ctx.router.navigate(ctx.defaultRoute);
          return;
        }
        ctx.store.set({ currentBook: { id: bookId, title: bookId } });
        current = ctx.store.state.currentBook;
      }
      // UX5 审计修复: 进阅读器前清掉其它视图的常驻资源 (review 键盘监听会静默给
      // 隐藏卡片打 SRS 分; library 的 5s 轮询会整个阅读期间空转)。
      cleanupOthers(ctx, 'reader');
      const rv = viewOf(ctx, 'reader');
      rv.render(container);
      rv.onBack = () => ctx.router.navigate(ctx.store.state.readerBackRoute || ctx.defaultRoute);
      rv.open(current.id).catch((err) => ctx.shell.showError(String(err)));
    });
  }

  function bindJobProgress(ctx) {
    // E3: 备料完成提示 (服务端没有备料, 不订阅)
    if (!AiduRuntimeModules.hasModule(ctx.caps, 'prep')) return;
    if (window.AiduNotify && AiduNotify.isEnabled()) AiduNotify.requestPermission();
    AiduBridge.listen('job-progress', (ev) => {
      const p = ev.payload || {};
      if (p.type !== 'job_done') return;
      setTimeout(() => {
        AiduJobService.list().then((res) => {
          if (!res.ok) return;
          const job = (res.data || []).find((j) => j.id === p.jobId);
          if (!job) return;
          const name = String(job.book_path || '').split(/[\\/]/).pop() || job.id;
          if (window.AiduNotify) AiduNotify.notifyJob(job);
          if (job.status === 'failed') {
            AiduToast.show(`《${name}》处理失败，去"阅读准备"查看原因`, 'error');
          } else {
            AiduToast.show(`《${name}》处理完成，可以开始阅读了`, 'success');
          }
        });
      }, 300);
    });
  }

  // ---- 4. 桌面端额外检查 (服务端没有数据根/向导概念) ----
  function runDesktopChecks(ctx) {
    const { shell, viewContainer, startupLoading } = ctx;
    if (!AiduRuntimeModules.hasModule(ctx.caps, 'wizard')) {
      startupLoading.remove();
      ctx.router.start();
      return;
    }

    const bootWizardCheck = () => {
      AiduModelService.wizardState().then((res) => {
        startupLoading.remove();
        if (!res.ok) throw new Error(res.error || '无法读取首次启动状态');
        if (res.ok && res.data && res.data.status === 'done') {
          ctx.wizardIncomplete = false;
          const lv = ctx.views.library;
          if (lv && lv.setWizardIncomplete) lv.setWizardIncomplete(false);
          shell.setNavEnabled(true);
          ctx.router.start();
        } else {
          // 向导未完成 → 全屏向导, 侧栏禁用 (只能从向导内「跳过」离开)
          ctx.wizardIncomplete = true;
          const lv = ctx.views.library;
          if (lv && lv.setWizardIncomplete) lv.setWizardIncomplete(true);
          shell.setNavEnabled(false);
          shell.setActiveNav('');
          viewContainer.innerHTML = '';
          const wv = viewOf(ctx, 'wizard');
          wv.onDone = () => {
            ctx.wizardIncomplete = false;
            const l = ctx.views.library;
            if (l && l.setWizardIncomplete) l.setWizardIncomplete(false);
            shell.setNavEnabled(true);
            ctx.router.navigate('library');
          };
          wv.render(viewContainer);
        }
      }).catch((err) => {
        startupLoading.remove();
        viewContainer.innerHTML = '';
        const error = document.createElement('div');
        error.className = 'global-error';
        error.textContent = '应用启动失败：' + String(err && err.message || err);
        viewContainer.appendChild(error);
      });
    };

    (function checkDataRoot() {
      if (!window.AiduMiscService || !AiduMiscService.dataRootStatus || !window.AiduMissingLibraryModal) {
        bootWizardCheck();
        return;
      }
      AiduMiscService.dataRootStatus().then((res) => {
        const d = res && res.ok && res.data;
        if (d && d.missing) AiduMissingLibraryModal.show(d, bootWizardCheck);
        else bootWizardCheck();
      }).catch(() => bootWizardCheck());
    })();

    // J0 (2026-08-11): 旧位置有数据 → 启动即提示迁移 (静默换目录 = 用户以为书丢了)
    if (window.AiduMiscService && window.AiduModal) {
      setTimeout(() => {
        AiduMiscService.dataMigrationDryRun().then((res) => {
          if (!res.ok || !res.data || !res.data.pending) return;
          const dd = res.data.dry;
          const items = dd.out_items + (dd.db_exists ? 1 : 0);
          const sizeMb = ((dd.out_bytes + (dd.db_exists ? dd.db_bytes : 0)) / 1048576).toFixed(1);
          AiduModal.confirm({
            title: '检测到旧位置的数据',
            message: '书库与词库当前在程序目录下 (开发构建中相当于 target/, 可能被清理操作误删)。\n\n' +
              '将迁移 ' + items + ' 项 (' + sizeMb + ' MB) 到:\n' + res.data.target_out +
              '\n\n先自动备份 → 复制并校验 → 通过后才删除旧文件。完成后需要重启应用。',
            confirmText: '迁移并重启',
            cancelText: '稍后',
            danger: true,
            onConfirm: () => AiduMiscService.dataMigrationRun().then((r) => {
              if (!r.ok) throw new Error(r.error);
              AiduToast.show('迁移完成, 请重启应用', 'success');
            }),
          });
        });
      }, 800);
    }
  }

  // ---- 5. 装配 ----
  function mount(caps, publicCaps) {
    started = true;
    // 2.1 (docs/04 §2): iOS 软键盘/地址栏避让 —— 全局只装一次
    if (window.AiduViewport && window.AiduViewport.start) {
      window.AiduViewport.start({ win: window, doc: document });
    }
    if (publicCaps && publicCaps.server_version) caps.server_version = publicCaps.server_version;
    AiduRuntimeModules.setCapabilities(caps);
    store.set({ capabilities: caps });
    if (caps.runtime === 'server') document.body.classList.add('aidulc-server-mode');

    const shell = new ShellView(app);
    shell.setModules(caps.modules || null);
    shell.setStore(store);
    shell.render();

    const viewContainer = shell.getViewContainer();
    const startupLoading = document.createElement('div');
    startupLoading.className = 'app-loading';
    startupLoading.textContent = '正在启动 aidulc…';
    viewContainer.appendChild(startupLoading);

    const defaultRoute = AiduRuntimeModules.defaultRoute(caps);
    const router = new AiduRouter(viewContainer, defaultRoute);
    shell.setRouter(router);

    const ctx = {
      store, shell, router, caps, defaultRoute, viewContainer, startupLoading,
      views: {}, wizardIncomplete: false,
    };
    installLibraryRoutes(ctx);
    installLearningRoutes(ctx);
    installSettingsRoutes(ctx);
    installReaderRoute(ctx);
    bindJobProgress(ctx);
    runDesktopChecks(ctx);
    // 2.0: Web 端登录后启动离线同步引擎 (学习数据全量镜像 + Outbox 自动回传)
    if (!isDesktop() && window.AiduSyncEngine) AiduSyncEngine.start();
  }

  let _needLoginBound = false;
  function installNeedLoginListener() {
    if (_needLoginBound || isDesktop()) return;
    _needLoginBound = true;
    window.addEventListener('aidulc:need-login', () => {
      if (document.body.classList.contains('auth-mode')) return;
      if ((window.location.hash || '').startsWith('#/login')) return;
      if (window.AiduSyncEngine && AiduSyncEngine.stop) AiduSyncEngine.stop();
      if (window.AiduToast) AiduToast.error('登录已过期，请重新登录');
      showLogin();
    });
  }

  async function tryOfflineBoot() {
    const savedUser = window.AiduAuth && AiduAuth.user && AiduAuth.user();
    if (!savedUser || !window.AiduOffline || !AiduOffline.listBooks) return false;
    try {
      const books = await AiduOffline.listBooks();
      if (!books || !books.length) return false;
      app.innerHTML = '';
      const banner = document.createElement('div');
      banner.className = 'offline-boot-banner';
      banner.textContent = '当前处于离线模式，仅可阅读已缓存书籍 ';
      const retry = document.createElement('button');
      retry.className = 'btn-small';
      retry.textContent = '重试连接';
      retry.onclick = () => window.location.reload();
      banner.appendChild(retry);
      mount({ features: {}, mode: 'offline', modules: ['bookshelf', 'reader', 'words', 'me'] }, null);
      app.prepend(banner);
      return true;
    } catch (_) {
      return false;
    }
  }

  async function boot() {
    // 2.1: 全局外观 (明暗/五色系/儿童/纸纹) 进站即生效, 不等打开阅读器
    if (window.AiduAppearance) AiduAppearance.apply();
    installNeedLoginListener();
    showStartupLoading();
    try {
      if (!isDesktop() && window.AiduAuth) {
        AiduAuth.watchSession();
        const bootRes = await AiduAuth.bootstrap();
        if (!bootRes.ok || !bootRes.data) {
          if (await tryOfflineBoot()) return;
          showFatal('连接服务器失败：' + (bootRes.error || '无法连接服务器，请检查网络或主库状态'));
          return;
        }
        if (!bootRes.data.initialized || !AiduAuth.isLoggedIn()) {
          document.body.classList.add('auth-mode');
          showLogin();
          return;
        }
      }
      const { caps, publicCaps } = await probe();
      if (started) {
        // 重试时已挂载过 (极少见): 重新走一遍装配会重复监听, 直接刷新页面更干净
        window.location.reload();
        return;
      }
      app.innerHTML = '';
      mount(caps, publicCaps);
    } catch (e) {
      if (isDesktop()) {
        // 桌面端任何探测异常都退回现状可用形态
        app.innerHTML = '';
        mount(desktopFallback(), null);
        return;
      }
      if (await tryOfflineBoot()) return;
      const msg = String(e && e.message || e || '');
      const human = /failed to fetch|networkerror|load failed/i.test(msg)
        ? '无法连接服务器，请检查网络或主库状态'
        : msg;
      showFatal('连接服务器失败：' + human +
        '\n请确认服务器已启动、地址正确; 手机与服务器需在同一网络或已配置公网入口。');
    }
  }

  boot();
})();
