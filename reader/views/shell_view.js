/**
 * views/shell_view.js —— 应用壳: 顶部导航 + 路由容器 + 全局错误条
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  /** L6 (2026-08-11): Material Symbols Rounded 图标 (本地打包字体, 不引 CDN)。
   *  统一顶栏右侧形态: 定宽图标 + tooltip/角标, 不再混用文字按钮与图标按钮。 */
  function icon(name, cls) {
    const i = el('span', 'icon-msr' + (cls ? ' ' + cls : ''), name);
    i.setAttribute('aria-hidden', 'true');
    return i;
  }
  // 顶栏定宽图标按钮: 图标 + 可选数字角标 + tooltip
  function iconBtn(name, tooltip, badgeText) {
    const b = el('button', 'app-nav-icon');
    b.title = tooltip || '';
    b.appendChild(icon(name));
    if (badgeText != null) {
      const badge = el('span', 'nav-count', String(badgeText));
      b.appendChild(badge);
    }
    return b;
  }

  // 导航图标 (rail 形态只留图标; 顶栏/侧边栏是图标+文字)。没有列出的路由退化为纯文字。
  const NAV_ICONS = {
    library: 'menu_book',
    bookshelf: 'menu_book',
    words: 'style',
    vocab: 'style',
    study: 'school',
    prep: 'progress_activity',
    me: 'person',
    admin: 'shield_person',
    settings: 'settings',
  };

  class ShellView {
    constructor(app) {
      this.app = app;       // #app 根元素
      this.router = null;   // 由 setRouter 补接 (main.js: render 后建 router)
      this.store = null;    // 由 setStore 补接 (P0-B: 顶栏同步 chip 点击直达设置同步区)
      this.navEl = null;
      this.errorEl = null;
      // P1-4 (2026-11-09): 首次向导未完成时禁用侧栏, 只能从向导内「跳过」离开
      this.navEnabled = true;
      // 2026-11-29 (Rev.2 §3.1): 后端声明的模块清单 (null = 未注入, 按桌面全量处理,
      // 兼容冒烟测试与旧调用方)。
      this.modules = null;
      this.tabbarEl = null;
      this.tabbarVisible = true;
    }

    /** 注入后端 modules; 未注入时保持桌面全量导航 (老行为)。 */
    setModules(modules) {
      this.modules = Array.isArray(modules) ? modules.slice() : null;
    }

    _hasModule(id) {
      if (!this.modules) return true;
      return this.modules.indexOf(id) >= 0;
    }

    /** 绑定路由 (main.js 先 render 后创建 router, 这里补接) */
    setRouter(router) {
      this.router = router;
    }

    /** 绑定 store (P0-B, 2026-08-10: 同步 chip 点击 → settingsTab=sync 意图) */
    setStore(store) {
      this.store = store;
    }

    _buildAccountChip() {
      const u = (global.AiduAuth && AiduAuth.user()) || { name: '我', role: 'user' };
      const btn = el('button', 'app-nav-link nav-account');
      btn.title = '个人菜单';
      const initial = (function (name) {
        const s = String(name || '?').trim();
        if (!s) return '?';
        if (/[\u4e00-\u9fff]/.test(s)) return s.slice(-1);
        return s.slice(0, 1).toUpperCase();
      })(u.name);
      btn.appendChild(el('span', 'nav-account-avatar', initial));
      btn.appendChild(el('span', 'nav-account-name', u.name || u.username || '我'));
      const menu = el('div', 'nav-account-menu');
      menu.hidden = true;
      const addItem = (label, fn, cls) => {
        const item = el('button', 'nav-account-item' + (cls ? ' ' + cls : ''), label);
        item.onclick = () => { menu.hidden = true; fn(); };
        menu.appendChild(item);
      };
      if (u.role === 'admin' && this._hasModule('admin')) {
        addItem('管理面板', () => this.router && this.router.navigate('admin'));
      }
      addItem('阅读与语言偏好', () => {
        if (this.router) this.router.navigate(this._hasModule('study') ? 'study' : 'settings');
      });
      addItem('退出登录', async () => {
        await AiduAuth.logout();
        window.location.hash = '#/login';
        window.location.reload();
      }, 'danger');
      btn.onclick = (ev) => {
        ev.stopPropagation();
        menu.hidden = !menu.hidden;
      };
      if (typeof document !== 'undefined') {
        document.addEventListener('click', () => { menu.hidden = true; });
      }
      const wrap = el('span', 'nav-account-wrap');
      wrap.append(btn, menu);
      return wrap;
    }

    render() {
      this.app.innerHTML = '';

      // 阶段6 设计交付 §01/§10 item 3: 三层导航 —— 左「我的书·生词本」右「处理中(n)·同步·设置」
      // H1 (2026-08-11): 顶栏回到两个每日目的地「我的书 / 生词本」—— 背单词是生词本的
      // 模式 (入口在生词本页「今日队列」卡), 不是第三个 tab。
      // L6 (2026-08-11): 去掉「导入」(书库页已有导入格, 顶栏再放是重复入口); 右侧统一为
      // 定宽图标形态 (处理中带角标 / 同步状态 / 设置齿轮), 用户选择器「我」放最左紧邻品牌
      // (不定长文字, 放右侧会撑乱图标对齐)。
      this.navEl = el('nav', 'app-nav');
      const brand = el('span', 'app-brand', 'aidulc 精读工作站');
      this.navEl.appendChild(brand);

      // 2.0 (Jellyfin 模式): Web 端身份由登录会话决定, 顶栏不再提供"切换成员"下拉
      // (那等于让任何拿到浏览器的人改别人数据)。桌面端仍是本机单人多档案, 保留旧行为。
      if (global.AiduAuth && AiduAuth.isWeb && AiduAuth.isWeb()) {
        this.navEl.appendChild(this._buildAccountChip());
      } else if (global.AiduUserService) {
        const userSel = el('select', 'app-nav-link nav-user-select');
        userSel.title = '切换用户';
        const NEW_USER_VALUE = '__new__';
        // 删除当前用户按钮: 只有"空用户"(名下无任何数据)才能删, 后端会校验;
        // 用户列表只剩 1 个时隐藏, 避免删到 0 个。
        const delUserBtn = el('button', 'app-nav-link', '🗑');
        delUserBtn.title = '删除当前用户(仅空用户可删)';
        delUserBtn.setAttribute('aria-label', delUserBtn.title);
        const renderUsers = (users) => {
          userSel.innerHTML = '';
          users.forEach((u) => {
            const opt = el('option', null, u.name || u.id);
            opt.value = u.id;
            userSel.appendChild(opt);
          });
          const newOpt = el('option', null, '＋ 新建成员');
          newOpt.value = NEW_USER_VALUE;
          userSel.appendChild(newOpt);
          userSel.value = AiduUserService.currentId();
          delUserBtn.style.display = (users.length > 1) ? '' : 'none';
        };
        const usersRefresh = () => {
          AiduUserService.list().then((res) => {
            if (!res.ok) return;
            renderUsers(res.data || []);
          });
        };
        usersRefresh();
        userSel.onchange = async () => {
          if (userSel.value === NEW_USER_VALUE) {
            const name = global.AiduPromptModal
              ? await AiduPromptModal.ask({ title: '新建成员', message: '新成员名字 (如"孩子")。', confirmText: '创建' })
              : (global.window.prompt ? window.prompt('新成员名字 (如"孩子"):', '') : null);
            if (!name || !name.trim()) {
              userSel.value = AiduUserService.currentId();
              return;
            }
            AiduUserService.create(name.trim()).then((r) => {
              if (!r.ok) {
                userSel.value = AiduUserService.currentId();
                if (typeof AiduToast !== 'undefined') AiduToast.show('新建成员失败: ' + r.error, 'error');
                return;
              }
              const nu = r.data;
              AiduUserService.setCurrent(nu.id);
              usersRefresh();
              if (typeof AiduToast !== 'undefined') {
                AiduToast.show('已新建「' + nu.name + '」。这位成员还没连同步, 去设置页邀请。', 'info');
              }
              if (this.router) {
                const hash = (window.location.hash || '#/library').replace('#/', '');
                this.router.navigate(hash);
              }
            });
            return;
          }
          AiduUserService.setCurrent(userSel.value);
          usersRefresh();
          if (this.router) {
            const hash = (window.location.hash || '#/library').replace('#/', '');
            this.router.navigate(hash);
          }
        };
        delUserBtn.onclick = () => {
          const id = userSel.value;
          AiduModal.confirm({
            title: '删除当前用户?',
            message: '只有完全没有任何数据的用户才能删除。',
            confirmText: '删除',
            danger: true,
            onConfirm: () => AiduUserService.delete(id).then((r) => {
              if (!r.ok) {
                if (typeof AiduToast !== 'undefined') AiduToast.show('删除失败: ' + r.error, 'error');
                return;
              }
              if (typeof AiduToast !== 'undefined') AiduToast.show('已删除用户', 'info');
              AiduUserService.list().then((lr) => {
                const remaining = lr.data || [];
                if (remaining.length) AiduUserService.setCurrent(remaining[0].id);
                usersRefresh();
                if (this.router) {
                  const hash = (window.location.hash || '#/library').replace('#/', '');
                  this.router.navigate(hash);
                }
              });
            }),
          });
        };
        this.navEl.appendChild(userSel);
        this.navEl.appendChild(delUserBtn);
        if (typeof window.addEventListener === 'function') {
          window.addEventListener('aidulc:user-changed', () => {
            if (global.AiduUserService) userSel.value = AiduUserService.currentId();
          });
        }
      }

      // 两个每日目的地 (文字按钮, 与右侧图标按钮区分: 左侧导航是"去哪儿", 右侧是"状态/工具")
      const left = el('div', 'app-nav-links app-nav-left');
      // 2026-11-29: 导航由后端 modules 决定 —— 服务端是「书架 · 生词本」,
      // 桌面端仍是「我的书 · 生词本」; 不再靠 CSS/隐藏按钮打补丁。
      const items = (!this.modules && global.AiduRuntimeModules)
        ? global.AiduRuntimeModules.navItems(null).map((x) => [x.route, x.label])
        : (this.modules && global.AiduRuntimeModules)
          ? global.AiduRuntimeModules.navItems({ modules: this.modules }).map((x) => [x.route, x.label])
          : [['library', '我的书'], ['vocab', '生词本']];
      let vocabDueBadge = null;
      items.forEach(([route, label]) => {
        const a = el('button', 'app-nav-link');
        a.dataset.route = route;
        a.title = label;
        a.setAttribute('aria-label', label);
        const iconName = NAV_ICONS[route];
        if (iconName) a.appendChild(icon(iconName));
        a.appendChild(el('span', 'nav-link-label', label));
        a.onclick = () => this.router.navigate(route);
        if (route === 'vocab') {
          vocabDueBadge = el('span', 'nav-count', '0');
          a.appendChild(vocabDueBadge);
        }
        left.appendChild(a);
      });
      // K9 (2026-08-14): 生词到期数此前只在生词本页内"今日队列"卡片可见, 不主动点进去
      // 完全看不到——SRS 效果依赖按时复习, 镜像"处理中(n)"已有的顶栏角标机制补上。
      if (global.AiduDictionaryService && global.AiduReviewCore) {
        const refreshVocabDue = () => AiduDictionaryService.vocabAll('default').then((res) => {
          if (!res.ok || !vocabDueBadge) return;
          const entries = res.data || [];
          const q = AiduReviewCore.buildQueue(entries, Date.now());
          const due = q ? (q.counts.review || 0) + (q.counts.learning || 0) + (q.counts.new || 0) : 0;
          vocabDueBadge.textContent = String(due);
        });
        refreshVocabDue();
        setInterval(refreshVocabDue, 60000).unref?.();
        if (typeof window.addEventListener === 'function') {
          window.addEventListener('aidulc:user-changed', () => setTimeout(refreshVocabDue, 50));
        }
      }
      // 右侧: 统一定宽图标 (处理中带角标 / 同步状态 / 设置齿轮 / 我的)
      const right = el('div', 'app-nav-links app-nav-right');
      // 处理中(n): 只有启用了备料的形态才有这个入口 (服务端不再出现)
      let prepBtn = null;
      if (this._hasModule('prep')) {
        prepBtn = iconBtn('progress_activity', '处理中', '0');
        prepBtn.dataset.route = 'prep';
        prepBtn.onclick = () => this.router.navigate('prep');
        right.appendChild(prepBtn);
        if (global.AiduJobService) {
          const refresh = () => global.AiduJobService.list().then((res) => {
            if (!res.ok) return;
            const count = (res.data || []).filter((job) => ['queued', 'running', 'paused'].includes(job.status)).length;
            const badge = prepBtn.querySelector && prepBtn.querySelector('.nav-count');
            if (badge) badge.textContent = String(count);
          });
          refresh();
          setInterval(refresh, 5000).unref?.();
        }
      }
      // V6 (2026-08-09): 同步状态 —— L6 改成图标 + tooltip, 不用文字块 (离线↔已同步切换
      // 时右侧不因文字长度位移)。2026-11-29: 目标页随形态变化 —— 桌面前往设置同步区,
      // 服务端前往「我的 → 同步与备份」。
      if (global.AiduSyncEngine && global.AiduUserService && (this._hasModule('settings') || this._hasModule('admin'))) {
        const syncBtn = iconBtn('cloud_done', '同步状态 · 点击进入连接设置');
        syncBtn.dataset.route = this._hasModule('settings') ? 'settings' : 'admin';
        syncBtn.classList.add('nav-sync');
        right.appendChild(syncBtn);
        syncBtn.onclick = () => {
          if (this.store) {
            this.store.set(this._hasModule('settings') ? { settingsTab: 'sync' } : { adminTab: 'sync' });
          }
          if (this.router) this.router.navigate(this._hasModule('settings') ? 'settings' : 'admin');
        };
        const refreshSync = () => {
          const s = AiduSyncEngine.summary();
          const d = global.AiduConnectionStatus
            ? AiduConnectionStatus.describe(s)
            : { icon: 'cloud_queue', label: '同步', state: 'unconfigured' };
          const iconEl = syncBtn.querySelector && syncBtn.querySelector('.icon-msr');
          if (iconEl) iconEl.textContent = d.icon;
          syncBtn.className = 'app-nav-icon nav-sync nav-sync-' + d.state;
          syncBtn.title = d.label + (d.pending ? ' · ' + d.pending + ' 条待推' : '') + ' · 点击进入连接设置';
        };
        refreshSync();
        if (typeof window.addEventListener === 'function') {
          window.addEventListener('aidulc:sync-state', refreshSync);
          window.addEventListener('aidulc:user-changed', () => setTimeout(refreshSync, 50));
        }
      }
      // 设置齿轮 (仅桌面/备料形态; 服务端用「我的」)
      if (this._hasModule('settings')) {
        const settingsBtn = iconBtn('settings', '设置');
        settingsBtn.dataset.route = 'settings';
        settingsBtn.setAttribute('aria-label', '设置');
        settingsBtn.onclick = () => this.router.navigate('settings');
        right.appendChild(settingsBtn);
      }
      // 2026-11-29 (§3.3): 服务端叫「我的」不叫「管理」—— reader 设备不该看到管理语义。
      // 2.0: Web 端已有左上账户菜单 (含管理面板入口), 右侧不再重复一个人形按钮。
      const webAccount = !!(global.AiduAuth && AiduAuth.isWeb && AiduAuth.isWeb());
      if (!webAccount) {
        const meRoute = this._hasModule('admin') ? 'admin' : (this._hasModule('me') ? 'me' : '');
        if (meRoute) {
          const meBtn = iconBtn('person', '我的');
          meBtn.dataset.route = meRoute;
          meBtn.setAttribute('aria-label', '我的');
          meBtn.onclick = () => this.router.navigate(meRoute);
          right.appendChild(meBtn);
        }
      }
      this.navEl.append(left, right);

        // 全局错误条 (3.5: 后台失败必须可见)
      this.errorEl = el('div', 'global-error');
      this.errorEl.style.display = 'none';

      // 路由容器
      this.viewContainer = el('div', 'app-view');

      // 2026-11-29 (Rev.2 §3.2-1): 移动端底部 Tab 栏 (<768px 由 mobile.css 显示)。
      // 桌面端保留顶部横向导航, 两者共用 modules 推导出的入口。
      this.tabbarEl = this._buildTabbar();
      this.app.append(this.navEl, this.errorEl, this.viewContainer, this.tabbarEl);
      this._applyNavEnabled();
      this._bindViewport();
    }

    _buildTabbar() {
      const bar = el('nav', 'app-tabbar');
      const tabs = [];
      if (this._hasModule('bookshelf')) tabs.push(['bookshelf', '书架', 'menu_book']);
      else if (this._hasModule('library')) tabs.push(['library', '我的书', 'menu_book']);
      // 2.1: 底栏第三个位置优先给纯词库 (#/words); 旧服务端仍回落到学习/生词本
      if (this._hasModule('words')) tabs.push(['words', '词库', 'style']);
      else if (this._hasModule('study')) tabs.push(['study', '学习', 'school']);
      else if (this._hasModule('vocab')) tabs.push(['vocab', '生词本', 'style']);
      if (this._hasModule('admin')) tabs.push(['admin', '我的', 'person']);
      else if (this._hasModule('me')) tabs.push(['me', '我的', 'person']);
      else if (this._hasModule('settings')) tabs.push(['settings', '设置', 'settings']);
      tabs.forEach(([route, label, iconName]) => {
        const b = el('button', 'app-tabbar-item');
        b.dataset.route = route;
        const i = el('span', 'icon-msr', iconName);
        i.setAttribute('aria-hidden', 'true');
        b.append(i, el('span', 'app-tabbar-label', label));
        b.onclick = () => this.router && this.router.navigate(route);
        bar.appendChild(b);
      });
      return bar;
    }

    /** 阅读器/专注模式隐藏底部 Tab (Rev.2 §3.2-1)。 */
    setTabbarVisible(visible) {
      this.tabbarVisible = visible !== false;
      if (this.tabbarEl) this.tabbarEl.classList.toggle('tabbar-hidden', !this.tabbarVisible);
    }

    _bindViewport() {
      if (!global.AiduViewport || this._offViewport) return;
      const apply = (mobile) => document.body.classList.toggle('viewport-mobile', !!mobile);
      apply(AiduViewport.isMobile());
      this._offViewport = AiduViewport.onChange(apply);
    }

    /** P1-4 (2026-11-09): 向导显示时禁用整个侧栏 (按钮 + 成员下拉),
     *  避免用户从顶栏直接跳走, 留下没走完的首次设置。 */
    setNavEnabled(enabled) {
      this.navEnabled = !!enabled;
      this._applyNavEnabled();
    }

    _applyNavEnabled() {
      if (!this.navEl) return;
      const enabled = this.navEnabled !== false;
      this.navEl.classList.toggle('nav-disabled', !enabled);
      this.navEl.querySelectorAll('button').forEach((b) => { b.disabled = !enabled; });
      this.navEl.querySelectorAll('select').forEach((s) => { s.disabled = !enabled; });
      // 向导/全屏流程中底部 Tab 也不该能点走 (用独立 class, 不覆盖 setTabbarVisible 的状态)
      if (this.tabbarEl) this.tabbarEl.classList.toggle('tabbar-disabled', !enabled);
    }

    showError(msg) {
      this.errorEl.textContent = msg;
      this.errorEl.style.display = 'block';
    }

    clearError() {
      this.errorEl.style.display = 'none';
    }

    getViewContainer() {
      return this.viewContainer;
    }

    /** H1: 顶栏元素 (专注模式隐藏用) */
    getNavEl() {
      return this.navEl;
    }

    setActiveNav(route) {
      this.navEl.querySelectorAll('.app-nav-link, .app-nav-icon').forEach(b => {
        b.classList.toggle('active', b.dataset.route === route);
      });
      if (this.tabbarEl) {
        this.tabbarEl.querySelectorAll('.app-tabbar-item').forEach((b) => {
          b.classList.toggle('active', b.dataset.route === route);
        });
      }
    }
  }

  global.ShellView = ShellView;
})(window);
