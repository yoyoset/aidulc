/**
 * views/auth/login_view.js —— 选人登录页 + 首次建管引导 (Aidulc 2.0)
 *
 * Jellyfin 式: 先看头像列表 → 点头像 → 输口令/PIN。管理员给幼儿号开过"免 PIN"
 * 的账户点一下直接进。服务器尚未初始化时, 同一页面变成"创建管理员"表单。
 *
 * 只负责界面; 会话存取在 services/auth_client.js。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function initials(name) {
    const s = String(name || '?').trim();
    if (!s) return '?';
    if (/[\u4e00-\u9fff]/.test(s)) return s.slice(-1);
    const parts = s.split(/\s+/).filter(Boolean);
    if (parts.length > 1) return (parts[0][0] + parts[1][0]).toUpperCase();
    return s.slice(0, 1).toUpperCase();
  }

  class LoginView {
    constructor(app) {
      this.app = app;
      this.onDone = null;
      this.state = { initialized: false, users: [], selected: null };
    }

    async render() {
      this.app.innerHTML = '';
      const root = el('div', 'auth-page');
      this.root = root;
      this.app.appendChild(root);
      const boot = await AiduAuth.bootstrap();
      if (!boot.ok || !boot.data) {
        root.appendChild(this._errorCard('无法连接服务器: ' + (boot.error || '未知错误')));
        return;
      }
      this.state.initialized = !!boot.data.initialized;
      this.state.users = boot.data.users || [];
      if (!this.state.initialized) this._renderSetup();
      else this._renderPicker();
    }

    _errorCard(msg) {
      const shell = this._shell();
      const panel = el('section', 'auth-panel');
      const card = el('div', 'auth-panel-head');
      card.appendChild(el('h2', 'auth-title', '连接失败'));
      card.appendChild(el('p', 'auth-hint', msg));
      const retry = el('button', 'auth-submit', '重试');
      retry.type = 'button';
      retry.onclick = () => this.render();
      panel.append(card, retry);
      shell.appendChild(panel);
      return shell;
    }

    /** 页面骨架: 左侧品牌区 + 右侧登录面板 (窄屏自动叠成一列)。 */
    _shell() {
      const shell = el('div', 'auth-shell');
      shell.appendChild(this._hero());
      return shell;
    }

    _hero() {
      const hero = el('aside', 'auth-hero');
      const brand = el('div', 'auth-brand');
      brand.appendChild(el('span', 'auth-logo', 'a'));
      const word = el('span', 'auth-word');
      word.appendChild(el('strong', null, 'aidulc'));
      word.appendChild(el('small', null, 'READ · SHADOW · LEARN'));
      brand.appendChild(word);
      hero.appendChild(brand);

      const copy = el('div', 'auth-hero-copy');
      copy.appendChild(el('h1', null, '把整本书,'));
      copy.appendChild(el('h1', null, '读成自己的话。'));
      copy.appendChild(el('p', null, '逐句精读 · 跟读对齐 · 生词与语料，读完就沉淀成你自己的表达。'));
      hero.appendChild(copy);

      const foot = el('div', 'auth-hero-foot');
      foot.appendChild(el('span', 'auth-dot'));
      foot.appendChild(el('span', null, '私有服务器 · 数据只在家里'));
      hero.appendChild(foot);
      return hero;
    }

    _panel(title, subtitle) {
      const panel = el('section', 'auth-panel');
      const head = el('div', 'auth-panel-head');
      head.appendChild(el('h2', 'auth-title', title));
      if (subtitle) head.appendChild(el('p', 'auth-hint', subtitle));
      panel.appendChild(head);
      this.panelEl = panel;
      return panel;
    }

    /* ---------- 首次建管 ---------- */
    _renderSetup() {
      this.root.innerHTML = '';
      const shell = this._shell();
      const panel = this._panel('创建管理员', '这台服务器第一次启动。管理员负责书库、成员和全局 AI。');
      const form = el('form', 'auth-form');
      const username = this._field(form, '登录名', 'text', 'admin', 'autocomplete=username');
      const name = this._field(form, '显示昵称', 'text', '我', 'autocomplete=nickname');
      const password = this._field(form, '口令（至少 6 位）', 'password', '••••••••', 'autocomplete=new-password');
      const confirm = this._field(form, '再输一次', 'password', '••••••••', 'autocomplete=new-password');
      const err = el('div', 'auth-error');
      const submit = el('button', 'auth-submit', '创建并进入');
      submit.type = 'submit';
      form.append(err, submit);
      form.onsubmit = async (ev) => {
        ev.preventDefault();
        err.textContent = '';
        if (password.value.length < 6) { err.textContent = '口令至少 6 位'; return; }
        if (password.value !== confirm.value) { err.textContent = '两次输入的口令不一致'; return; }
        submit.disabled = true;
        submit.textContent = '创建中…';
        const res = await AiduAuth.setup(username.value.trim(), name.value.trim(), password.value);
        submit.disabled = false;
        submit.textContent = '创建并进入';
        if (!res.ok) { err.textContent = res.error || '创建失败'; return; }
        this._done();
      };
      panel.appendChild(form);
      shell.appendChild(panel);
      this.root.appendChild(shell);
      username.focus();
    }

    /* ---------- 选人登录 ---------- */
    _renderPicker() {
      this.root.innerHTML = '';
      const single = this.state.users.length === 1;
      const shell = this._shell();
      const panel = this._panel(
        single ? '登录' : '选择账户',
        single ? '输入口令或 PIN 继续。' : '点一下自己的头像开始。'
      );
      if (!single) {
        const grid = el('div', 'auth-avatars');
        this.state.users.forEach((u) => {
          const btn = el('button', 'auth-avatar');
          btn.type = 'button';
          btn.dataset.user = u.id;
          btn.appendChild(this._avatarCircle(u));
          btn.appendChild(el('span', 'auth-avatar-name', u.name || u.username));
          btn.appendChild(el('span', 'auth-avatar-role', u.role === 'admin' ? '管理员' : '学习者'));
          btn.onclick = () => this._pick(u);
          grid.appendChild(btn);
        });
        panel.appendChild(grid);
      }
      this.credPanel = el('div', 'auth-cred');
      panel.appendChild(this.credPanel);
      shell.appendChild(panel);
      this.root.appendChild(shell);
      // 只有一位成员时少点一步: 直接展开该账户的口令区 (多人仍先选人)
      if (single) this._pick(this.state.users[0], true);
    }

    _avatarCircle(u) {
      const circle = el('span', 'auth-avatar-circle', initials(u.name || u.username));
      // 每个账户一个稳定的色相偏移, 多个成员时更容易一眼区分 (仍来自主题令牌)
      const seed = String(u.id || u.username || 'x').split('').reduce((a, c) => a + c.charCodeAt(0), 0);
      circle.style.setProperty('--auth-hue', String(seed % 360));
      return circle;
    }

    _pick(user, singleMode) {
      this.state.selected = user;
      const panel = this.credPanel;
      panel.innerHTML = '';
      panel.classList.add('is-open');

      const head = el('div', 'auth-cred-head');
      head.appendChild(this._avatarCircle(user));
      const who = el('div', 'auth-cred-who');
      who.appendChild(el('strong', null, user.name || user.username));
      who.appendChild(el('span', null, user.role === 'admin' ? '管理员 · 可管理书库与成员' : '学习者'));
      head.appendChild(who);
      panel.appendChild(head);

      if (user.pin_less) {
        const err = el('div', 'auth-error');
        const go = el('button', 'auth-submit', '直接进入');
        go.type = 'button';
        go.onclick = () => {
          err.textContent = '';
          go.disabled = true;
          go.textContent = '进入中…';
          this._submit(user, '', (msg) => {
            err.textContent = msg;
            go.disabled = false;
            go.textContent = '直接进入';
          });
        };
        panel.append(err, go);
        return;
      }
      const form = el('form', 'auth-form auth-form-compact');
      const pwd = this._field(form, user.role === 'admin' ? '口令' : '口令 / PIN', 'password', '••••••••', 'autocomplete=current-password');
      const err = el('div', 'auth-error');
      const row = el('div', 'auth-actions');
      if (!singleMode) {
        const back = el('button', 'auth-link', '换个人');
        back.type = 'button';
        back.onclick = () => {
          panel.classList.remove('is-open');
          panel.innerHTML = '';
        };
        row.appendChild(back);
      } else {
        row.appendChild(el('span', 'auth-hint', ''));
      }
      const submit = el('button', 'auth-submit auth-submit-inline', '进入');
      submit.type = 'submit';
      row.appendChild(submit);
      form.append(err, row);
      form.onsubmit = (ev) => {
        ev.preventDefault();
        err.textContent = '';
        submit.disabled = true;
        submit.textContent = '登录中…';
        this._submit(user, pwd.value, (msg) => {
          err.textContent = msg;
          submit.disabled = false;
          submit.textContent = '进入';
        });
      };
      panel.appendChild(form);
      pwd.focus();
    }

    async _submit(user, password, onError) {
      const res = await AiduAuth.login(user.username || user.name, password);
      if (!res.ok) {
        if (onError) onError(res.error || '登录失败');
        return;
      }
      this._done();
    }

    _done() {
      if (typeof AiduToast !== 'undefined') AiduToast.show('已登录: ' + (AiduAuth.user() || {}).name, 'success');
      if (this.onDone) this.onDone();
      else window.location.reload();
    }

    _field(form, label, type, placeholder, extra) {
      const wrap = el('label', 'auth-field');
      wrap.appendChild(el('span', 'auth-field-label', label));
      const input = el('input', 'auth-input');
      input.type = type;
      input.placeholder = placeholder || '';
      if (extra) {
        extra.split(' ').forEach((pair) => {
          const [k, v] = pair.split('=');
          if (k) input.setAttribute(k, v || '');
        });
      }
      wrap.appendChild(input);
      form.appendChild(wrap);
      return input;
    }
  }

  global.LoginView = LoginView;
})(window);
