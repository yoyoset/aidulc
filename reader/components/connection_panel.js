/**
 * components/connection_panel.js —— 主库连接状态（地址/账户/待推/上次成功/错误）
 *
 * 只展示 AiduSyncEngine 的真实状态；不再轮询旧的 AiduSyncService。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  class ConnectionPanel {
    render(container) {
      if (!container) return;
      const box = el('div', 'connection-panel');
      const status = global.AiduConnectionStatus || { describe: () => ({ icon: 'cloud_queue', label: '未知' }), timeText: () => '—' };
      const user = global.AiduAuth && AiduAuth.user ? AiduAuth.user() : null;
      const addr = (global.location && location.origin) || '';
      const title = el('div', 'settings-section-title', '连接状态');
      const line = el('div', 'settings-hint', (addr || '未连接服务器') + (user ? ' · ' + (user.name || user.id) : ''));
      const main = el('div', 'connection-main');
      const icon = el('span', 'connection-icon material-symbols-rounded', 'cloud_queue');
      const text = el('div', 'connection-text');
      const label = el('div', 'connection-label', '读取中…');
      const detail = el('div', 'settings-hint', '');
      text.append(label, detail);
      main.append(icon, text);

      const actions = el('div', 'prep-row');
      const sync = el('button', 'btn-small btn-primary', '立即同步');
      const refresh = el('button', 'btn-small', '刷新状态');
      actions.append(sync, refresh);

      const paint = () => {
        const engine = global.AiduSyncEngine;
        if (!engine || !engine.summary) {
          icon.textContent = 'cloud_queue';
          label.textContent = '同步引擎未启用';
          detail.textContent = '当前形态不提供 Web Outbox';
          return;
        }
        const d = status.describe(engine.summary());
        icon.textContent = d.icon || 'cloud_queue';
        label.textContent = d.label || '';
        const parts = [];
        if (d.pending) parts.push(d.pending + ' 条待推');
        parts.push('上次成功: ' + status.timeText(engine.summary().lastSync));
        if (d.detail) parts.push(d.detail);
        detail.textContent = parts.join(' · ');
        main.dataset.state = d.state || '';
      };

      sync.onclick = async () => {
        sync.disabled = true;
        sync.textContent = '同步中…';
        const engine = global.AiduSyncEngine;
        try {
          const res = engine && engine.syncNow ? await engine.syncNow() : null;
          const err = (res && !res.ok && (res.error || '同步失败'))
            || (engine && engine.summary && engine.summary().lastError) || '';
          if (global.AiduToast) {
            if (err) AiduToast.error(err);
            else AiduToast.success('同步完成');
          }
        } catch (e) {
          if (global.AiduToast) AiduToast.error('同步失败: ' + (e && e.message || e));
        } finally {
          sync.disabled = false;
          sync.textContent = '立即同步';
          paint();
        }
      };
      refresh.onclick = () => {
        const engine = global.AiduSyncEngine;
        const p = engine && engine.refreshPending ? engine.refreshPending() : Promise.resolve();
        p.catch(() => {}).finally(paint);
      };

      box.append(title, line, main, actions);
      container.appendChild(box);
      paint();

      if (typeof window.addEventListener === 'function') {
        const onState = () => paint();
        window.addEventListener('aidulc:sync-state', onState);
        const oldCleanup = container.__connectionCleanup;
        container.__connectionCleanup = () => window.removeEventListener('aidulc:sync-state', onState);
        if (oldCleanup) oldCleanup();
      }
    }
  }

  global.AiduConnectionPanel = ConnectionPanel;
})(window);
