/**
 * views/admin/ingest_mgr.js —— 管理面板 · 制片密钥 (Prep Studio / Colab)
 *
 * Ingest Key 只代表"可以推书": 拿它读不到任何人的进度/生词/笔记, 但可以查重
 * (`GET /api/v1/books/manifest`) 和整包推书 (`PUT /api/v1/books/:origin_id`)。
 * 明文只在创建时显示一次 (库里只存 SHA-256 摘要)。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  class AdminIngestMgr {
    render(pane) {
      pane.innerHTML = '';
      this.pane = pane;
      const form = el('div', 'settings-form admin-users-mgr');
      const head = el('div', 'admin-panel-head');
      const title = el('div', 'admin-panel-title');
      title.appendChild(el('h3', null, '制片密钥'));
      title.appendChild(el('span', null, '备料电脑 / Colab 推书用；只代表“可以推书”，读不到任何个人数据。'));
      head.appendChild(title);
      const add = el('button', 'btn-primary', '签发新密钥');
      add.onclick = () => this._create();
      head.appendChild(add);
      form.appendChild(head);
      this.listEl = el('div', 'admin-key-list');
      form.appendChild(this.listEl);
      pane.appendChild(form);
      this._load();
    }

    async _load() {
      const res = await AiduAuth.request('/api/v1/admin/keys');
      this.keys = res.ok && Array.isArray(res.data) ? res.data : [];
      this._paint();
    }

    _paint() {
      if (!this.listEl) return;
      this.listEl.innerHTML = '';
      if (!this.keys.length) {
        this.listEl.appendChild(el('div', 'settings-hint', '还没有制片密钥。'));
        return;
      }
      this.keys.forEach((k) => {
        const row = el('div', 'admin-key');
        row.appendChild(el('span', 'admin-user-name', k.name || k.id));
        row.appendChild(el('span', 'admin-user-meta',
          '签发于 ' + new Date(k.created_at || Date.now()).toLocaleDateString() +
          (k.last_used_at ? ' · 上次使用 ' + new Date(k.last_used_at).toLocaleDateString() : ' · 从未使用')));
        if (k.revoked_at) {
          row.appendChild(el('span', 'admin-user-warn', '已吊销'));
        } else {
          const revoke = el('button', 'btn-small danger', '吊销');
          revoke.onclick = () => {
            AiduModal.confirm({
              title: '吊销这个密钥?',
              message: '吊销后使用它的备料台/Colab 会立刻无法推书, 需要重新签发。',
              confirmText: '吊销', danger: true,
              onConfirm: async () => {
                const res = await AiduAuth.request('/api/v1/admin/keys/' + encodeURIComponent(k.id), { method: 'DELETE' });
                if (!res.ok) { AiduToast.show('吊销失败: ' + (res.error || ''), 'error'); return; }
                AiduToast.show('已吊销', 'info');
                this._load();
              },
            });
          };
          row.appendChild(revoke);
        }
        this.listEl.appendChild(row);
      });
    }

    async _create() {
      const name = await AiduPromptModal.ask({
        title: '签发制片 Ingest Key',
        message: '给这个密钥起个名字 (如 "3060 备料台")。',
        value: '备料台',
        confirmText: '签发',
      });
      if (name == null) return;
      const res = await AiduAuth.request('/api/v1/admin/keys', { method: 'POST', body: { name: name.trim() || '备料台' } });
      if (!res.ok) { AiduToast.show('签发失败: ' + (res.error || ''), 'error'); return; }
      const token = res.data && res.data.token;
      const box = el('div', 'settings-form');
      box.appendChild(el('div', 'settings-hint', '这是唯一一次显示明文, 关掉就再也看不到 (库里只存摘要)。'));
      const code = el('textarea', 'auth-input');
      code.readOnly = true;
      code.rows = 3;
      code.value = token || '';
      box.appendChild(code);
      const copy = el('button', 'btn-small', '复制');
      copy.onclick = async () => {
        try {
          await navigator.clipboard.writeText(token || '');
          AiduToast.show('已复制', 'success');
        } catch (_) {
          code.select();
          AiduToast.show('请手动复制 (浏览器拒绝了剪贴板)', 'info');
        }
      };
      box.appendChild(copy);
      AiduModal.confirm({ title: '新制片密钥', message: '', body: box, confirmText: '我已保存', cancelText: '关闭', onConfirm: () => {} });
      this._load();
    }
  }

  global.AdminIngestMgr = AdminIngestMgr;
})(window);
