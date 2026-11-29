/**
 * views/admin/account_section.js —— 「我的 → 账户」(Rev.2 §3.3, 2026-11-29)
 *
 * 设备名/令牌(Pairing)属于 Phase 1b 的设备管理; 这里先给 reader 设备最基本的两件事:
 * 看清自己是谁、能退出登录 (iOS 主屏幕模式与 Safari Cookie 隔离时尤其需要)。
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
      const scope = (opts && opts.scope) || 'admin';
      pane.innerHTML = '';
      const form = el('div', 'settings-form');

      const member = global.AiduUserService ? AiduUserService.currentId() : 'me';
      const kv = el('div', 'settings-hint');
      kv.textContent = '当前成员: ' + member + ' · 权限: ' + (scope === 'reader' ? '阅读' : '管理员');
      form.appendChild(kv);

      const caps = global.AiduRuntimeModules ? AiduRuntimeModules.getCapabilities() : null;
      if (caps) {
        form.appendChild(el('div', 'settings-hint',
          '服务端版本: ' + (caps.server_version || caps.api_version || '—') +
          ' · 运行形态: ' + (caps.mode || '—')));
      }

      const row = el('div', 'prep-row');
      if (!global.__TAURI__) {
        const logout = el('button', 'btn-small btn-danger', '退出登录');
        logout.onclick = () => {
          logout.disabled = true;
          fetch('/api/auth/logout', { method: 'POST' })
            .catch(() => {})
            .finally(() => window.location.reload());
        };
        row.appendChild(logout);
        form.appendChild(el('div', 'settings-hint',
          '退出后需要重新输入访问口令 (或重新用配对链接打开) 才能继续阅读。'));
      } else {
        form.appendChild(el('div', 'settings-hint', '桌面端是本机进程, 无需登录。'));
      }
      form.appendChild(row);
      pane.appendChild(form);
    }
  }

  global.AdminAccountSection = AdminAccountSection;
})(window);
