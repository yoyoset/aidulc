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

      const wrap = el('div', 'settings-view admin-hub-view');
      const head = el('div', 'admin-hub-head');
      const titleWrap = el('div');
      titleWrap.appendChild(el('h1', null, admin ? '管理中枢' : '我的'));
      titleWrap.appendChild(el('div', 'settings-hint',
        admin
          ? '管理本地及云端备料任务、书库资源、成员权限与存储备份。'
          : '阅读数据保存在家里的服务器上, 换设备登录后仍是同一份进度。'));
      head.appendChild(titleWrap);
      if (admin) {
        const meBtn = el('button', 'btn-small', '我的 / 退出');
        meBtn.type = 'button';
        meBtn.onclick = () => { window.location.hash = '#/me'; };
        const refresh = el('button', 'btn-small', '↻ 刷新');
        refresh.type = 'button';
        refresh.onclick = () => this._refreshActive(panes);
        const actions = el('div', 'admin-head-actions');
        actions.append(meBtn, refresh);
        head.appendChild(actions);
      }
      wrap.appendChild(head);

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

      const booksPane = admin ? addTab('books', '书库管理') : null;
      const prepPane = admin ? addTab('prep', '备料中心') : null;
      const usersPane = admin ? addTab('users', '成员与权限') : null;
      const readingPane = !admin ? addTab('reading', '阅读偏好') : null;
      const aiPane = addTab('ai', 'AI 与词典');
      const syncPane = addTab('sync', admin ? '存储与热备' : '同步状态');
      const accountPane = !admin ? addTab('account', '账户') : null;

      let wanted = this.store && this.store.state && this.store.state.adminTab;
      // 深链接: #/dashboard?tab=users 可直接落到某个管理分区
      try {
        const qs = new URLSearchParams((window.location.hash.split('?')[1] || ''));
        if (qs.get('tab')) wanted = qs.get('tab');
      } catch (_) { /* 老浏览器无 URLSearchParams 时忽略 */ }
      if (wanted === 'keys') wanted = 'prep';
      if (wanted === 'devices') wanted = 'users';
      if (wanted && paneMap[wanted]) {
        if (this.store.set) this.store.set({ adminTab: null });
        this._activate(tabbar, panes, wanted);
      } else {
        this._activate(tabbar, panes, admin ? 'prep' : 'reading');
      }

      const layout = el('div', 'settings-layout');
      layout.append(tabbar, panes);
      wrap.appendChild(layout);
      container.appendChild(wrap);

      this._slots = { booksPane, prepPane, aiPane, syncPane, usersSlot: null, devicesSlot: null, connSlot: null, dataSlot: null, scope };
      // 分区渲染
      if (readingPane && global.SettingsReadingTab) new SettingsReadingTab().render(readingPane);
      if (prepPane && global.AdminPrepHubMgr) {
        this._prepHub = new AdminPrepHubMgr();
        this._prepHub.render(prepPane);
        if (prepPane.classList.contains('active')) this._prepHub.resume();
      }
      if (global.AdminAiSection) new AdminAiSection().render(aiPane, { scope });
      if (booksPane && global.AdminBooksSection) new AdminBooksSection().render(booksPane);
      if (usersPane) {
        const usersSlot = el('div', 'admin-users-slot');
        const devicesSlot = el('div', 'admin-devices-slot');
        usersPane.append(usersSlot, devicesSlot);
        this._slots.usersSlot = usersSlot;
        this._slots.devicesSlot = devicesSlot;
        if (global.AdminUsersMgr) new AdminUsersMgr().render(usersSlot);
        if (global.AdminDevicesSection) new AdminDevicesSection().render(devicesSlot);
      }
      if (syncPane) {
        const connSlot = el('div', 'admin-conn-slot');
        const dataSlot = el('div', 'admin-data-slot');
        syncPane.append(connSlot, dataSlot);
        this._slots.connSlot = connSlot;
        this._slots.dataSlot = dataSlot;
        if (admin && global.AiduConnectionPanel) new AiduConnectionPanel().render(connSlot);
        if (global.AdminDataSection) new AdminDataSection().render(dataSlot, { scope });
      }
      if (accountPane && global.AdminAccountSection) new AdminAccountSection().render(accountPane, { scope });
    }

    _refreshActive(panes) {
      const active = panes.querySelector('.settings-pane.active');
      const tab = active && active.dataset ? active.dataset.tab : '';
      const s = this._slots || {};
      if (tab === 'prep' && this._prepHub) { this._prepHub.resume(); return; }
      if (tab === 'books' && s.booksPane && global.AdminBooksSection) new AdminBooksSection().render(s.booksPane);
      else if (tab === 'ai' && s.aiPane && global.AdminAiSection) new AdminAiSection().render(s.aiPane, { scope: s.scope });
      else if (tab === 'users') {
        if (s.usersSlot && global.AdminUsersMgr) new AdminUsersMgr().render(s.usersSlot);
        if (s.devicesSlot && global.AdminDevicesSection) new AdminDevicesSection().render(s.devicesSlot);
      } else if (tab === 'sync') {
        if (s.connSlot && global.AiduConnectionPanel) {
          s.connSlot.innerHTML = '';
          new AiduConnectionPanel().render(s.connSlot);
        }
        if (s.dataSlot && global.AdminDataSection) new AdminDataSection().render(s.dataSlot, { scope: s.scope });
      }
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
