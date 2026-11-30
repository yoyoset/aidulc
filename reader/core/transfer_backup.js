/**
 * core/transfer_backup.js —— `.aidu-data` 混合包摘要（零 DOM，vitest 直测）
 *
 * `.aidu-data` v3 没有“包属于谁”的顶层字段；旧备份可能把多个账户的摘录混在
 * 一起。导入前只能由管理员显式选择一个目标账户，不能猜。这里只做只读摘要，
 * 不修改备份内容。
 */
(function (global) {
  'use strict';

  function summarize(backup) {
    const data = backup && backup.data && typeof backup.data === 'object' ? backup.data : {};
    const users = new Set();
    let highlights = 0;
    const byBook = data.highlights && typeof data.highlights === 'object' ? data.highlights : {};
    Object.keys(byBook).forEach((key) => {
      const rows = byBook[key];
      if (!Array.isArray(rows)) return;
      rows.forEach((row) => {
        highlights += 1;
        if (row && typeof row.user_id === 'string' && row.user_id) users.add(row.user_id);
      });
    });
    const list = Array.from(users).sort();
    return {
      highlights,
      users: list,
      mixed: list.length > 1,
      hasUserField: list.length > 0,
      reading: data.reading_state && typeof data.reading_state === 'object'
        ? Object.keys(data.reading_state).length
        : 0,
      vocab: data.vocab && typeof data.vocab === 'object' ? Object.keys(data.vocab).length : 0,
    };
  }

  global.AiduTransferBackup = { summarize };
})(typeof window !== 'undefined' ? window : globalThis);
