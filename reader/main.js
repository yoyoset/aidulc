/**
 * main.js —— 应用入口: 探测运行能力 → 按后端 modules 装配 → 路由
 *
 * 2026-11-29 (Rev.2 §3.1-4): 启动状态机改为
 *   Probe(公开 capabilities) → Login(需要时) → Caps(runtime_capabilities) → Mount(只注册启用模块)
 *   → 桌面端额外的数据根/向导检查 → Route(defaultRoute)
 * 关键规则: 桌面端探测失败回退 desktop-full (保持现状可用); Web 端探测失败**显示错误与重试**,
 * 绝不回退成完整桌面界面 —— 那会让手机看到一个没有可读内容的"我的书"页面。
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
      const pub = await AiduMiscService.publicCapabilities();
      if (!pub || !pub.ok) throw new Error((pub && pub.error) || '无法连接服务端');
      publicCaps = pub.data || {};
      if (publicCaps.auth_required) {
        const ok = await AiduMiscService.ensureWebLogin();
        if (!ok) throw new Error('需要登录后才能继续');
      }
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

  // ---- 2. 装配 ----
  function mount(caps, publicCaps) {
    started = true;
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

    // 视图按需实例化: 服务端不再 new 出 LibraryView/PrepView/ModelsView 等一整套
    const factories = {
      library: () => new LibraryView(store, 'original'),
      bookshelf: () => new BookshelfView(store),
      prep: () => new PrepView(store),
      settings: () => new SettingsView(store),
      reader: () => new ReaderView(store),
      wizard: () => new WizardView(store),
      vocab: () => new VocabView(store),
      review: () => new ReviewView(store),
      admin: () => new AdminView(store),
    };
    const views = {};
    let wizardIncomplete = false;
    const configure = {
      library: (v) => {
        v.setWizardIncomplete(wizardIncomplete);
        v.onImported = (count) => store.set({ importedNotice: { count, ts: Date.now() } });
        v.onImportError = (err) => shell.showError('导入失败: ' + err);
        v.onOpenBook = (book) => openBook(book, 'library');
      },
      prep: (v) => {
        v.onOpenBook = (bookId, packDir) => {
          store.set({ currentBook: { id: bookId, title: packDir.split(/[\\/]/).pop() || bookId } });
          store.set({ readerBackRoute: 'library' });
          router.navigate('reader');
        };
      },
      vocab: (v) => {
        // L3 (2026-08-11): 「开始复习」要"同路由强制重渲染"进专注模式
        v.setRouter(router);
      },
      review: (v) => {
        // V4: 背单词右栏"在阅读器中打开" → 打开该书并跳到记录位置
        v.onOpenInReader = (entry) => {
          store.set({ currentBook: { id: entry.edition_id, title: entry.edition_id } });
          store.set({ readerBackRoute: 'vocab' });
          store.set({ vocabJump: { chapter: entry.chapter_index, sentence: entry.sentence_index } });
          router.navigate('reader');
        };
      },
      bookshelf: (v) => {
        v.onOpenBook = (book) => openBook(book, 'bookshelf');
      },
    };

    function view(name) {
      if (!factories[name]) return null;
      if (!views[name]) {
        views[name] = factories[name]();
        if (configure[name]) configure[name](views[name]);
      }
      return views[name];
    }

    /** 离开当前页时清掉其它视图的常驻资源 (轮询/键盘监听/DOM 订阅)。 */
    function cleanupOthers(keep) {
      Object.keys(views).forEach((name) => {
        if (name === keep) return;
        const v = views[name];
        if (v && typeof v.cleanup === 'function') v.cleanup();
      });
    }

    // 打开书籍 → 阅读器 (书库/书架共用)
    function openBook(book, backRoute) {
      store.set({ currentBook: book });
      store.set({ readerBackRoute: backRoute });
      // F30 (2026-08-08): 登记打开时间 → "最近阅读"有数据源 (last_opened_at)
      AiduLibraryService.open(book.id).then((r) => {
        if (r.ok) {
          const updated = { ...book, last_opened_at: Date.now() };
          store.set({ books: store.state.books.map((b) => (b.id === book.id ? updated : b)) });
        }
      });
      router.navigate('reader');
    }

    // ---- 路由注册 (所有 handler 都过模块守卫; 未启用 → 静默回默认落点) ----
    const register = (route, handler) => {
      router.register(route, (container) => {
        const safe = AiduRuntimeModules.guardRoute(caps, route);
        if (safe !== route) { router.navigate(safe); return; }
        handler(container);
      });
    };

    register('library', (container) => {
      shell.setActiveNav('library');
      cleanupOthers('library');
      const lv = view('library');
      if (lv._jobTimer) clearInterval(lv._jobTimer);
      lv.render(container);
      AiduLibraryService.list('original').then((res) => {
        if (res.ok) store.set({ books: res.data });
        else shell.showError('读书库失败: ' + res.error);
      });
    });

    // 旧成品架路由只做兼容重定向；译本现在统一显示在"我的书"的原书卡下。
    register('products', () => router.navigate('library'));

    register('bookshelf', (container) => {
      shell.setActiveNav('bookshelf');
      cleanupOthers('bookshelf');
      view('bookshelf').render(container);
    });

    register('prep', (container) => {
      shell.setActiveNav('prep');
      cleanupOthers('prep');
      view('prep').render(container);
    });

    register('settings', (container) => {
      shell.setActiveNav('settings');
      cleanupOthers('settings');
      view('settings').render(container);
    });

    // 阶段6 设计交付 §10: 模型中心并入设置 → 旧 models 路由重定向到设置
    register('models', () => {
      store.set({ settingsTab: 'models' });
      router.navigate('settings');
    });

    register('admin', (container) => {
      shell.setActiveNav('admin');
      cleanupOthers('admin');
      view('admin').render(container);
    });

    register('vocab', (container) => {
      shell.setActiveNav('vocab');
      cleanupOthers('vocab');
      // H1 (2026-08-11): 生词本页上半「今日队列」+ 下半「词表」; 点「开始复习」
      // 进入专注模式 (隐藏顶栏与词表), Esc/下滑退出、进度保留。
      if (store.state.reviewFocus) {
        store.set({ reviewFocus: false });
        shell.getNavEl() && shell.getNavEl().classList.add('focus-hidden');
        const rv = view('review');
        rv.render(container);
        rv.onExit = () => {
          const nav = shell.getNavEl && shell.getNavEl();
          if (nav) nav.classList.remove('focus-hidden');
          router.navigate('vocab');
        };
      } else {
        view('vocab').render(container);
      }
    });

    // V3 (2026-08-09): 桌面三栏背单词 —— 现在是生词本的模式; 路由保留做重定向。
    register('review', () => {
      store.set({ reviewFocus: true });
      router.navigate('vocab');
    });

    // N1 (2026-08-12): 向导可重入 —— 设置页「重新运行首次向导」跳到 #/wizard
    register('wizard', (container) => {
      shell.setActiveNav('');
      shell.setNavEnabled(false);
      cleanupOthers('wizard');
      const wv = view('wizard');
      wv.onDone = () => {
        const lv = views.library;
        if (lv && lv.setWizardIncomplete) lv.setWizardIncomplete(false);
        shell.setNavEnabled(true);
        router.navigate('library');
      };
      wv.render(container);
    });

    register('reader', (container) => {
      shell.setActiveNav('reader');
      const current = store.state.currentBook;
      if (!current) {
        router.navigate(defaultRoute);
        return;
      }
      // UX5 审计修复: 进阅读器前清掉其它视图的常驻资源 (review 键盘监听会静默给
      // 隐藏卡片打 SRS 分; library 的 5s 轮询会整个阅读期间空转)。
      cleanupOthers('reader');
      const rv = view('reader');
      rv.render(container);
      rv.onBack = () => router.navigate(store.state.readerBackRoute || defaultRoute);
      rv.open(current.id).catch((err) => shell.showError(String(err)));
    });

    // E3: 备料完成提示 (服务端没有备料, 不订阅)
    if (AiduRuntimeModules.hasModule(caps, 'prep')) {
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

    // ---- 3. 桌面端额外检查 (服务端没有数据根/向导概念) ----
    function runDesktopChecks() {
      if (!AiduRuntimeModules.hasModule(caps, 'wizard')) {
        startupLoading.remove();
        router.start();
        return;
      }
      const bootWizardCheck = () => {
        AiduModelService.wizardState().then((res) => {
          startupLoading.remove();
          if (!res.ok) throw new Error(res.error || '无法读取首次启动状态');
          if (res.ok && res.data && res.data.status === 'done') {
            wizardIncomplete = false;
            const lv = views.library;
            if (lv && lv.setWizardIncomplete) lv.setWizardIncomplete(false);
            shell.setNavEnabled(true);
            router.start();
          } else {
            // 向导未完成 → 全屏向导, 侧栏禁用 (只能从向导内「跳过」离开)
            wizardIncomplete = true;
            const lv = views.library;
            if (lv && lv.setWizardIncomplete) lv.setWizardIncomplete(true);
            shell.setNavEnabled(false);
            shell.setActiveNav('');
            viewContainer.innerHTML = '';
            const wv = view('wizard');
            wv.onDone = () => {
              wizardIncomplete = false;
              const l = views.library;
              if (l && l.setWizardIncomplete) l.setWizardIncomplete(false);
              shell.setNavEnabled(true);
              router.navigate('library');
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

    runDesktopChecks();
  }

  // ---- 启动 ----
  async function boot() {
    showStartupLoading();
    try {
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
      showFatal('连接服务器失败：' + String(e && e.message || e) +
        '\n请确认服务器已启动、地址正确; 手机与服务器需在同一网络或已配置公网入口。');
    }
  }

  boot();
})();
