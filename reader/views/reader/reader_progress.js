/**
 * views/reader/reader_progress.js —— 章节进度恢复、跨设备续听 Toast 与防抖保存 (H-07)
 */
(function (global) {
  'use strict';

  function posKey(bookId) {
    const u = global.AiduAuth && AiduAuth.user && AiduAuth.user();
    const uid = (u && u.id) || (global.AiduUserService && AiduUserService.currentId && AiduUserService.currentId()) || 'default';
    return 'aidulc.reader.pos.' + uid + '.' + bookId;
  }

  function localSeenPosition(bookId) {
    try {
      const raw = global.localStorage.getItem(posKey(bookId));
      return raw ? JSON.parse(raw) : null;
    } catch (_) {
      return null;
    }
  }

  function maybeRemoteResumeNotice(view, state, prev, pos) {
    if (!prev || !global.AiduToast || !AiduToast.showAction) return;
    const updatedAt = Number(state.position_updated_at) || 0;
    const seenAt = Number(prev.at) || 0;
    const movedChapter = Number(prev.chapter) !== Number(view.chapterIndex);
    const movedFar = Math.abs((Number(pos) || 0) - (Number(prev.position_ms) || 0)) > 5000;
    if (!(updatedAt > seenAt + 6000) || (!movedChapter && !movedFar)) return;
    const where = '已同步至最新进度 (第 ' + (view.chapterIndex + 1) + ' 章)';
    AiduToast.showAction(where, '撤销', async () => {
      if (prev.chapter !== view.chapterIndex) await view._jumpChapter(prev.chapter);
      if (view.player.audioReady) await view.player.audioReady;
      if (view.player.audio) {
        view.player.setPosition(prev.position_ms || 0);
        const si = AiduTimeline.findSentenceIndex(view.sentences, prev.position_ms || 0);
        if (si >= 0) {
          view.player.anchorIndex = si;
          view._setAnchor(si, { scroll: true });
        }
      }
      view._setStatus('已回到本机上次读到的位置');
    }, { timeoutMs: 8000 });
  }

  async function restoreState(view) {
    const res = view._readingState
      ? { ok: true, data: view._readingState }
      : await AiduReadingService.get(view.bookId);
    if (!res.ok || !res.data) return;
    const state = res.data;
    const prev = localSeenPosition(view.bookId);
    const chapter = state.chapter != null ? state.chapter : state.chapter_index;
    if (chapter != null && chapter < view.bookpack.chapters.length && chapter >= 0 && chapter !== view.chapterIndex) {
      view.chapterIndex = chapter;
      view.bookmarks.restore([]);
      await view._loadChapter();
    }
    view.rd.restoreVerified((view._verifiedMap && view._verifiedMap[view.chapterIndex]) || []);
    const pos = state.position_ms != null ? state.position_ms : 0;
    if (pos && chapter === view.chapterIndex) {
      const gen = view._generation;
      if (view.player.audioReady) await view.player.audioReady;
      if (gen !== view._generation) return;
      if (!document.getElementById('reader-content')) return;
      if (view.player.audio) {
        view.player.setPosition(pos);
        const si = AiduTimeline.findSentenceIndex(view.sentences, pos);
        if (si >= 0) {
          view.player.anchorIndex = si;
          view._setAnchor(si, { scroll: false });
        }
      }
    }
    view.player.timeSpentMs = state.time_spent_ms || view.player.timeSpentMs || 0;
    if (global.AiduReadingSession) {
      view._readingSession = AiduReadingSession.create(view.bookId, view.player.timeSpentMs);
    }
    maybeRemoteResumeNotice(view, state, prev, pos);
  }

  function saveProgress(view) {
    if (!view.bookId) return;
    const currentIdx = String(view.chapterIndex);
    const currentBm = Array.from(view.bookmarks.bookmarks.entries()).map(([i, at]) => ({ i, at }));
    if (currentBm.length) view._bookmarksByChapter[currentIdx] = currentBm;
    else delete view._bookmarksByChapter[currentIdx];
    if (global.AiduReadingSession && view._readingSession
      && global.AiduSyncEngine && AiduSyncEngine.enabled && AiduSyncEngine.enabled()) {
      const part = AiduReadingSession.take(view._readingSession, view.player.timeSpentMs || 0);
      if (part) {
        AiduSyncEngine.enqueue({
          kind: 'reading_session',
          data: Object.assign({ book_key: view.bookId }, part),
        }).catch(() => {});
      }
    }
    const state = {
      bookKey: view.bookId,
      chapter: view.chapterIndex,
      position_ms: view.player.currentTimeMs,
      bookmarks: view._bookmarksByChapter,
      verified: view._verifiedMap || {},
      time_spent_ms: view.player.timeSpentMs || 0,
    };
    AiduReadingService.save(state).catch(() => {
      if (document.body.classList.contains('reader-active')) {
        view._setStatus('进度保存失败 (磁盘写入失败?)');
      }
    });
    try {
      global.localStorage.setItem(
        posKey(view.bookId),
        JSON.stringify({ chapter: view.chapterIndex, position_ms: view.player.currentTimeMs, at: Date.now() })
      );
    } catch (_) { /* 忽略 */ }
  }

  global.AiduReaderProgress = { restoreState, localSeenPosition, maybeRemoteResumeNotice, saveProgress };
})(window);
