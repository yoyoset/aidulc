/**
 * main.js —— 应用入口 (P1): 初始化 bridge → store → shell → router → 各视图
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
  const shell = new ShellView(app);
  shell.render();
  shell.setStore(store); // P0-B: 顶栏同步 chip 点击直达设置同步区

  // 能力探测: 服务端模式 (13 Docker) 无本地 GPU 备料时隐藏备料台入口
  if (!window.__TAURI__) {
    fetch('/api/capabilities').then((r) => r.json()).then((res) => {
      if (res && res.ok && res.data && res.data.local_gpu_prep === false) {
        document.body.classList.add('aidulc-server-mode');
        const prepBtn = document.querySelector('[data-route="prep"]');
        if (prepBtn) prepBtn.style.display = 'none';
      }
    }).catch(() => {});
  }
  const startupLoading = document.createElement('div');
  startupLoading.className = 'app-loading';
  startupLoading.textContent = '正在启动 aidulc…';
  shell.getViewContainer().appendChild(startupLoading);

  const router = new AiduRouter(shell.getViewContainer());
  shell.setRouter(router);

  // ---- 视图实例 ----
  const libraryView = new LibraryView(store, 'original');
  const prepView = new PrepView(store);
  const settingsView = new SettingsView(store);
  const readerView = new ReaderView(store);
  const wizardView = new WizardView(store);
  const vocabView = new VocabView(store);
  const reviewView = new ReviewView(store);
  // L3 (2026-08-11): 「开始复习」要"同路由强制重渲染"进专注模式 —— 视图持有路由引用,
  // 不再靠 location.hash 赋同值 (赋同值不触发 hashchange, 点了没反应)。
  vocabView.setRouter(router);

  // ---- 首次运行: 向导拦截 ----
  // P0-1 (2026-11-09): 在向导拦截**之前**先确认数据根指针没失效。目标目录被删 /
  // 移动硬盘没插时, 后端本次会话已临时退回默认目录; 这里必须先弹「找不到书库」,
  // 不能让用户直接看到空书库还以为数据没了。
  const bootWizardCheck = () => {
    AiduModelService.wizardState().then((res) => {
      startupLoading.remove();
      if (!res.ok) throw new Error(res.error || '无法读取首次启动状态');
      if (res.ok && res.data && res.data.status === 'done') {
        libraryView.setWizardIncomplete(false);
        shell.setNavEnabled(true);
        router.start();
      } else {
        // 向导未完成 → 全屏向导, 侧栏禁用 (只能从向导内「跳过」离开)
        libraryView.setWizardIncomplete(true);
        shell.setNavEnabled(false);
        shell.setActiveNav('');
        shell.getViewContainer().innerHTML = '';
        wizardView.onDone = () => {
          libraryView.setWizardIncomplete(false);
          shell.setNavEnabled(true);
          router.navigate('library');
        };
        wizardView.render(shell.getViewContainer());
      }
    }).catch((err) => {
      startupLoading.remove();
      shell.getViewContainer().innerHTML = '';
      const error = document.createElement('div');
      error.className = 'global-error';
      error.textContent = '应用启动失败：' + String(err && err.message || err);
      shell.getViewContainer().appendChild(error);
    });
  };

  (function checkDataRoot() {
    if (!window.AiduMiscService || !AiduMiscService.dataRootStatus || !window.AiduMissingLibraryModal) {
      bootWizardCheck();
      return;
    }
    AiduMiscService.dataRootStatus().then((res) => {
      const d = res && res.ok && res.data;
      if (d && d.missing) {
        AiduMissingLibraryModal.show(d, bootWizardCheck);
      } else {
        bootWizardCheck();
      }
    }).catch(() => bootWizardCheck());
  })();

  // J0 (2026-08-11): 旧位置有数据 → 启动即提示迁移 (不等用户自己发现)。
  // 静默换目录 = 用户以为书丢了; 这里明确弹窗让用户决定。dry-run 先给数字再执行。
  (function checkMigration() {
    if (!window.AiduMiscService || !window.AiduModal) return;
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
    }, 800); // 等路由首屏渲染完再弹, 避免遮罩盖住加载
  })();

  // ---- 路由 ----
  router.register('library', (container) => {
    shell.setActiveNav('library');
    readerView.cleanup();
    prepView.cleanup();
    if (libraryView._jobTimer) clearInterval(libraryView._jobTimer);
    libraryView.render(container);
    AiduLibraryService.list('original').then((res) => {
      if (res.ok) store.set({ books: res.data });
      else shell.showError('读书库失败: ' + res.error);
    });
  });

  // 旧成品架路由只做兼容重定向；译本现在统一显示在“我的书”的原书卡下。
  router.register('products', () => router.navigate('library'));

  router.register('prep', (container) => {
    shell.setActiveNav('prep');
    readerView.cleanup();
    libraryView.cleanup();
    prepView.render(container);
    prepView.onOpenBook = (bookId, packDir) => {
       // G6: 任务完成 → 打开书籍 (译本现在归属于“我的书”中的原书)
       store.set({ currentBook: { id: bookId, title: packDir.split(/[\\/]/).pop() || bookId } });
       store.set({ readerBackRoute: 'library' });
      router.navigate('reader');
    };
  });

  router.register('settings', (container) => {
    shell.setActiveNav('settings');
    readerView.cleanup();
    prepView.cleanup();
    libraryView.cleanup();
    settingsView.render(container);
  });

  // 阶段6 设计交付 §10 item 4/8: 模型中心并入设置 → 旧 models 路由重定向到设置
  // UX 审计 (2026-08-09): 重定向时带 settingsTab 意图, 让"去模型中心"按钮直达模型中心
  // tab (此前落在设置默认的"系统与书库"页, 用户还要自己找)。
  router.register('models', () => {
    store.set({ settingsTab: 'models' });
    router.navigate('settings');
  });

  router.register('vocab', (container) => {
    shell.setActiveNav('vocab');
    readerView.cleanup();
    prepView.cleanup();
    libraryView.cleanup();
    reviewView.cleanup();
    // H1 (2026-08-11): 生词本页上半「今日队列」卡 + 下半「词表」。
    // 点「开始复习」进入专注模式 (隐藏顶栏与词表, 只留三栏), Esc/下滑退出、进度保留。
    if (store.state.reviewFocus) {
      store.set({ reviewFocus: false });
      shell.getNavEl() && shell.getNavEl().classList.add('focus-hidden');
      reviewView.render(container);
      reviewView.onExit = () => {
        const nav = shell.getNavEl && shell.getNavEl();
        if (nav) nav.classList.remove('focus-hidden');
        router.navigate('vocab');
      };
    } else {
      vocabView.render(container);
    }
  });

  // V3 (2026-08-09): 桌面三栏背单词 —— 现在是生词本的模式。H1 (2026-08-11):
  // 路由保留做重定向 (书签/旧入口不能断): 直接进 review = 生词本专注模式。
  router.register('review', (container) => {
    store.set({ reviewFocus: true });
    router.navigate('vocab');
  });

  // N1 (2026-08-12): 向导可重入 —— 设置页「重新运行首次向导」跳到 #/wizard
  router.register('wizard', (container) => {
    shell.setActiveNav('');
    // P1-4: 向导显示期间侧栏不可点, 只能从向导内「跳过」离开。
    shell.setNavEnabled(false);
    readerView.cleanup();
    prepView.cleanup();
    libraryView.cleanup();
    reviewView.cleanup();
    wizardView.onDone = () => {
      libraryView.setWizardIncomplete(false);
      shell.setNavEnabled(true);
      router.navigate('library');
    };
    wizardView.render(container);
  });

  // V4 (2026-08-09): 背单词右栏"在阅读器中打开" → 打开该书并跳到记录位置
  // H1 (2026-08-11): review 已重定向到 vocab, 返回路由也指向 vocab
  reviewView.onOpenInReader = (entry) => {
    store.set({ currentBook: { id: entry.edition_id, title: entry.edition_id } });
    store.set({ readerBackRoute: 'vocab' });
    store.set({ vocabJump: { chapter: entry.chapter_index, sentence: entry.sentence_index } });
    router.navigate('reader');
  };

  router.register('reader', (container) => {
    shell.setActiveNav('reader');
    const current = store.state.currentBook;
    if (!current) {
      // 没选书 → 回书库
      router.navigate('library');
      return;
    }
    // UX5 审计修复 (2026-08-13): 进阅读器前清掉其它视图的常驻资源 —— reviewView 的键盘
    // 监听会在阅读时和阅读器键位同时生效 (按 s/空格/数字会静默给隐藏卡片打 SRS 分, 数据污染);
    // libraryView 的 5s 任务轮询 + store 订阅会在整个阅读期间空转。其它路由都清, 唯独 reader 漏了。
    libraryView.cleanup();
    prepView.cleanup();
    reviewView.cleanup();
    readerView.render(container);
    readerView.onBack = () => router.navigate(store.state.readerBackRoute || 'library');
    readerView.open(current.id).catch(err => shell.showError(String(err)));
  });

  // 导入成功 → 提示下一步是"创建译本" (阶段2: 原书 ≠ 可阅读成品)
  libraryView.onImported = (count) => {
    store.set({ importedNotice: { count, ts: Date.now() } });
  };
  libraryView.onImportError = (err) => {
    shell.showError('导入失败: ' + err);
  };

  // 打开书籍 → 阅读器 (书库原版/成品架共用; 成品架返回成品架)
  const openBook = (book, backRoute) => {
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
  };
  libraryView.onOpenBook = (book) => openBook(book, 'library');

  // UX 审计 (2026-08-09): 任务完成 → 全局 toast (不管用户停在哪个页都能看到结果),
  // 长任务不再需要用户自己回来刷新才知道"完成了"。等 300ms 让收尾线程把状态落盘,
  // 以便区分成功/失败 (侧车只保证"跑完了", done/failed 由 Rust 按 bookpack 是否生成判定)。
  // E3: 偏好为开时, 启动就向系统要一次通知权限 (已授权/已拒绝时是空操作)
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
        // E3: 窗口不在前台时补一条系统通知 (在前台时页内 toast 已够)
        if (window.AiduNotify) AiduNotify.notifyJob(job);
        if (job.status === 'failed') {
          AiduToast.show(`《${name}》处理失败，去"阅读准备"查看原因`, 'error');
        } else {
          AiduToast.show(`《${name}》处理完成，可以开始阅读了`, 'success');
        }
      });
    }, 300);
  });
})();
