/**
 * views/me_view.js —— Client 的「我的」(P3-3a)
 *
 * 阅读者也要有可达的账户页: 看看自己是谁、能读哪些语种/标签、连接/同步状态、
 * 退出登录。管理动作 (用户管理/书包维护/存储) 不在这里 —— 那是 admin 模块。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function row(label, value) {
    const r = el('div', 'me-row');
    r.append(el('span', 'me-label', label), el('span', 'me-value', value));
    return r;
  }

  class MeView {
    constructor(store) {
      this.store = store;
      this._container = null;
      this._panel = null;
    }

    render(container) {
      this.cleanup();
      this._container = container;
      container.innerHTML = '';
      const wrap = el('div', 'me-view');
      const auth = global.AiduAuth;
      const user = (auth && auth.user && auth.user()) || null;

      wrap.appendChild(el('h1', null, '我的'));

      const account = el('section', 'me-card');
      account.appendChild(el('div', 'settings-section-title', '账户'));
      if (user) {
        account.appendChild(row('名字', user.name || user.id || '—'));
        account.appendChild(row('登录名', user.username || '—'));
        account.appendChild(row('角色', user.role === 'admin' ? '管理员' : '阅读者'));
        const langs = Array.isArray(user.languages) && user.languages.length ? user.languages : ['en'];
        account.appendChild(row('学习语种', langs.map((l) => String(l).toUpperCase()).join(' / ')));
        const tags = Array.isArray(user.allowed_tags) ? user.allowed_tags : [];
        account.appendChild(row('可见标签', tags.length ? tags.join('、') : '全部'));
      } else {
        account.appendChild(el('div', 'settings-hint', '当前是本机桌面形态, 没有登录账户。'));
      }
      wrap.appendChild(account);

      // 连接/同步状态 (P0-3): 复用同一个面板, 不另写一份状态文案
      if (global.AiduConnectionPanel && user) {
        this._panel = new AiduConnectionPanel();
        this._panel.render(wrap);
      }

      if (global.__TAURI__ === undefined) {
        const actions = el('section', 'me-card');
        actions.appendChild(el('div', 'settings-section-title', '会话'));
        actions.appendChild(el('div', 'settings-hint', '退出后回到登录页; 本机离线数据仍保留。'));
        const logout = el('button', 'btn-small btn-danger', '退出登录');
        logout.onclick = async () => {
          logout.disabled = true;
          try { if (auth && auth.logout) await auth.logout(); } catch (_) { /* 失败也回登录页 */ }
          window.location.hash = '#/login';
          window.location.reload();
        };
        actions.appendChild(logout);
        wrap.appendChild(actions);
      }

      container.appendChild(wrap);
    }

    cleanup() {
      if (this._container && this._container.__connectionCleanup) {
        try { this._container.__connectionCleanup(); } catch (_) { /* 忽略 */ }
        this._container.__connectionCleanup = null;
      }
      this._panel = null;
    }
  }

  global.MeView = MeView;
})(typeof window !== 'undefined' ? window : globalThis);
