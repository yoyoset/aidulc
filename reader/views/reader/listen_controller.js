/**
 * views/reader/listen_controller.js —— 听书、连续播放与睡眠定时控制器
 *
 * 从 reader_view.js 拆出：负责夜间息屏听书浮层、连续播章、80% 音频预取、睡眠定时与章边界处理。
 */
(function (global) {
  'use strict';

  class ListenController {
    constructor(view) {
      this.view = view;
      this.nightView = null;
      this.listening = false;
    }

    setAutoNext(on) {
      const v = this.view;
      if (!v.continuous) return;
      v.continuous.setEnabled(on);
      if (global.AiduPlaybackPrefs) AiduPlaybackPrefs.write({ autoNext: !!on });
      v._setStatus(on ? '已开启连续播放: 本章播完自动接下一章' : '已关闭连续播放: 本章播完停下');
      if (v.playMenu) v.playMenu.refresh();
    }

    setSleepTimer(value) {
      const v = this.view;
      if (!v.continuous) return;
      v.continuous.setSleep(value, Date.now());
      if (global.AiduPlaybackPrefs) AiduPlaybackPrefs.write({ lastSleep: value });
      const text = value === 'off' ? '已关闭睡眠定时'
        : value === 'chapter-end' ? '本章播完后自动暂停'
          : '约 ' + value + ' 分钟后自动暂停';
      v._setStatus(text);
      if (v.playMenu) v.playMenu.refresh();
    }

    playbackTick(now) {
      const v = this.view;
      if (!v.continuous) return null;
      const d = v.continuous.tick(now);
      if (d) {
        v._setStatus('睡眠定时到 —— 已暂停');
        if (v.playMenu) v.playMenu.refresh();
      }
      const audio = v.player && v.player.audio;
      const ch = v.bookpack && v.bookpack.chapters
        ? v.bookpack.chapters[v.chapterIndex] : null;
      if (audio && audio.duration > 0 && ch
        && audio.currentTime / audio.duration >= 0.8
        && v._prefetchedFor !== v.chapterIndex) {
        v._prefetchedFor = v.chapterIndex;
        this.prefetchNextAudio(ch);
      }
      return d;
    }

    handleChapterEnded() {
      const v = this.view;
      if (!v.continuous) return;
      const d = v.continuous.onChapterEnded(v.chapterIndex, Date.now());
      if (d.action === 'next') {
        v._setStatus('本章播完, 自动接第 ' + (d.nextIndex + 1) + ' 章');
        v._jumpChapter(d.nextIndex, 'first');
        return;
      }
      const msg = d.reason === 'end-of-book' ? '已是最后一章, 播放结束'
        : d.reason === 'sleep-timer' ? '睡眠定时到 —— 已暂停'
          : d.reason === 'sleep-chapter-end' ? '本章播完, 睡眠定时已到 —— 已暂停'
            : '已停止连续播放';
      v._setStatus(msg);
      if (v.playMenu) v.playMenu.refresh();
    }

    handleChapterEdge(dir) {
      const v = this.view;
      if (!v.bookpack) return;
      if (dir === 'next') {
        if (v.chapterIndex + 1 >= v.bookpack.chapters.length) { v._setStatus('已是最后一章'); return; }
        v._jumpChapter(v.chapterIndex + 1, 'first');
      } else {
        if (v.chapterIndex <= 0) { v._setStatus('已是第一章'); return; }
        v._jumpChapter(v.chapterIndex - 1, 'last');
      }
    }

    prefetchNextAudio(ch) {
      const v = this.view;
      if (!global.AiduOffline || !AiduOffline.prefetchMedia || !v.bookId || !ch || !ch.audioFile) return;
      if (!(global.AiduAuth && AiduAuth.isWeb && AiduAuth.isWeb())) return;
      const plan = global.AiduAudioFormat ? AiduAudioFormat.plan(ch.audioFile, v._audioOpts()) : { kind: 'opus' };
      if (!plan || plan.kind !== 'opus') return;
      const next = v.bookpack && v.bookpack.chapters[v.chapterIndex + 1];
      if (!next || !next.audioFile || !AiduLibraryService.audioUrl) return;
      const url = AiduLibraryService.audioUrl(v.bookId, next.audioFile, null);
      if (url) AiduOffline.prefetchMedia(v.bookId, next.audioFile, url).catch(() => {});
    }

    openNightListen() {
      const v = this.view;
      if (!global.AiduNightListenView) return;
      this.closeNightListen();
      if (v._ttsOn && global.AiduReaderTts) global.AiduReaderTts.stop(v);
      this.listening = true;
      document.body.classList.add('reader-mode-listen');
      this.nightView = new global.AiduNightListenView({
        getAudio: () => (v.player ? v.player.audio : null),
        whenAudioReady: () => (v.player ? v.player.audioReady : null),
        hasAudio: () => v._chapterHasAudio(),
        getBook: () => v.bookpack,
        getChapterIndex: () => v.chapterIndex,
        getSentences: () => v.sentences,
        getLang: () => (v.bookpack && v.bookpack.sourceLanguage) || 'en',
        coverUrl: () => {
          const curBook = v.store && v.store.state ? v.store.state.currentBook : null;
          const cover = (v.bookpack && (v.bookpack.cover_file || v.bookpack.cover))
            || (curBook && (curBook.cover_file || curBook.cover));
          if (!cover || !global.AiduLibraryService || !AiduLibraryService.mediaUrl) return null;
          return AiduLibraryService.mediaUrl(v.bookId, cover);
        },
        onPlayAudio: () => (v.player ? v.player.resumeFlow() : null),
        onSleepTick: () => this.playbackTick(Date.now()),
        onForceClose: () => this._handleNightForceClose(),
        onPrevChapter: () => this.handleChapterEdge('prev'),
        onNextChapter: () => this.handleChapterEdge('next'),
        onSleep: (value) => this.setSleepTimer(value),
        getSleepState: () => (v.continuous ? v.continuous.snapshot(Date.now()) : null),
        onExit: () => this.closeNightListen(),
      });
      this.nightView.open();
    }

    _handleNightForceClose() {
      this.listening = false;
      document.body.classList.remove('reader-mode-listen');
      this.nightView = null;
    }

    syncNightView() {
      if (this.nightView && typeof this.nightView.sync === 'function') {
        this.nightView.sync();
      }
    }

    closeNightListen() {
      this.listening = false;
      document.body.classList.remove('reader-mode-listen');
      if (this.nightView) {
        this.nightView.close();
        this.nightView = null;
      }
    }
  }

  global.AiduListenController = ListenController;
})(typeof window !== 'undefined' ? window : globalThis);
