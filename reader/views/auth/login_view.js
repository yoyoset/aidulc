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
    // 中文名取最后一个字, 英文名取首字母
    if (/[\u4e00-\u9fff]/.test(s)) return s.slice(-1);
    const parts = s.split(/\s+/);
    return (parts[0][0] + (parts[1] ? parts[1][0] : '')).toUpperCase();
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
      const box = el('div', 'auth-card');
      box.appendChild(el('h1', 'auth-title', '连接失败'));
      box.appendChild(el('p', 'auth-hint', msg));
      const retry = el('button', 'btn-primary auth-submit', '重试');
      retry.onclick = () => this.render();
      box.appendChild(retry);
      return box;
    }

    _shellCard(title, subtitle) {
      const card = el('div', 'auth-card');
      card.appendChild(el('div', 'auth-brand', 'aidulc'));
      card.appendChild(el('h1', 'auth-title', title));
      if (subtitle) card.appendChild(el('p', 'auth-hint', subtitle));
      return card;
    }

    /* ---------- 首次建管 ---------- */
    _renderSetup() {
      this.root.innerHTML = '';
      const card = this._shellCard('创建管理员账户', '这是这台服务器第一次启动。管理员可以管理书库、成员与全局 AI。');
      const form = el('form', 'auth-form');
      const username = this._field(form, '登录名', 'text', 'admin', 'autocomplete=username');
      const name = this._field(form, '显示昵称', 'text', '我', '');
      const password = this._field(form, '口令 (至少 6 位)', 'password', '', 'autocomplete=new-password');
      const confirm = this._field(form, '再输一次', 'password', '', 'autocomplete=new-password');
      const err = el('div', 'auth-error');
      const submit = el('button', 'btn-primary auth-submit', '创建并进入');
      submit.type = 'submit';
      form.append(err, submit);
      form.onsubmit = async (ev) => {
        ev.preventDefault();
        err.textContent = '';
        if (password.value.length < 6) { err.textContent = '口令至少 6 位'; return; }
        if (password.value !== confirm.value) { err.textContent = '两次输入的口令不一致'; return; }
        submit.disabled = true;
        const res = await AiduAuth.setup(username.value.trim(), name.value.trim(), password.value);
        submit.disabled = false;
        if (!res.ok) { err.textContent = res.error || '创建失败'; return; }
        this._done();
      };
      card.appendChild(form);
      this.root.appendChild(card);
      username.focus();
    }

    /* ---------- 选人登录 ---------- */
    _renderPicker() {
      this.root.innerHTML = '';
      const card = this._shellCard('选择账户', '点一下自己的头像开始学习。');
      const grid = el('div', 'auth-avatars');
      this.state.users.forEach((u) => {
        const btn = el('button', 'auth-avatar');
        btn.type = 'button';
        btn.dataset.user = u.id;
        btn.appendChild(el('span', 'auth-avatar-circle', initials(u.name)));
        btn.appendChild(el('span', 'auth-avatar-name', u.name || u.username));
        if (u.role === 'admin') btn.appendChild(el('span', 'auth-avatar-role', '管理员'));
        btn.onclick = () => this._pick(u);
        grid.appendChild(btn);
      });
      card.appendChild(grid);
      this.credPanel = el('div', 'auth-cred');
      card.appendChild(this.credPanel);
      this.root.appendChild(card);
    }

    _pick(user) {
      this.state.selected = user;
      const panel = this.credPanel;
      panel.innerHTML = '';
      const head = el('div', 'auth-cred-head');
      head.appendChild(el('span', 'auth-avatar-circle small', initials(user.name)));
      head.appendChild(el('span', 'auth-cred-name', user.name || user.username));
      panel.appendChild(head);

      if (user.pin_less) {
        const go = el('button', 'btn-primary auth-submit', '直接进入');
        go.onclick = () => this._submit(user, '');
        panel.appendChild(go);
        return;
      }
      const form = el('form', 'auth-form');
      const pwd = this._field(form, user.role === 'admin' ? '口令' : '口令 / PIN', 'password', '', 'autocomplete=current-password');
      const err = el('div', 'auth-error');
      const row = el('div', 'auth-actions');
      const back = el('button', 'btn-small', '换个人');
      back.type = 'button';
      back.onclick = () => { panel.innerHTML = ''; };
      const submit = el('button', 'btn-primary auth-submit', '进入');
      submit.type = 'submit';
      row.append(back, submit);
      form.append(err, row);
      form.onsubmit = (ev) => {
        ev.preventDefault();
        err.textContent = '';
        submit.disabled = true;
        this._submit(user, pwd.value, (msg) => { err.textContent = msg; submit.disabled = false; });
      };
      if (user.username) pwd.dataset.username = user.username;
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
