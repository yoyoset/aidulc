/**
 * views/admin/ai_lookup_section.js —— 「我的 → AI 查词服务」(Rev.2 §3.3, 2026-11-29)
 *
 * 服务端只有一种 AI 能力: 服务端代调。Key 存在服务端 secrets.json(0600), 本页
 * **永远不回显明文**, 只给"已配置 ·••••ab12"这种提示 (由后端 key_hint 提供)。
 * reader 作用域只能看状态, 改不了配置 —— 前端隐藏只是体验, 真正的权限校验在
 * Phase 1b 的后端 ACL。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function row(label, control) {
    const r = el('div', 'prep-row');
    r.appendChild(el('div', 'settings-hint', label));
    r.appendChild(control);
    return r;
  }

  class AdminAiSection {
    render(pane, opts) {
      const o = opts || {};
      const admin = o.scope !== 'reader';
      pane.innerHTML = '';
      const form = el('div', 'settings-form');
      form.appendChild(el('div', 'settings-hint',
        '在线 AI 用于补齐内置词库没有的词。Key 只保存在服务器上, 手机/浏览器任何时候都拿不到明文。'));

      AiduMiscService.onlineConfigGet().then((res) => {
        if (!res.ok) {
          form.appendChild(el('div', 'global-error', '读取 AI 配置失败: ' + res.error));
          pane.appendChild(form);
          return;
        }
        const cfg = res.data || {};
        const status = el('div', 'settings-hint');
        status.textContent = cfg.key_configured
          ? 'Key: 已配置' + (cfg.key_hint ? ' (' + cfg.key_hint + ')' : '')
          : 'Key: 未配置' + (admin ? ' —— 填好后查词才能在词库之外兜底' : ' —— 请联系管理员配置');
        form.appendChild(status);

        if (!admin) {
          form.appendChild(el('div', 'settings-hint',
            'Endpoint: ' + (cfg.endpoint || '未设置') + ' · Model: ' + (cfg.model || '未设置') +
            ' · 查词: ' + (cfg.lookup_enabled ? '已开启' : '未开启')));
          pane.appendChild(form);
          return;
        }

        const endpoint = el('input', 'prep-input');
        endpoint.type = 'url';
        endpoint.placeholder = 'https://api.deepseek.com/v1';
        endpoint.value = cfg.endpoint || '';
        const model = el('input', 'prep-input');
        model.type = 'text';
        model.placeholder = 'deepseek-chat';
        model.value = cfg.model || '';
        const key = el('input', 'prep-input');
        key.type = 'password';
        key.autocomplete = 'off';
        key.placeholder = cfg.key_configured ? '已配置, 留空表示不修改' : '粘贴 API Key';

        const lookupOn = el('input');
        lookupOn.type = 'checkbox';
        lookupOn.checked = !!cfg.lookup_enabled;
        const lookupRow = el('label', 'modal-checkbox-row');
        lookupRow.append(lookupOn, document.createTextNode(' 允许查词时把 1 个词 + 1 句发到在线引擎'));

        const wholeOn = el('input');
        wholeOn.type = 'checkbox';
        wholeOn.checked = !!cfg.whole_book_enabled;
        const wholeRow = el('label', 'modal-checkbox-row');
        wholeRow.append(wholeOn, document.createTextNode(' 允许整本翻译/讲解外发 (发送全书正文, 谨慎开启)'));

        const actions = el('div', 'prep-row');
        const saveBtn = el('button', 'btn-small btn-primary', '保存');
        const testBtn = el('button', 'btn-small', '测试连接');
        const clearBtn = el('button', 'btn-small', '清除 Key');
        if (!cfg.key_configured) {
          clearBtn.disabled = true;
          clearBtn.classList.add('btn-disabled');
        }
        const result = el('div', 'settings-hint');

        saveBtn.onclick = () => {
          saveBtn.disabled = true;
          AiduMiscService.onlineConfigSet(
            endpoint.value.trim(),
            model.value.trim(),
            key.value.trim() || null,
            lookupOn.checked,
            wholeOn.checked,
          ).then((r) => {
            if (!r.ok) { result.textContent = '保存失败: ' + r.error; return; }
            if (global.AiduToast) AiduToast.show('AI 配置已保存', 'success');
            this.render(pane, o);
          }).finally(() => { saveBtn.disabled = false; });
        };
        testBtn.onclick = () => {
          testBtn.disabled = true;
          result.textContent = '测试中…';
          AiduMiscService.onlineConfigTest(
            endpoint.value.trim(),
            model.value.trim(),
            key.value.trim() || null,
          ).then((r) => {
            result.textContent = r.ok ? '连接正常' : ('连接失败: ' + r.error);
          }).finally(() => { testBtn.disabled = false; });
        };
        clearBtn.onclick = () => {
          if (!global.AiduModal) return;
          AiduModal.confirm({
            title: '清除在线 AI Key?',
            message: '清除后查词只剩内置词库和个人词典。要恢复需要重新填 Key。',
            confirmText: '清除',
            danger: true,
            onConfirm: () => AiduMiscService.onlineConfigClearKey().then((r) => {
              if (!r.ok) throw new Error(r.error);
              if (global.AiduToast) AiduToast.show('已清除 Key', 'info');
              this.render(pane, o);
            }),
          });
        };
        actions.append(saveBtn, testBtn, clearBtn);
        form.append(
          row('Endpoint', endpoint),
          row('Model', model),
          row('API Key', key),
          lookupRow,
          wholeRow,
          actions,
          result,
        );
        pane.appendChild(form);
      });
    }
  }

  global.AdminAiSection = AdminAiSection;
})(window);
