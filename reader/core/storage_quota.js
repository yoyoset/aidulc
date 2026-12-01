/**
 * core/storage_quota.js —— 离线下载前的空间闸门 (docs/04 §3.2, CR-25)
 *
 * 纯函数: 只判断"配额 - 已用"够不够 MIN_FREE_BYTES。真正读 navigator.storage 的动作
 * 在 services/offline_store.js, 这样阈值与文案能被 vitest 直接锁住, 不用假 IndexedDB。
 */
(function (global) {
  'use strict';

  const MIN_FREE_BYTES = 200 * 1024 * 1024; // 200MB

  function mb(bytes) {
    return Math.round((bytes / (1024 * 1024)) * 10) / 10;
  }

  /**
   * @returns {{ok:boolean, free:number|null, min:number, message:string}}
   * quota/usage 拿不到 (旧浏览器/隐私模式) 时 ok=true: 宁可不拦, 也不假装"空间不足"。
   */
  function check(quota, usage, min) {
    const need = min || MIN_FREE_BYTES;
    const q = Number(quota);
    const u = Number(usage);
    if (!Number.isFinite(q) || q <= 0) {
      return { ok: true, free: null, min: need, message: '' };
    }
    const free = Math.max(0, q - (Number.isFinite(u) ? u : 0));
    if (free >= need) return { ok: true, free, min: need, message: '' };
    return {
      ok: false,
      free,
      min: need,
      message:
        '离线空间不足: 剩余 ' + mb(free) + ' MB, 至少需要 ' + mb(need) + ' MB。' +
        '请先在书架里释放已读旧书的离线缓存, 或换一台空间更大的设备。',
    };
  }

  global.AiduStorageQuota = { MIN_FREE_BYTES, check, mb };
})(typeof window !== 'undefined' ? window : globalThis);
