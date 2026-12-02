/**
 * views/admin/account_section.js —— 管理面板 · 账户 (2.0)
 *
 * 看清"我是谁 / 我有哪些语言 / 我能看哪些书", 以及退出登录。
 * 改自己的昵称/语言/口令也在这一页 (PATCH /api/v1/me), 不需要找管理员。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  class AdminAccountSection {
    render(pane, opts) {
      pane.innerHTML = '';
      const scope = (opts && opts.scope) || 'admin';
      const u = (global.AiduAuth && AiduAuth.user && AiduAuth.user()) || null;
      const form = el('div', 'settings-form');

      if (u) {
        form.appendChild(el('div', 'settings-hint',
          '当前账户: ' + (u.name || u.username) + ' (@' + u.username + ') · 权限: ' + (u.role === 'admin' ? '管理员' : '阅读者')));
        form.appendChild(el('div', 'settings-hint',
          '学习语言: ' + (u.languages || ['en']).join(' / ') + ' · 书库标签: ' +
          ((u.allowed_tags || []).length ? u.allowed_tags.join('、') : '不限')));
      } else {
        const member = global.AiduUserService ? AiduUserService.currentId() : 'me';
        form.appendChild(el('div', 'settings-hint', '当前成员: ' + member + ' · 权限: ' + (scope === 'reader' ? '阅读' : '管理员')));
      }

      const caps = global.AiduRuntimeModules ? AiduRuntimeModules.getCapabilities() : null;
      if (caps) {
        form.appendChild(el('div', 'settings-hint',
          '服务端版本: ' + (caps.server_version || caps.api_version || '—') +
          ' · 运行形态: ' + (caps.mode || '—')));
      }

      // 改自己的名字 / 口令
      if (u && global.AiduAuth) {
        const nameRow = this._input(form, '显示昵称', u.name || '');
        const pwRow = this._input(form, '新口令/PIN (留空不改)', '');
        pwRow.type = 'password';
        const pwConfirm = this._input(form, '确认新口令/PIN', '');
        pwConfirm.type = 'password';
        const save = el('button', 'btn-small btn-primary', '保存我的资料');
        save.onclick = async () => {
          if (save.disabled) return;
          const patch = { name: nameRow.value.trim() };
          if (pwRow.value) {
            if (pwRow.value.length < 6) {
              AiduToast.show('新口令至少 6 位', 'error');
              pwRow.focus();
              return;
            }
            if (pwRow.value !== pwConfirm.value) {
              AiduToast.show('两次输入的口令不一致', 'error');
              pwConfirm.focus();
              return;
            }
            patch.password = pwRow.value;
          }
          save.disabled = true;
          try {
            const res = await AiduAuth.updateMe(patch);
            if (!res.ok) { AiduToast.show('保存失败: ' + (res.error || ''), 'error'); return; }
            AiduToast.show('已保存', 'success');
            this.render(pane, opts);
          } finally {
            save.disabled = false;
          }
        };
        form.appendChild(save);
      }

      const row = el('div', 'prep-row');
      if (!global.__TAURI__) {
        const logout = el('button', 'btn-small btn-danger', '退出登录');
        logout.onclick = async () => {
          if (global.AiduModal && AiduModal.confirm) {
            let ok = false;
            await new Promise((resolve) => {
              AiduModal.confirm({
                title: '退出登录',
                message: '确定退出当前账户？本机离线数据仍保留。',
                confirmText: '退出',
                onConfirm: () => { ok = true; resolve(); },
                onCancel: () => { ok = false; resolve(); },
              });
            });
            if (!ok) return;
          }
          logout.disabled = true;
          if (global.AiduSyncEngine && AiduSyncEngine.stop) AiduSyncEngine.stop();
          if (global.AiduAuth) await AiduAuth.logout();
          window.location.hash = '#/login';
          window.location.reload();
        };
        row.appendChild(logout);
        form.appendChild(el('div', 'settings-hint', '退出后回到选人登录页; 离线数据仍保留在本机。'));
      } else {
        form.appendChild(el('div', 'settings-hint', '桌面端是本机进程, 无需登录。'));
      }
      form.appendChild(row);
      pane.appendChild(form);
    }

    _input(parent, label, value) {
      const wrap = el('label', 'auth-field');
      wrap.appendChild(el('span', 'auth-field-label', label));
      const input = el('input', 'auth-input');
      input.type = 'text';
      input.value = value || '';
      wrap.appendChild(input);
      parent.appendChild(wrap);
      return input;
    }
  }

  global.AdminAccountSection = AdminAccountSection;
})(window);
