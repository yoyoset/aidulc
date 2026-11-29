/**
 * views/settings/app_mode_section.js —— 桌面运行形态 (Rev.2 §3.6 / Phase 4)
 *
 * `desktop-full` 是全功能; `prep-workbench` 只保留「原书 · 备料 · 预览 · 设置 · 向导」,
 * 不挂生词本 (备料台不产生阅读数据)。重启生效, 只改模块装配, 不动任何数据。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  class SettingsAppModeSection {
    render(pane) {
      const box = el('div', 'settings-section');
      box.appendChild(el('h3', null, '运行形态'));
      box.appendChild(el('div', 'settings-hint',
        '「纯备料台」只保留原书/备料/预览/设置/向导, 不显示生词本 —— 适合只用这台电脑做书、阅读在手机/服务器上的人。不迁移、不删除任何数据。'));
      const row = el('div', 'prep-row');
      const sel = el('select', 'prep-select');
      [['desktop-full', '全功能 (桌面阅读 + 备料)'], ['prep-workbench', '纯备料台 (备料 + 预览)']].forEach(([v, l]) => {
        const o = el('option', null, l);
        o.value = v;
        sel.appendChild(o);
      });
      const btn = el('button', 'btn-small', '保存 (重启生效)');
      const result = el('div', 'settings-hint');
      row.append(sel, btn);
      box.append(row, result);
      pane.appendChild(box);

      AiduMiscService.appModeGet().then((r) => {
        if (r && r.ok && r.data) sel.value = r.data.mode || 'desktop-full';
      }).catch(() => {});

      btn.onclick = () => {
        btn.disabled = true;
        AiduMiscService.appModeSet(sel.value).then((r) => {
          if (!r.ok) { result.textContent = '保存失败: ' + r.error; return; }
          result.textContent = r.data && r.data.restart_required
            ? '已保存。重启应用后生效。'
            : '已保存 (当前已是这个形态)。';
          if (global.AiduToast) AiduToast.show('运行形态已保存', 'success');
        }).finally(() => { btn.disabled = false; });
      };
    }
  }

  global.SettingsAppModeSection = SettingsAppModeSection;
})(window);
