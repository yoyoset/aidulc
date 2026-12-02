/**
 * views/reader/night_listen_view.js —— 夜间息屏听书 (docs/04 §4)
 *
 * 2.1 的第三个显式模式: 纯黑 OLED 界面 (tokens.css 的 .mode-night-listen),
 * 大号封面/书名/章节 + 单手播放键 + -15s/+15s + 上/下一章 + 睡眠定时胶囊。
 *
 * 不重复实现播放内核: 音频仍是 reader_view.player.audio (锁屏/耳机线控/自动连播
 * 都在那边), 这里只是同一 audio 的一块"皮肤 + 大按钮"。睡眠定时到点的裁决也仍由
 * core/continuous_playback.js 负责 (绝对截止时间 + timeupdate/ended/visibilitychange
 * 三事件检查), 本文件只负责显示倒计时与触发设置。
 *
 * 无音频短文 (docs/02 §5.3 B1): audio_seconds == 0 时降级浏览器 Web Speech TTS,
 * 顶栏显示"短文 · 系统 TTS 朗读", 绝不静音或抛错。
 */
(function (global) {
  'use strict';

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function fmt(sec) {
    const s = Math.max(0, Math.floor(Number(sec) || 0));
    return Math.floor(s / 60) + ':' + String(s % 60).padStart(2, '0');
  }

  class NightListenView {
    constructor(deps) {
      this.deps = deps || {};
      this.el = null;
      this._timer = null;
      this._ttsIndex = 0;
      this._ttsOn = false;
      this._onTime = () => this._paintProgress();
      this._onPlay = () => this._paintPlay();
      this._onPause = () => this._paintPlay();
    }

    open() {
      this.close();
      const d = this.deps;
      const root = el('div', 'mode-night-listen night-listen');
      // 顶部: 返回 + 模式说明
      const top = el('div', 'nl-top');
      const back = el('button', 'btn-small nl-back', '返回阅读');
      back.type = 'button';
      back.onclick = () => d.onExit && d.onExit();
      top.appendChild(back);
      const badge = el('span', 'nl-badge');
      badge.textContent = d.hasAudio && d.hasAudio() ? '有声书 · 跨章连播' : '短文 · 系统 TTS 朗读';
      top.appendChild(badge);
      root.appendChild(top);

      // 封面 + 书名 + 章节
      const art = el('div', 'nl-art');
      const cover = el('div', 'nl-cover');
      this._coverEl = cover;
      this._coverBlobUrl = null;
      const setPlaceholder = () => {
        cover.innerHTML = '';
        const ch = (d.getBook && d.getBook() && d.getBook().title) || 'a';
        cover.textContent = String(ch).trim().charAt(0).toUpperCase();
      };
      const url = d.coverUrl && d.coverUrl();
      if (url) {
        const img = document.createElement('img');
        img.src = url;
        img.alt = '';
        let retried = false;
        img.onerror = async () => {
          if (!retried) {
            retried = true;
            try {
              const token = global.AiduAuth && global.AiduAuth.token ? global.AiduAuth.token() : '';
              const headers = token ? { Authorization: 'Bearer ' + token } : {};
              const res = await fetch(url, { headers });
              if (res.ok) {
                const blob = await res.blob();
                if (blob && blob.size > 0 && this.el) {
                  this._coverBlobUrl = URL.createObjectURL(blob);
                  img.src = this._coverBlobUrl;
                  return;
                }
              }
            } catch (_) { /* 回退占位 */ }
          }
          setPlaceholder();
        };
        cover.appendChild(img);
      } else {
        setPlaceholder();
      }
      art.appendChild(cover);
      const title = el('h2', 'nl-title', (d.getBook && d.getBook() && d.getBook().title) || '');
      const chapter = el('div', 'nl-chapter');
      art.append(title, chapter);
      root.appendChild(art);
      this._chapterEl = chapter;

      // 进度
      const bar = el('div', 'nl-progress');
      this._fill = el('div', 'nl-progress-fill');
      bar.appendChild(this._fill);
      root.appendChild(bar);
      const times = el('div', 'nl-times');
      this._curEl = el('span', null, '0:00');
      this._durEl = el('span', null, '0:00');
      times.append(this._curEl, this._durEl);
      root.appendChild(times);

      // 主控制
      const controls = el('div', 'nl-controls');
      const prevCh = el('button', 'nl-side');
      if (global.AiduIcons) prevCh.appendChild(global.AiduIcons.svg('prev-track', { size: 22 }));
      else prevCh.textContent = '⏮';
      prevCh.title = '上一章';
      prevCh.onclick = () => d.onPrevChapter && d.onPrevChapter();
      const back15 = el('button', 'nl-side', '-15s');
      back15.onclick = () => this._seek(-15);
      this._playBtn = el('button', 'nl-play');
      if (global.AiduIcons) this._playBtn.appendChild(global.AiduIcons.svg('play', { size: 26 }));
      else this._playBtn.textContent = '▶';
      this._playBtn.setAttribute('aria-label', '播放/暂停');
      this._playBtn.onclick = () => this._toggle();
      const fwd15 = el('button', 'nl-side', '+15s');
      fwd15.onclick = () => this._seek(15);
      const nextCh = el('button', 'nl-side');
      if (global.AiduIcons) nextCh.appendChild(global.AiduIcons.svg('next-track', { size: 22 }));
      else nextCh.textContent = '⏭';
      nextCh.title = '下一章';
      nextCh.onclick = () => d.onNextChapter && d.onNextChapter();
      controls.append(prevCh, back15, this._playBtn, fwd15, nextCh);
      root.appendChild(controls);

      // 睡眠定时: 15/30/60/本章末
      const sleep = el('div', 'nl-sleep');
      [['15', '15 分钟'], ['30', '30 分钟'], ['60', '60 分钟'], ['chapter-end', '本章末']].forEach(([v, label]) => {
        const b = el('button', 'nl-chip', label);
        b.type = 'button';
        b.onclick = () => {
          const val = v === 'chapter-end' ? 'chapter-end' : Number(v);
          if (d.onSleep) d.onSleep(val);
          this._paintSleep();
        };
        sleep.appendChild(b);
      });
      const off = el('button', 'nl-chip', '取消定时');
      off.type = 'button';
      off.onclick = () => {
        if (d.onSleep) d.onSleep('off');
        this._paintSleep();
      };
      sleep.appendChild(off);
      root.appendChild(sleep);
      this._sleepEl = el('div', 'nl-sleep-status');
      root.appendChild(this._sleepEl);

      if (global.AiduOverlayHost) {
        global.AiduOverlayHost.mount(root, 'modal');
      } else {
        global.document.body.appendChild(root);
      }
      this.el = root;

      const audio = this._audio();
      if (audio) {
        audio.addEventListener('timeupdate', this._onTime);
        audio.addEventListener('play', this._onPlay);
        audio.addEventListener('pause', this._onPause);
      }
      this._timer = setInterval(() => {
        this._paintProgress();
        this._paintSleep();
      }, 1000);
      this._paintChapter();
      this._paintPlay();
      this._paintProgress();
      this._paintSleep();
    }

    _audio() {
      return this.deps.getAudio ? this.deps.getAudio() : null;
    }

    _paintChapter() {
      if (!this._chapterEl) return;
      const b = this.deps.getBook ? this.deps.getBook() : null;
      const i = this.deps.getChapterIndex ? this.deps.getChapterIndex() : 0;
      const ch = b && b.chapters ? b.chapters[i] : null;
      const title = (ch && ch.title) || ('第 ' + (Number(i) + 1) + ' 章');
      this._chapterEl.textContent = title + ' · ' + (i + 1) + ' / ' + ((b && b.chapters && b.chapters.length) || 1);
    }

    _paintPlay() {
      if (!this._playBtn) return;
      const audio = this._audio();
      const playing = audio ? !audio.paused : this._ttsOn;
      if (global.AiduIcons) {
        global.AiduIcons.setButton(this._playBtn, playing ? 'pause' : 'play', '', { size: 26 });
      } else {
        this._playBtn.textContent = playing ? '⏸' : '▶';
      }
      if (this._coverEl) this._coverEl.classList.toggle('is-playing', playing);
    }

    _paintProgress() {
      const audio = this._audio();
      if (!audio || !this._fill) return;
      const dur = Number(audio.duration) || 0;
      const cur = Number(audio.currentTime) || 0;
      this._fill.style.width = dur > 0 ? Math.min(100, (cur / dur) * 100) + '%' : '0%';
      if (this._curEl) this._curEl.textContent = fmt(cur);
      if (this._durEl) this._durEl.textContent = fmt(dur);
    }

    _paintSleep() {
      if (!this._sleepEl) return;
      const s = this.deps.getSleepState ? this.deps.getSleepState() : null;
      if (!s || s.sleepMode === 'off') {
        this._sleepEl.textContent = '睡眠定时: 关';
        return;
      }
      if (s.sleepMode === 'chapter-end') {
        this._sleepEl.textContent = '睡眠定时: 本章末';
        return;
      }
      const mins = Math.ceil((s.remainingMs || 0) / 60000);
      this._sleepEl.textContent = '睡眠定时: 约 ' + mins + ' 分钟后停';
    }

    _seek(delta) {
      const audio = this._audio();
      if (!audio) return;
      const dur = Number(audio.duration) || 0;
      audio.currentTime = Math.max(0, Math.min(dur || Infinity, (Number(audio.currentTime) || 0) + delta));
      this._paintProgress();
    }

    _toggle() {
      const audio = this._audio();
      if (audio) {
        if (audio.paused) audio.play().catch(() => {});
        else audio.pause();
        this._paintPlay();
        return;
      }
      if (this._ttsOn) this._stopTts();
      else this._startTts();
    }

    /** 无音频短文: 逐句 Web Speech 朗读 (B1)。到句末自动下一句, 退出即销毁。 */
    _startTts() {
      const synth = global.speechSynthesis;
      const list = (this.deps.getSentences && this.deps.getSentences()) || [];
      if (!synth || !list.length) {
        if (this._sleepEl) this._sleepEl.textContent = '这台设备不支持系统朗读, 且该短文没有预合成音频';
        return;
      }
      this._ttsOn = true;
      const lang = (this.deps.getLang && this.deps.getLang()) || 'en';
      const speakAt = (i) => {
        if (!this._ttsOn) return;
        const text = list[i] && list[i].original_text;
        if (!text) { this._stopTts(); return; }
        const u = new global.SpeechSynthesisUtterance(text);
        u.lang = lang === 'en' ? 'en-US' : lang;
        u.rate = 1;
        u.onend = () => {
          if (this._ttsOn) speakAt(Math.min(i + 1, list.length - 1));
        };
        this._ttsIndex = i;
        synth.speak(u);
      };
      synth.cancel();
      speakAt(0);
      this._paintPlay();
    }

    _stopTts() {
      this._ttsOn = false;
      if (global.speechSynthesis) {
        try { global.speechSynthesis.cancel(); } catch (_) { /* 忽略 */ }
      }
      this._paintPlay();
    }

    close() {
      if (this._timer) clearInterval(this._timer);
      this._timer = null;
      this._stopTts();
      const audio = this._audio();
      if (audio) {
        try {
          audio.removeEventListener('timeupdate', this._onTime);
          audio.removeEventListener('play', this._onPlay);
          audio.removeEventListener('pause', this._onPause);
        } catch (_) { /* 忽略 */ }
      }
      if (this._coverBlobUrl) {
        try { URL.revokeObjectURL(this._coverBlobUrl); } catch (_) { /* 忽略 */ }
        this._coverBlobUrl = null;
      }
      if (this.el) {
        if (global.AiduOverlayHost) {
          global.AiduOverlayHost.manager().closeByElement(this.el);
        } else if (this.el.parentNode) {
          this.el.parentNode.removeChild(this.el);
        }
      }
      this.el = null;
    }
  }

  global.AiduNightListenView = NightListenView;
})(typeof window !== 'undefined' ? window : globalThis);
