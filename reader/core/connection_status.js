/**
 * core/connection_status.js —— 同步状态到展示语义的纯映射（零 DOM，vitest 直测）
 */
(function (global) {
  'use strict';

  function describe(s) {
    const st = s || {};
    const pending = Math.max(0, Number(st.pending) || 0);
    const online = st.online !== false;
    const lastSync = Number(st.lastSync) || 0;
    const lastError = String(st.lastError || '');
    if (!online || /离线/.test(lastError)) {
      return { state: 'offline', icon: 'cloud_off', label: '离线', detail: lastError || '离线', pending };
    }
    if (lastError) {
      return { state: 'failed', icon: 'cloud_off', label: '同步失败', detail: lastError, pending };
    }
    if (pending > 0) {
      return { state: 'pending', icon: 'cloud_upload', label: pending + ' 条待推', detail: '等待回传', pending };
    }
    if (lastSync > 0) {
      return { state: 'synced', icon: 'cloud_done', label: '已同步', detail: '', pending };
    }
    return { state: 'unconfigured', icon: 'cloud_queue', label: '等待首次同步', detail: '', pending };
  }

  function timeText(ms) {
    if (!ms) return '还没有成功同步';
    try {
      const d = new Date(Number(ms));
      const p = (n) => String(n).padStart(2, '0');
      return d.getFullYear() + '-' + p(d.getMonth() + 1) + '-' + p(d.getDate()) +
        ' ' + p(d.getHours()) + ':' + p(d.getMinutes());
    } catch (_) {
      return '还没有成功同步';
    }
  }

  global.AiduConnectionStatus = { describe, timeText };
})(typeof window !== 'undefined' ? window : globalThis);
