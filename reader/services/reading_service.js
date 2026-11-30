/**
 * services/reading_service.js —— 阅读进度/书签用例层 (M 系列: 补缺失的 service)
 * V1 (2026-08-09): save 里带当前 user; get/stats 显式传 userId。
 */
(function (global) {
  'use strict';

  function currentUser() {
    return global.AiduUserService ? AiduUserService.currentId() : 'me';
  }

  const ReadingService = {
    save(state) {
      const s = Object.assign({}, state, { userId: currentUser() });
      // Web 2.0: 位置写入 Outbox，离开页面/断网也能保存；不再直连 reading_save
      // （后者会按累计值写 reading_daily，和新 reading_sessions 重复计时）。
      if (global.AiduAuth && AiduAuth.isWeb && AiduAuth.isWeb()
        && global.AiduSyncEngine && AiduSyncEngine.enabled && AiduSyncEngine.enabled()) {
        return AiduSyncEngine.enqueue({
          kind: 'reading',
          data: {
            book_key: s.bookKey,
            chapter: s.chapter,
            position_ms: s.position_ms || 0,
            bookmarks: s.bookmarks || {},
            verified: s.verified || {},
            time_spent_ms: s.time_spent_ms || 0,
          },
        }).then(() => ({ ok: true, data: null }));
      }
      return AiduBridge.reading.save(s);
    },
    get(bookKey) { return AiduBridge.reading.get(bookKey, currentUser()); },
    stats(bookKey, days) { return AiduBridge.invoke('reading_stats', { bookKey, userId: currentUser(), days }); }, // M7 R37
    // UX7 #3: 全书各章书签 (跨章遍历面板用), profileId 只是回显不参与查询
    bookmarksList(bookKey, profileId) {
      return AiduBridge.invoke('bookmarks_list', { bookKey, userId: currentUser(), profileId: profileId || 'default' });
    },
  };

  global.AiduReadingService = ReadingService;
})(window);
