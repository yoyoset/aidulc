/**
 * views/admin/data_section.js —— 「我的 → 同步与备份」的数据导出/导入 (Rev.2 §3.3)
 *
 * 服务端是唯一主库, 这里的导出是给用户留一份可带走的 `.aidu-data` (生词/词典缓存/
 * 摘录/进度)。reader 作用域只能导出; 导入会覆盖本机已有的较旧数据, 只允许管理员。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function download(name, text) {
    const blob = new Blob([text], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = el('a');
    a.href = url;
    a.download = name;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  class AdminDataSection {
    render(pane, opts) {
      const admin = !opts || opts.scope !== 'reader';
      const box = el('div', 'settings-form');
      box.appendChild(el('div', 'settings-hint settings-warn',
        '注意: 导出的文件含你在服务器上的生词/摘录/进度, 请自己保管。'));
      const row = el('div', 'prep-row');
      const exportBtn = el('button', 'btn-small btn-primary', '导出我的数据 (.aidu-data)');
      exportBtn.onclick = () => {
        exportBtn.disabled = true;
        AiduBridge.transfer.exportData(['vocab', 'dictionary', 'highlights', 'reading']).then((r) => {
          if (!r.ok) { if (global.AiduToast) AiduToast.show('导出失败: ' + r.error, 'error'); return; }
          const stamp = new Date().toISOString().slice(0, 10);
          download('aidulc-' + stamp + '.aidu-data', JSON.stringify(r.data, null, 2));
          if (global.AiduToast) AiduToast.show('已导出', 'success');
        }).finally(() => { exportBtn.disabled = false; });
      };
      row.appendChild(exportBtn);

      if (admin) {
        const importBtn = el('button', 'btn-small', '导入 .aidu-data');
        importBtn.onclick = () => {
          const inp = el('input');
          inp.type = 'file';
          inp.accept = '.aidu-data,application/json';
          inp.onchange = () => {
            const f = inp.files && inp.files[0];
            if (!f) return;
            f.text().then((text) => {
              let backup;
              try { backup = JSON.parse(text); } catch (e) {
                if (global.AiduToast) AiduToast.show('文件不是有效 JSON', 'error');
                return;
              }
              const go = () => AiduBridge.invoke('transfer_import', { backup }).then((r) => {
                if (!r.ok) throw new Error(r.error);
                if (global.AiduToast) AiduToast.show('导入完成 (按更新时间新者胜)', 'success');
              });
              if (!global.AiduModal) { go(); return; }
              AiduModal.confirm({
                title: '导入数据会覆盖较旧的记录',
                message: '按 updatedAt 新者胜合并生词/词典/摘录。建议先导出当前数据留底。',
                confirmText: '导入',
                danger: true,
                onConfirm: go,
              });
            });
          };
          inp.click();
        };
        row.appendChild(importBtn);
      }
      box.appendChild(row);
      pane.appendChild(box);
    }
  }

  global.AdminDataSection = AdminDataSection;
})(window);
