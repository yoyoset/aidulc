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
      wrap.appendChild(el('h1', null, '我的'));
      wrap.appendChild(el('div', 'settings-hint',
        admin
          ? '这台服务器归你管: 阅读数据、书包和 AI 配置都在这里。'
          : '阅读数据保存在家里的服务器上, 换设备登录后仍是同一份进度。'));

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
      const aiPane = addTab('ai', 'AI 查词服务');
      const booksPane = admin ? addTab('books', '书包管理') : null;
      const syncPane = addTab('sync', '同步与备份');
      const accountPane = addTab('account', '账户');

      const wanted = this.store && this.store.state && this.store.state.adminTab;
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
      if (global.AdminAiSection) new AdminAiSection().render(aiPane, { scope });
      if (booksPane && global.AdminBooksSection) new AdminBooksSection().render(booksPane);
      if (admin && global.SettingsSyncTab) new SettingsSyncTab().render(syncPane);
      if (global.AdminDataSection) new AdminDataSection().render(syncPane, { scope });
      if (global.AdminAccountSection) new AdminAccountSection().render(accountPane, { scope });
    }

    _activate(tabbar, panes, id) {
      tabbar.querySelectorAll('.settings-tab').forEach((x) => x.classList.toggle('active', x.dataset.tab === id));
      panes.querySelectorAll('.settings-pane').forEach((x) => x.classList.toggle('active', x.dataset.tab === id));
    }
  }

  global.AdminView = AdminView;
})(window);
