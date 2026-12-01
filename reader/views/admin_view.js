/**
 * views/admin_view.js —— 服务端「我的」(Rev.2 §3.3, 2026-11-29)
 *
 * 替代服务端下的 SettingsView（那个继续完整服务桌面端, 不动）。这里只放
 * 「账号/设备能改的东西」: 阅读偏好 / AI 查词服务 / 书包管理 / 同步与备份 / 账户。
 * 没有模型中心、没有数据目录、没有备料 —— 服务端不存在这些概念。
 *
 * 注意: 前端按 `scope` 隐藏分区只是体验; 真正的权限校验在 Phase 1b 的后端 ACL,
 * 不要以为这里藏起来就安全了。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function scopeOf(store) {
    const caps = global.AiduRuntimeModules ? AiduRuntimeModules.getCapabilities() : null;
    if (caps && caps.scope) return caps.scope;
    if (store && store.state && store.state.capabilities && store.state.capabilities.scope) {
      return store.state.capabilities.scope;
    }
    return 'admin';
  }

  class AdminView {
    constructor(store) {
      this.store = store;
    }

    render(container) {
      container.innerHTML = '';
      const scope = scopeOf(this.store);
      const admin = scope !== 'reader';

      const wrap = el('div', 'settings-view');
      wrap.appendChild(el('h1', null, admin ? '管理面板' : '我的'));
      wrap.appendChild(el('div', 'settings-hint',
        admin
          ? '这台服务器归你管: 阅读数据、书包和 AI 配置都在这里。'
          : '阅读数据保存在家里的服务器上, 换设备登录后仍是同一份进度。'));
      const capsForAuth = global.AiduRuntimeModules ? AiduRuntimeModules.getCapabilities() : null;
      // 2.0: 账户鉴权是默认路径; `auth_required=false` 只表示没设引导口令 AIDULC_AUTH_TOKEN,
      // 不再意味着"谁都能进"。旧提示会吓到用户, 已删除。
      void capsForAuth;

      const tabbar = el('div', 'settings-tabs');
      const panes = el('div', 'settings-panes');
      const paneMap = {};
      const addTab = (id, label) => {
        const pane = el('div', 'settings-pane');
        pane.dataset.tab = id;
        paneMap[id] = pane;
        panes.appendChild(pane);
        const tab = el('button', 'settings-tab', label);
        tab.type = 'button';
        tab.dataset.tab = id;
        tab.onclick = () => this._activate(tabbar, panes, id);
        tabbar.appendChild(tab);
        return pane;
      };

      const readingPane = addTab('reading', '阅读偏好');
      // 2.1: 备料中心是管理中枢的第 2 个分区 (docs/04 §3.1), 入口不再"失踪"
      const prepPane = admin ? addTab('prep', '备料中心') : null;
      const aiPane = addTab('ai', 'AI 与词典');
      const booksPane = admin ? addTab('books', '书库与标签') : null;
      const usersPane = admin ? addTab('users', '用户与权限') : null;
      const keysPane = admin ? addTab('keys', '制片密钥') : null;
      const devicesPane = admin ? addTab('devices', '设备与令牌') : null;
      const syncPane = addTab('sync', '热备与迁移');
      const accountPane = addTab('account', '账户');

      let wanted = this.store && this.store.state && this.store.state.adminTab;
      // 深链接: #/dashboard?tab=users 可直接落到某个管理分区
      try {
        const qs = new URLSearchParams((window.location.hash.split('?')[1] || ''));
        if (qs.get('tab')) wanted = qs.get('tab');
      } catch (_) { /* 老浏览器无 URLSearchParams 时忽略 */ }
      if (wanted && paneMap[wanted]) {
        if (this.store.set) this.store.set({ adminTab: null });
        this._activate(tabbar, panes, wanted);
      } else {
        this._activate(tabbar, panes, 'reading');
      }

      const layout = el('div', 'settings-layout');
      layout.append(tabbar, panes);
      wrap.appendChild(layout);
      container.appendChild(wrap);

      // 分区渲染: 阅读偏好复用桌面端同一套控件 (主题/主题色/儿童模式)
      if (global.SettingsReadingTab) new SettingsReadingTab().render(readingPane);
      if (prepPane && global.AdminPrepHubMgr) {
        this._prepHub = new AdminPrepHubMgr();
        this._prepHub.render(prepPane);
        // render 里的 _activate 发生在实例创建之前, 这里补一次"当前就在备料分区"
        if (prepPane.classList.contains('active')) this._prepHub.resume();
      }
      if (global.AdminAiSection) new AdminAiSection().render(aiPane, { scope });
      if (booksPane && global.AdminBooksSection) new AdminBooksSection().render(booksPane);
      if (usersPane && global.AdminUsersMgr) new AdminUsersMgr().render(usersPane);
      if (keysPane && global.AdminIngestMgr) new AdminIngestMgr().render(keysPane);
      if (devicesPane && global.AdminDevicesSection) new AdminDevicesSection().render(devicesPane);
      if (admin && global.AiduConnectionPanel) new AiduConnectionPanel().render(syncPane);
      if (global.AdminDataSection) new AdminDataSection().render(syncPane, { scope });
      if (global.AdminAccountSection) new AdminAccountSection().render(accountPane, { scope });
    }

    _activate(tabbar, panes, id) {
      tabbar.querySelectorAll('.settings-tab').forEach((x) => x.classList.toggle('active', x.dataset.tab === id));
      panes.querySelectorAll('.settings-pane').forEach((x) => x.classList.toggle('active', x.dataset.tab === id));
      if (this._prepHub) {
        if (id === 'prep') this._prepHub.resume();
        else this._prepHub.pause();
      }
    }

    /** main.js 的 cleanupOthers 会调这里: 备料中心的轮询/SSE 订阅不能留在后台 */
    cleanup() {
      if (this._prepHub && this._prepHub.cleanup) this._prepHub.cleanup();
      this._prepHub = null;
    }
  }

  global.AdminView = AdminView;
})(window);
