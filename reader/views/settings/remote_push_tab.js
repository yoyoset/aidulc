/**
 * views/settings/remote_push_tab.js —— 「服务器推送」设置 (Rev.2 §3.5, 2026-11-29)
 *
 * 只有桌面端有这条路: 备料完成后把瘦身书包 PUT 到 13。令牌存系统凭据库,
 * 页面只显示"已配置 + 末 4 位", 与在线 AI Key 同一纪律。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  class SettingsRemotePushTab {
    render(pane) {
      pane.innerHTML = '';
      const form = el('div', 'settings-form');
      form.appendChild(el('div', 'settings-hint',
        '把备料好的译本推到 13 服务器: 手机/平板打开服务器地址就能读同一本书。只传阅读产物 (约占 45 MB), 不传 audio_raw/checkpoints。'));
      form.appendChild(el('div', 'settings-hint',
        '第一次用: 在服务端「我的 → 设备与令牌」生成一个 **push 令牌** (明文只显示一次), 填到下面。'));

      const url = el('input', 'prep-input');
      url.type = 'url';
      url.placeholder = 'http://10.1.1.13:8115';
      const token = el('input', 'prep-input');
      token.type = 'password';
      token.autocomplete = 'off';
      token.placeholder = '推送令牌 (留空表示不修改)';
      const status = el('div', 'settings-hint', '读取配置中…');
      const result = el('div', 'settings-hint');

      const actions = el('div', 'prep-row');
      const saveBtn = el('button', 'btn-small btn-primary', '保存');
      const testBtn = el('button', 'btn-small', '测试连接');
      const clearBtn = el('button', 'btn-small', '清除令牌');
      actions.append(saveBtn, testBtn, clearBtn);

      const row = (label, ctl) => {
        const r = el('div', 'prep-row');
        r.appendChild(el('div', 'settings-hint', label));
        r.appendChild(ctl);
        return r;
      };
      form.append(row('服务器地址', url), row('推送令牌', token), status, actions, result);
      pane.appendChild(form);

      const fill = (d) => {
        url.value = d.server_url || '';
        status.textContent = d.token_configured
          ? '令牌: 已配置' + (d.token_hint ? ' (' + d.token_hint + ')' : '')
          : '令牌: 未配置';
        clearBtn.disabled = !d.token_configured;
        clearBtn.classList.toggle('btn-disabled', !d.token_configured);
      };

      AiduMiscService.remotePushGet().then((r) => {
        if (!r.ok) { status.textContent = '读取失败: ' + r.error; return; }
        fill(r.data || {});
      });

      saveBtn.onclick = () => {
        saveBtn.disabled = true;
        AiduMiscService.remotePushSet(url.value.trim(), token.value.trim() || null).then((r) => {
          if (!r.ok) { result.textContent = '保存失败: ' + r.error; return; }
          token.value = '';
          fill({ server_url: url.value.trim(), token_configured: r.data.token_configured, token_hint: r.data.token_hint });
          result.textContent = '已保存。点「测试连接」确认令牌与版本。';
          if (global.AiduToast) AiduToast.show('推送配置已保存', 'success');
        }).finally(() => { saveBtn.disabled = false; });
      };

      testBtn.onclick = () => {
        testBtn.disabled = true;
        result.textContent = '测试中…';
        AiduMiscService.remotePushTest(url.value.trim() || null, token.value.trim() || null).then((r) => {
          if (!r.ok) { result.textContent = '连接失败: ' + r.error; return; }
          const d = r.data || {};
          result.textContent = '连接正常 · 服务端 ' + (d.server_version || '?') +
            (d.scope ? ' · 令牌作用域 ' + d.scope : ' · 未带令牌') +
            (d.bookpack_schema ? ' · 书包版本 ' + d.bookpack_schema.min + '–' + d.bookpack_schema.max : '');
        }).finally(() => { testBtn.disabled = false; });
      };

      clearBtn.onclick = () => {
        if (!global.AiduModal) return;
        AiduModal.confirm({
          title: '清除推送令牌?',
          message: '清除后需要重新从服务器生成 push 令牌才能推送。',
          confirmText: '清除',
          danger: true,
          onConfirm: () => AiduMiscService.remotePushSet(url.value.trim(), '').then((r) => {
            if (!r.ok) throw new Error(r.error);
            fill({ server_url: url.value.trim(), token_configured: false, token_hint: null });
            result.textContent = '已清除令牌';
          }),
        });
      };
    }
  }

  global.SettingsRemotePushTab = SettingsRemotePushTab;
})(window);
