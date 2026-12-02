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

      wrap.appendChild(this._appearanceCard());

      // 连接/同步状态 (P0-3): 复用同一个面板, 不另写一份状态文案
      this._wrap = wrap;
      if (global.AiduConnectionPanel && user) {
        this._panel = new AiduConnectionPanel();
        this._panel.render(wrap);
      }

      if (global.AiduAndroid && typeof AiduAndroid.changeServer === 'function') {
        const srv = el('section', 'me-card');
        srv.appendChild(el('div', 'settings-section-title', '主库连接'));
        const cur = typeof AiduAndroid.getServerUrl === 'function' ? AiduAndroid.getServerUrl() : '';
        if (cur) srv.appendChild(el('div', 'settings-hint', '当前主库: ' + cur));
        const switchBtn = el('button', 'btn-small', '切换主库地址');
        switchBtn.type = 'button';
        switchBtn.onclick = () => AiduAndroid.changeServer();
        srv.appendChild(switchBtn);
        wrap.appendChild(srv);
      }

      if (global.__TAURI__ === undefined) {
        const actions = el('section', 'me-card');
        actions.appendChild(el('div', 'settings-section-title', '会话'));
        actions.appendChild(el('div', 'settings-hint', '退出后回到登录页; 本机离线数据仍保留。'));
        const logout = el('button', 'btn-small btn-danger', '退出登录');
        logout.onclick = async () => {
          let pending = 0;
          if (user && global.AiduOffline && AiduOffline.outboxCount) {
            pending = await AiduOffline.outboxCount(user.id).catch(() => 0);
          }
          if (pending > 0 && global.AiduModal && AiduModal.confirm) {
            let ok = false;
            await new Promise((resolve) => {
              AiduModal.confirm({
                title: '还有未同步记录',
                message: '还有 ' + pending + ' 条离线学习记录未同步，退出后将保留在本机待下次该账号登录时同步。确定退出？',
                confirmText: '仍然退出',
                onConfirm: () => { ok = true; resolve(); },
                onCancel: () => { ok = false; resolve(); },
              });
            });
            if (!ok) return;
          }
          logout.disabled = true;
          try { if (global.AiduSyncEngine && AiduSyncEngine.stop) AiduSyncEngine.stop(); } catch (_) {}
          try { if (auth && auth.logout) await auth.logout(); } catch (_) { /* 失败也回登录页 */ }
          window.location.hash = '#/login';
          window.location.reload();
        };
        actions.appendChild(logout);
        wrap.appendChild(actions);
      }

      container.appendChild(wrap);
    }

    /**
     * 外观与主题 (docs/06 §页面 5): 明暗 / 五色系 / 纸纹 / 儿童大字。
     * 值存 localStorage 并由 services/appearance_service.js 应用到 body —— 与阅读器
     * 共用同一份设置; 阅读器自己只保留"自定义强调色"这一条私有例外。
     */
    _appearanceCard() {
      const section = el('section', 'me-card');
      section.appendChild(el('div', 'settings-section-title', '外观与主题'));
      const app = global.AiduAppearance;
      const cfg = (app && app.current && app.current()) || {
        mode: 'light', accent: 'clay', kid: false, grain: true,
      };
      const save = (patch) => {
        if (app && app.save) app.save(patch);
      };

      const modes = el('div', 'appearance-row');
      [['light', '浅色'], ['dark', '深色'], ['system', '跟随系统']].forEach(([key, label]) => {
        const b = el('button', 'appearance-chip' + (cfg.mode === key ? ' is-active' : ''), label);
        b.type = 'button';
        b.onclick = () => {
          save({ mode: key });
          Array.from(modes.children).forEach((x) => x.classList.remove('is-active'));
          b.classList.add('is-active');
        };
        modes.appendChild(b);
      });
      section.appendChild(modes);

      const accents = el('div', 'appearance-row appearance-accents');
      [['clay', '陶土'], ['sage', '青苔'], ['ocean', '海蓝'], ['rose', '蔷薇'], ['slate', '灰蓝']].forEach(([key, label]) => {
        const b = el('button', 'appearance-swatch' + (cfg.accent === key ? ' is-active' : ''));
        b.type = 'button';
        b.style.setProperty('--swatch', 'var(--swatch-' + key + ')');
        b.title = label;
        b.setAttribute('aria-label', label);
        b.onclick = () => {
          save({ accent: key });
          Array.from(accents.children).forEach((x) => x.classList.remove('is-active'));
          b.classList.add('is-active');
        };
        accents.appendChild(b);
      });
      section.appendChild(accents);

      section.appendChild(this._toggle('纸张微纹', cfg.grain, (on) => save({ grain: on })));
      section.appendChild(this._toggle('儿童大字', cfg.kid, (on) => save({ kid: on })));
      section.appendChild(
        el('div', 'settings-hint', '外观对书架、词库和阅读器同时生效；阅读器里的「自定义强调色」优先。')
      );
      return section;
    }

    _toggle(label, checked, onChange) {
      // 不用原生 checkbox: 13×13 的勾选框在手机上是 P3 基线里的"<44px 触控目标"违规项。
      // 这里用 44×44 的按钮开关 (开/关文字 + aria-pressed), 触控与读屏都达标。
      let on = !!checked;
      const row = el('div', 'appearance-toggle');
      row.appendChild(el('span', null, label));
      const btn = el('button', 'appearance-switch' + (on ? ' is-on' : ''), on ? '开' : '关');
      btn.type = 'button';
      btn.setAttribute('aria-pressed', on ? 'true' : 'false');
      btn.setAttribute('aria-label', label);
      btn.onclick = () => {
        on = !on;
        btn.textContent = on ? '开' : '关';
        btn.classList.toggle('is-on', on);
        btn.setAttribute('aria-pressed', on ? 'true' : 'false');
        onChange(on);
      };
      row.appendChild(btn);
      return row;
    }

    cleanup() {
      const host = this._wrap || this._container;
      if (host && host.__connectionCleanup) {
        try { host.__connectionCleanup(); } catch (_) { /* 忽略 */ }
        host.__connectionCleanup = null;
      }
      this._wrap = null;
      this._panel = null;
    }
  }

  global.MeView = MeView;
})(typeof window !== 'undefined' ? window : globalThis);
