/**
 * views/admin/users_mgr.js —— 管理面板 · 用户与权限 (2.0)
 *
 * 管"人": 新建账户、分配语言与书库标签、重置口令/PIN、开免 PIN、停用(删除)。
 * 所有写操作走 `/api/v1/admin/users*`, 后端只认管理员会话 —— 这里隐藏按钮只是体验。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  const LANGS = [
    ['en', '英语'], ['ja', '日语'], ['fr', '法语'], ['de', '德语'],
    ['es', '西班牙语'], ['ko', '韩语'], ['ru', '俄语'], ['it', '意大利语'],
  ];

  class AdminUsersMgr {
    constructor() {
      this.users = [];
    }

    render(pane) {
      pane.innerHTML = '';
      this.pane = pane;
      const form = el('div', 'admin-users-mgr');
      const head = el('div', 'admin-panel-head');
      const title = el('div', 'admin-panel-title');
      title.appendChild(el('h3', null, '账户'));
      this.subtitle = el('span', null, '正在加载…');
      title.appendChild(this.subtitle);
      head.appendChild(title);
      const add = el('button', 'btn-primary', '新建账户');
      add.onclick = () => this._editor(null);
      head.appendChild(add);
      form.appendChild(head);
      form.appendChild(el('div', 'settings-hint',
        '每个账户有自己的阅读进度、生词和笔记。语言决定能看到哪些书；书库标签留空 = 该语种全部可见。'));
      this.listEl = el('div', 'admin-user-list');
      form.appendChild(this.listEl);
      pane.appendChild(form);
      this._load();
    }

    async _load() {
      const res = await AiduAuth.request('/api/v1/admin/users');
      this.users = res.ok && Array.isArray(res.data) ? res.data : [];
      this._paint();
      if (!res.ok) AiduToast.show('读取账户失败: ' + (res.error || ''), 'error');
    }

    _paint() {
      if (!this.listEl) return;
      this.listEl.innerHTML = '';
      if (this.subtitle) {
        this.subtitle.textContent = this.users.length
          ? this.users.length + ' 个账户 · 语言与书库标签决定各自可见的内容'
          : '还没有账户';
      }
      if (!this.users.length) {
        this.listEl.appendChild(el('div', 'settings-hint', '还没有账户。'));
        return;
      }
      this.users.forEach((u) => {
        const row = el('div', 'admin-user');
        const head = el('div', 'admin-user-head');
        head.appendChild(el('span', 'admin-user-name', u.name || u.username));
        head.appendChild(el('span', 'admin-user-id', '@' + u.username));
        head.appendChild(el('span', 'admin-user-role', u.role === 'admin' ? '管理员' : '阅读者'));
        if (!u.has_password) head.appendChild(el('span', 'admin-user-warn', '未设口令'));
        if (u.pin_less) head.appendChild(el('span', 'admin-user-ok', '免 PIN'));
        row.appendChild(head);

        const meta = el('div', 'admin-user-meta');
        meta.textContent = '语言：' + (u.languages || []).join(' / ') +
          '　母语：' + (u.target_lang || 'zh-CN') +
          '　书库标签：' + ((u.allowed_tags || []).length ? u.allowed_tags.join('、') : '不限');
        row.appendChild(meta);

        const actions = el('div', 'admin-user-actions');
        const edit = el('button', 'btn-small', '编辑');
        edit.onclick = () => this._editor(u);
        const reset = el('button', 'btn-small', '重置口令/PIN');
        reset.onclick = async () => {
          const pw = await AiduPromptModal.ask({
            title: '重置口令/PIN',
            message: '给「' + (u.name || u.username) + '」设一个新口令 (至少 6 位)。',
            password: true,
            minLength: 6,
            confirmText: '重置',
          });
          if (pw == null) return;
          const res = await AiduAuth.request('/api/v1/admin/users/' + encodeURIComponent(u.id), {
            method: 'PATCH', body: { password: pw },
          });
          if (!res.ok) { AiduToast.show('重置失败: ' + (res.error || ''), 'error'); return; }
          AiduToast.show('已重置, 该账户旧设备需重新登录', 'success');
          this._load();
        };
        const me = global.AiduAuth && AiduAuth.user && AiduAuth.user();
        const isSelf = !!(me && me.id === u.id);
        actions.append(edit, reset);
        if (!isSelf) {
          const del = el('button', 'btn-small danger', '删除');
          del.onclick = () => {
            AiduModal.confirm({
              title: '删除账户「' + (u.name || u.username) + '」?',
              message: '只有名下没有任何阅读/生词/笔记数据的账户能删。',
              confirmText: '删除', danger: true,
              onConfirm: async () => {
                const res = await AiduAuth.request('/api/v1/admin/users/' + encodeURIComponent(u.id), { method: 'DELETE' });
                if (!res.ok) { AiduToast.show('删除失败: ' + (res.error || ''), 'error'); return; }
                AiduToast.show('已删除', 'info');
                this._load();
              },
            });
          };
          actions.appendChild(del);
        }
        row.appendChild(actions);
        this.listEl.appendChild(row);
      });
    }

    /** 新建/编辑弹窗 (同一个表单, 有 id 就是编辑) */
    _editor(user) {
      const isNew = !user;
      const draft = user ? JSON.parse(JSON.stringify(user)) : {
        username: '', name: '', role: 'user', languages: ['en'], target_lang: 'zh-CN',
        allowed_tags: [], pin_less: false,
      };
      const box = el('div', 'settings-form');
      const username = this._input(box, '登录名', draft.username, isNew ? '' : '改了之后要用新名字登录');
      const name = this._input(box, '显示昵称', draft.name, '');

      const langRow = el('div', 'admin-lang-row');
      langRow.appendChild(el('span', 'settings-hint', '学习语言'));
      LANGS.forEach(([code, label]) => {
        const chip = el('button', 'shelf-lang' + (draft.languages.includes(code) ? ' active' : ''), label);
        chip.type = 'button';
        chip.onclick = () => {
          const i = draft.languages.indexOf(code);
          if (i >= 0) {
            if (draft.languages.length === 1) return; // 至少一门
            draft.languages.splice(i, 1);
          } else {
            draft.languages.push(code);
          }
          chip.classList.toggle('active', draft.languages.includes(code));
        };
        langRow.appendChild(chip);
      });
      box.appendChild(langRow);

      const tags = this._input(box, '书库标签 (逗号分隔, 留空=不限)', (draft.allowed_tags || []).join(','), '如: 儿童,分级A1');
      const pinless = el('label', 'settings-hint');
      const cb = document.createElement('input');
      cb.type = 'checkbox';
      cb.checked = !!draft.pin_less;
      pinless.append(cb, el('span', null, ' 免 PIN (幼儿号: 点头像直接进)'));
      box.appendChild(pinless);

      const roleRow = el('div', 'prep-row');
      roleRow.appendChild(el('span', 'settings-hint', '角色'));
      const roleSel = document.createElement('select');
      roleSel.className = 'prep-input';
      [['user', '阅读者'], ['admin', '管理员']].forEach(([v, l]) => {
        const o = el('option', null, l);
        o.value = v;
        roleSel.appendChild(o);
      });
      const me = global.AiduAuth && AiduAuth.user && AiduAuth.user();
      const isSelf = !!(user && me && me.id === user.id);
      roleSel.value = draft.role || 'user';
      if (isSelf) roleSel.disabled = true;
      roleRow.appendChild(roleSel);
      box.appendChild(roleRow);

      let pw = null;
      if (isNew) {
        pw = this._input(box, '初始口令/PIN (至少 6 位)', '', '', 'password');
      }

      const formErr = el('div', 'settings-hint prompt-modal-error');
      formErr.style.display = 'none';
      box.appendChild(formErr);

      AiduModal.confirm({
        title: isNew ? '新建账户' : '编辑「' + (draft.name || draft.username) + '」',
        message: '',
        body: box,
        confirmText: '保存',
        onConfirm: () => {
          formErr.style.display = 'none';
          const uname = username.value.trim();
          if (!uname) {
            formErr.textContent = '登录名不能为空';
            formErr.style.display = '';
            username.focus();
            return false;
          }
          const pwd = pw ? pw.value : '';
          if (isNew && !cb.checked && pwd.length < 6) {
            formErr.textContent = '初始口令至少 6 位（免 PIN 账户可不填）';
            formErr.style.display = '';
            if (pw) pw.focus();
            return false;
          }
          const body = {
            username: uname,
            name: name.value.trim(),
            role: isSelf ? draft.role : roleSel.value,
            languages: draft.languages,
            allowed_tags: tags.value.split(',').map((s) => s.trim()).filter(Boolean),
            pin_less: cb.checked,
          };
          if (pwd) body.password = pwd;
          const url = isNew ? '/api/v1/admin/users' : '/api/v1/admin/users/' + encodeURIComponent(user.id);
          return AiduAuth.request(url, { method: isNew ? 'POST' : 'PATCH', body: body }).then((res) => {
            if (!res.ok) throw new Error(res.error || '保存失败');
            AiduToast.show('已保存', 'success');
            this._load();
          });
        },
      });
    }

    _input(parent, label, value, hint, type) {
      const wrap = el('label', 'auth-field');
      wrap.appendChild(el('span', 'auth-field-label', label));
      const input = el('input', 'auth-input');
      input.type = type || 'text';
      input.value = value || '';
      if (hint) input.placeholder = hint;
      wrap.appendChild(input);
      parent.appendChild(wrap);
      return input;
    }
  }

  global.AdminUsersMgr = AdminUsersMgr;
})(window);
