/**
 * views/admin/devices_section.js —— 「我的 → 设备与令牌」(Rev.2 §四, 2026-11-29)
 *
 * 三件事: 生成手机配对码 (reader)、生成备料台推送令牌 (push)、逐设备吊销。
 * 明文令牌只在生成那一瞬间显示一次 —— 后端只存 SHA-256 摘要, 页面刷新后也取不回,
 * 这一点必须写在界面上, 否则用户会以为"以后还能再看"。
 */
(function (global) {
  'use strict';

  const SCOPE_LABEL = { admin: '管理员', reader: '阅读设备', push: '备料台推送' };

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function fmt(ms) {
    if (!ms) return '—';
    try {
      const d = new Date(Number(ms));
      const p = (n) => String(n).padStart(2, '0');
      return d.getFullYear() + '-' + p(d.getMonth() + 1) + '-' + p(d.getDate()) + ' ' + p(d.getHours()) + ':' + p(d.getMinutes());
    } catch (_) { return '—'; }
  }

  class AdminDevicesSection {
    render(pane) {
      pane.innerHTML = '';
      const caps = global.AiduRuntimeModules ? AiduRuntimeModules.getCapabilities() : null;
      const authOn = !!(caps && caps.features && caps.features.auth_required);
      const form = el('div', 'settings-form');

      if (!authOn) {
        form.appendChild(el('div', 'settings-hint settings-warn',
          '当前未启用鉴权 (AIDULC_AUTH_TOKEN 未设置): 任何能访问这台服务器的人都能改数据。接入公网前必须先设置口令。'));
      }
      form.appendChild(el('div', 'settings-hint',
        '手机: 生成一个配对码, 在手机的登录框里输入即可 (10 分钟内有效, 只能用一次)。备料台: 生成推送令牌, 填到备料电脑的设置里。'));

      // ---- 生成区 ----
      const genRow = el('div', 'prep-row');
      const nameInput = el('input', 'prep-input');
      nameInput.type = 'text';
      nameInput.placeholder = '设备名 (如 妈妈的 iPhone)';
      const scopeSel = el('select', 'prep-select');
      [['reader', '阅读设备'], ['push', '备料台推送']].forEach(([v, l]) => {
        const o = el('option', null, l);
        o.value = v;
        scopeSel.appendChild(o);
      });
      const genBtn = el('button', 'btn-small btn-primary', '生成');
      genBtn.disabled = !authOn;
      genRow.append(nameInput, scopeSel, genBtn);
      form.appendChild(genRow);

      const result = el('div', 'devices-result');
      form.appendChild(result);

      genBtn.onclick = () => {
        genBtn.disabled = true;
        result.innerHTML = '';
        AiduBridge.invoke('api_pairing_create', {
          name: nameInput.value.trim(),
          scope: scopeSel.value,
        }).then((res) => {
          if (!res.ok) {
            result.appendChild(el('div', 'global-error', '生成失败: ' + res.error));
            return;
          }
          const d = res.data || {};
          if (d.kind === 'pairing_code') {
            result.appendChild(el('div', 'settings-hint', '配对码 (10 分钟内有效, 只能用一次):'));
            const code = el('div', 'devices-code', d.code);
            result.appendChild(code);
            const copy = el('button', 'btn-small', '复制配对码');
            copy.onclick = () => this._copy(d.code, copy);
            result.appendChild(copy);
            result.appendChild(el('div', 'settings-hint', '手机打开 aidulc 网址 → 在登录框输入这 6 位数字。'));
          } else if (d.kind === 'token') {
            const warn = el('div', 'settings-hint settings-warn',
              '推送令牌只显示这一次: 关掉/刷新后无法再查看, 丢了就吊销后重新生成。');
            result.appendChild(warn);
            const token = el('textarea', 'prep-input devices-token');
            token.readOnly = true;
            token.rows = 2;
            token.value = d.token;
            result.appendChild(token);
            const copy = el('button', 'btn-small', '复制令牌');
            copy.onclick = () => this._copy(d.token, copy);
            result.appendChild(copy);
          }
          this._loadList(list);
        }).finally(() => { genBtn.disabled = !authOn; });
      };

      // ---- 列表 ----
      const list = el('div', 'devices-list');
      form.appendChild(list);
      pane.appendChild(form);

      this._listRef = list;
      this._loadList(list);
    }

    _copy(text, btn) {
      const done = () => { btn.textContent = '已复制'; setTimeout(() => { btn.textContent = btn.getAttribute('data-orig') || '复制'; }, 1500); };
      btn.setAttribute('data-orig', btn.textContent);
      if (global.navigator && navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(text).then(done).catch(() => {});
      } else if (global.document && document.createElement) {
        const ta = document.createElement('textarea');
        ta.value = text;
        document.body.appendChild(ta);
        ta.select && ta.select();
        try { document.execCommand && document.execCommand('copy'); } catch (_) {}
        ta.remove();
        done();
      }
    }

    _loadList(list) {
      if (!list) return;
      list.innerHTML = '';
      AiduBridge.invoke('api_token_list').then((res) => {
        if (!res.ok) {
          list.appendChild(el('div', 'global-error', '读取设备列表失败: ' + res.error));
          return;
        }
        const rows = res.data || [];
        if (!rows.length) {
          list.appendChild(el('div', 'settings-hint', '还没有已签发的设备令牌。'));
          return;
        }
        rows.forEach((t) => list.appendChild(this._row(t, list)));
      });
    }

    _row(t, list) {
      const row = el('div', 'admin-book-row');
      const info = el('div', 'admin-book-info');
      const title = (t.name || '未命名') + ' · ' + (SCOPE_LABEL[t.scope] || t.scope);
      info.appendChild(el('div', 'admin-book-title', title));
      const bits = ['签发 ' + fmt(t.created_at), '最近使用 ' + fmt(t.last_used_at)];
      if (t.revoked_at) bits.push('已吊销 ' + fmt(t.revoked_at));
      info.appendChild(el('div', 'book-card-meta', bits.join(' · ')));
      row.appendChild(info);

      const revoke = el('button', 'btn-small btn-danger', t.revoked_at ? '已吊销' : '吊销');
      revoke.disabled = !!t.revoked_at;
      if (t.revoked_at) revoke.classList.add('btn-disabled');
      revoke.onclick = () => {
        if (!global.AiduModal) return;
        AiduModal.confirm({
          title: '吊销「' + (t.name || '未命名') + '」?',
          message: '这台设备下一次请求会立即失效 (401), 其他设备不受影响。需要时重新生成即可。',
          confirmText: '吊销',
          danger: true,
          onConfirm: () => AiduBridge.invoke('api_token_revoke', { id: t.id }).then((r) => {
            if (!r.ok) throw new Error(r.error);
            if (global.AiduToast) AiduToast.show('已吊销', 'info');
            this._loadList(list);
          }),
        });
      };
      row.appendChild(revoke);
      return row;
    }
  }

  global.AdminDevicesSection = AdminDevicesSection;
})(window);
