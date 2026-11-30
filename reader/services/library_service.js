/**
 * services/library_service.js —— 书库用例层 (G4)
 */
(function (global) {
  'use strict';

  /** K5 (2026-08-14): 书架阅读进度/笔记数/书签数要跟着当前切换的用户走
   *  (同 reading_service.js 已有的 currentUser() 写法)。 */
  function currentUser() {
    return global.AiduUserService ? AiduUserService.currentId() : 'me';
  }

  const LibraryService = {
    list(kind) {
      return AiduBridge.library.list
        ? AiduBridge.library.list(kind, currentUser())
        : AiduBridge.invoke('library_list', { kind: kind || null, userId: currentUser() });
    },
    open(id) { return AiduBridge.library.open(id); },
    /** P2-2c: 单书详情 (服务端) / edition_lookup (桌面)。失败时调用方回退到列表条目。 */
    detail(id) {
      if (typeof window !== 'undefined' && window.__TAURI__) {
        return AiduBridge.library.editionLookup(id).then((r) => (r && r.ok ? r : r));
      }
      if (!global.AiduAuth || !AiduAuth.request) return Promise.resolve({ ok: false, error: '无会话' });
      return AiduAuth.request('/api/v1/books/' + encodeURIComponent(id));
    },
    // K12 (2026-08-14): 老 edition 补封面 (只重跑封面抽取, 不重新备料整本书)
    backfillCover(editionId) { return AiduBridge.invoke('backfill_cover', { editionId }); },
    editionLookup(editionId) { return AiduBridge.library.editionLookup(editionId); },
    remove(id, deleteFiles) { return AiduBridge.library.remove(id, deleteFiles); },
    loadBookpack(bookId) { return AiduBridge.bookpack.load(bookId); },
    loadBookpackChapter(bookId, chapterIndex) { return AiduBridge.bookpack.loadChapter(bookId, chapterIndex); },
    readAudioRange(basePath, file, offset, length) {
      return AiduBridge.invoke('read_audio_range', { basePath, file, offset, length });
    },
    /** Rev.2 §3.4-4 (2026-11-29): Web 模式直接用 HTTP Range 直出地址, 不再把整章
     *  音频经 base64 塞进 IPC。桌面端返回 null (继续走本地分块读取)。 */
    audioUrl(bookId, file, fmt) {
      return this.mediaUrl(bookId, file, fmt);
    },
    /** P2-1d: 书内相对文件的直出 URL (服务端媒体端点)。桌面返回 null, 走本地 IPC。 */
    mediaUrl(bookId, file, fmt) {
      if (!bookId || !file) return null;
      if (typeof window !== 'undefined' && window.__TAURI__) return null;
      const parts = String(file).split('/').map(encodeURIComponent).join('/');
      const suffix = fmt ? '?fmt=' + encodeURIComponent(fmt) : '';
      return '/api/books/' + encodeURIComponent(bookId) + '/media/' + parts + suffix;
    },
    // R4: 读原书插图 (base64)
    readImage(basePath, file) { return AiduBridge.bookpack.readImage(basePath, file); },
    writeCoverThumb(packDir, dataB64) { return AiduBridge.bookpack.writeCoverThumb(packDir, dataB64); },
    // 2026-11-29 (Rev.2 §3.5): 一键幂等推书
    pushBook(editionId) { return AiduBridge.invoke('remote_push_book', { editionId }); },
    pushStatus(editionId) { return AiduBridge.invoke('remote_push_status', { editionId }); },
    preview(bookId) { return AiduBridge.invoke('library_preview', { bookId }); },
    // P1.5: 书包导出/导入(zip, 跨设备迁移的产品成品资产)
    exportBook(id) { return AiduBridge.invoke('book_export', { id }); },
    importBook() { return AiduBridge.invoke('book_import'); },
    // L10 (2026-08-11): 书设置弹窗改学习档案 (影响下次生成, 不动已生成译本)
    setBookProfile(bookId, profileId) {
      return AiduBridge.invoke('library_book_set_profile', { bookId, profileId });
    },
    // 2026-08-31 跟读时间轴人工校准 (见 core/timing_offsets.js)。
    // list 在打开书时随已有的并行组一起拉一次(通常 0 行), 之后切章零 IPC。
    timingOffsetsList(bookId) { return AiduBridge.invoke('timing_offsets_list', { bookId }); },
    timingOffsetSet(bookId, chapterIndex, fromSentence, offsetMs) {
      return AiduBridge.invoke('timing_offset_set', { bookId, chapterIndex, fromSentence, offsetMs });
    },
    timingOffsetReset(bookId, chapterIndex) {
      return AiduBridge.invoke('timing_offset_reset', { bookId, chapterIndex });
    },
  };

  global.AiduLibraryService = LibraryService;
})(window);
