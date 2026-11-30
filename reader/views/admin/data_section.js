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
            f.text().then(async (text) => {
              let backup;
              try { backup = JSON.parse(text); } catch (e) {
                if (global.AiduToast) AiduToast.show('文件不是有效 JSON', 'error');
                return;
              }
              const isWeb = !!(global.AiduAuth && AiduAuth.isWeb && AiduAuth.isWeb());
              const current = global.AiduUserService ? AiduUserService.currentId() : 'me';
              let users = [{ id: current, name: '当前账户' }];
              if (isWeb && global.AiduUserService && AiduUserService.list) {
                try {
                  const ur = await AiduUserService.list();
                  if (ur && ur.ok && Array.isArray(ur.data) && ur.data.length) users = ur.data;
                } catch (_) { /* 读成员失败时退回当前账户 */ }
              }
              const summary = global.AiduTransferBackup
                ? AiduTransferBackup.summarize(backup)
                : { mixed: false, highlights: 0, users: [], reading: 0, vocab: 0 };

              const body = el('div', 'settings-form');
              body.appendChild(el('div', 'settings-hint settings-warn',
                '.aidu-data 没有可靠的账户归属。旧混合包无法自动分派，下面所选账户会接收全部生词/摘录/进度。'));
              if (summary.mixed) {
                body.appendChild(el('div', 'settings-hint settings-warn',
                  '检测到多个账户的摘录（' + summary.users.join(' / ') + '）。导入后它们都会归到所选账户。'));
              }
              let select = null;
              if (isWeb && users.length > 1) {
                const label = el('label', 'settings-row');
                label.appendChild(el('span', null, '导入到账户'));
                select = el('select', 'prep-select');
                users.forEach((u) => {
                  const o = el('option', null, u.name || u.id);
                  o.value = u.id;
                  if (u.id === current) o.selected = true;
                  select.appendChild(o);
                });
                label.appendChild(select);
                body.appendChild(label);
              }
              const targetHint = el('div', 'settings-hint', '');
              const refreshHint = () => {
                const id = select ? select.value : current;
                const u = users.find((x) => x.id === id);
                targetHint.textContent = '全部导入到: ' + (u ? (u.name || u.id) : id);
              };
              if (select) select.onchange = refreshHint;
              refreshHint();
              body.appendChild(targetHint);
              body.appendChild(el('div', 'settings-hint',
                '生词/词典按 updatedAt 新者胜；摘录按 updated_at LWW；旧包没有时间键时不会覆盖较新的本地位置。'));

              const go = () => {
                const target = select ? select.value : current;
                return AiduBridge.transfer.importData(backup, target).then((r) => {
                  if (!r.ok) throw new Error(r.error);
                  const d = r.data || {};
                  const bits = [];
                  if (d.imported_vocab) bits.push(d.imported_vocab + ' 个生词');
                  if (d.imported_highlights) bits.push(d.imported_highlights + ' 条摘录');
                  if (d.imported_reading_state) bits.push(d.imported_reading_state + ' 本书进度');
                  const failed = (d.failed_vocab || 0) + (d.failed_dictionary || 0) + (d.failed_highlights || 0);
                  if (global.AiduToast) {
                    AiduToast.show(
                      '导入完成' + (bits.length ? ': ' + bits.join(' · ') : '') +
                      (failed ? '；另有 ' + failed + ' 条未导入' : ''),
                      failed ? 'error' : 'success'
                    );
                  }
                });
              };
              if (!global.AiduModal) { go(); return; }
              AiduModal.confirm({
                title: '导入 .aidu-data 到指定账户',
                message: '导入会按时间合并，不会自动把旧包拆回原账户。建议先导出当前数据留底。',
                body,
                confirmText: '导入到该账户',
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
