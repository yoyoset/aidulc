/**
 * views/words/word_runner_view.js —— 全屏背词执行器 (翻卡自测 / 听词连播)
 *
 * docs/03 §5: 直接消费 #/words 当前的筛选+排序结果, 没有歌单。
 * 评分只做两件事 (不谎称完整 SM-2):
 *   1) 记一条 review_* 事件 (服务端幂等, 频次统计靠它);
 *   2) PATCH 词条 srs_stage (忘了/困难 -> learning, 记得 -> review, 简单 -> mastered)。
 * 更细的间隔计算仍由桌面端 domain/srs 负责; Web 端没有 next_review 写入口, 这是刻意的
 * 范围控制 (docs/02 M3 的 PATCH 只开放 brief_def/note/srs_stage)。
 */
(function (global) {
  'use strict';

  const GRADES = [
    { key: 'again', label: '忘了', event: 'review_again', stage: 'learning' },
    { key: 'hard', label: '困难', event: 'review_hard', stage: 'learning' },
    { key: 'good', label: '记得', event: 'review_good', stage: 'review' },
    { key: 'easy', label: '简单', event: 'review_easy', stage: 'mastered' },
  ];

  function el(tag, cls, text) {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  }

  function todayYmd() {
    const d = new Date();
    return d.getFullYear() * 10000 + (d.getMonth() + 1) * 100 + d.getDate();
  }

  class WordRunnerView {
    constructor(opts) {
      const o = opts || {};
      this.items = o.items || [];
      this.lang = o.lang || 'en';
      this.onExit = o.onExit || null;
      this.onGraded = o.onGraded || null;
      this.onNextRound = o.onNextRound || null;
      this._index = 0;
      this._flipped = false;
      this._listening = false;
      this._sleepDeadline = 0;
      this._timer = null;
      this._root = null;
      this._muted = false;
      this._grading = false;
      this._history = [];
      this._ttsWarned = false;
    }

    render(container) {
      this.close();
      this._container = container;
      const root = el('div', 'words-runner');
      root.appendChild(this._topbar());
      this._stage = el('div', 'words-runner-stage');
      root.appendChild(this._stage);
      container.appendChild(root);
      this._root = root;
      // docs/03 §5: 翻卡支持"点卡片或按 Space"; Esc 退出 (与阅读器/弹窗一致)
      this._onKey = (e) => {
        if (e.key === 'Escape') {
          e.preventDefault();
          this.close();
          if (this.onExit) this.onExit();
          return;
        }
        if (e.code === 'Space' && !this._listening) {
          e.preventDefault();
          this._flip();
        }
      };
      document.addEventListener('keydown', this._onKey);
      this._bindMediaSession();
      this._draw();
    }

    /**
     * 锁屏/耳机线控 (docs/03 §5 听词连播): 复用浏览器 MediaSession。
     * 不支持的环境静默跳过 (Safari 旧版没有 setActionHandler)。
     */
    _bindMediaSession() {
      const ms = typeof navigator !== 'undefined' ? navigator.mediaSession : null;
      if (!ms || typeof ms.setActionHandler !== 'function') return;
      try {
        const w = this.items[this._index];
        if (typeof MediaMetadata === 'function') {
          ms.metadata = new MediaMetadata({
            title: (w && w.lemma) || '词库连播',
            artist: 'aidulc 词库',
            album: '背词 · 听词连播',
          });
        }
        ms.setActionHandler('play', () => {
          if (!this._listening) {
            this._listening = true;
            this._startListening();
            this._draw();
          }
        });
        ms.setActionHandler('pause', () => {
          if (this._listening) this._stopListening();
        });
        ms.setActionHandler('previoustrack', () => {
          this._index = Math.max(0, this._index - 1);
          this._flipped = true;
          this._speak((this.items[this._index] || {}).lemma);
          this._draw();
        });
        ms.setActionHandler('nexttrack', () => this._next());
        ms.playbackState = this._listening ? 'playing' : 'paused';
      } catch (_) { /* 老浏览器部分 handler 不支持 */ }
    }

    _topbar() {
      const bar = el('div', 'words-runner-top');
      const mode = el('button', 'btn-small', this._listening ? '切到翻卡' : '听词连播');
      mode.type = 'button';
      mode.onclick = () => {
        this._listening = !this._listening;
        if (this._listening) this._startListening();
        else this._stopListening();
        this._draw();
      };
      this._modeBtn = mode;
      bar.appendChild(mode);
      this._sleepBtn = el('button', 'btn-small', '睡眠定时 30 分');
      this._sleepBtn.type = 'button';
      this._sleepBtn.onclick = () => {
        if (this._sleepDeadline > 0) {
          this._sleepDeadline = 0;
          this._sleepBtn.textContent = '睡眠定时 30 分';
        } else {
          // iOS 锁屏会冻结 setTimeout: 记绝对截止时间, 由播放循环检查 (docs/04 §4)
          this._sleepDeadline = Date.now() + 30 * 60000;
          this._sleepBtn.textContent = '30 分钟后停 · 点此取消';
        }
      };
      bar.appendChild(this._sleepBtn);
      this._progressEl = el('span', 'words-runner-progress', this._progressText());
      bar.appendChild(this._progressEl);
      const exit = el('button', 'btn-small', '退出');
      exit.type = 'button';
      exit.onclick = () => {
        this.close();
        if (this.onExit) this.onExit();
      };
      bar.appendChild(exit);
      return bar;
    }

    _progressText() {
      return this.items.length ? this._index + 1 + ' / ' + this.items.length : '0 / 0';
    }

    _draw() {
      if (this._progressEl) this._progressEl.textContent = this._progressText();
      if (this._modeBtn) this._modeBtn.textContent = this._listening ? '切到翻卡' : '听词连播';
      if (!this._stage) return;
      this._stage.innerHTML = '';
      const w = this.items[this._index];
      if (!w) {
        const done = el('div', 'words-runner-done', '这一轮背完了。');
        this._stage.appendChild(done);
        if (this.onNextRound) {
          const nextRound = el('button', 'btn-small btn-primary', '继续下一轮 (20 词)');
          nextRound.type = 'button';
          nextRound.onclick = () => this.onNextRound();
          this._stage.appendChild(nextRound);
        }
        return;
      }
      const card = el('div', 'words-card');
      card.appendChild(el('div', 'words-card-lemma', w.lemma));
      if (w.phonetic) card.appendChild(el('div', 'words-card-phonetic', w.phonetic));
      const badge = el('div', 'words-card-badge');
      badge.textContent = '已点 ' + (w.click_count || 0) + ' 次' + (w.in_current_book ? ' · 当前在读' : '');
      card.appendChild(badge);
      if (this._flipped || this._listening) {
        if (w.brief_def) card.appendChild(el('div', 'words-card-def', w.brief_def));
        if (w.example_sentence) card.appendChild(el('blockquote', 'words-card-quote', w.example_sentence));
      } else {
        card.appendChild(el('div', 'words-card-hint', '点卡片或按空格翻面'));
      }
      card.onclick = () => this._flip();
      this._stage.appendChild(card);

      const actions = el('div', 'words-grade-row');
      GRADES.forEach((g) => {
        const b = el('button', 'words-grade words-grade-' + g.key, g.label);
        b.type = 'button';
        b.disabled = !this._flipped && !this._listening;
        b.onclick = () => this._grade(g);
        actions.appendChild(b);
      });
      this._stage.appendChild(actions);

      const prefsRow = el('div', 'words-grade-row');
      const pinBtn = el('button', 'btn-small');
      if (global.AiduIcons) global.AiduIcons.setButton(pinBtn, 'heart', '重点记', { size: 15 });
      else pinBtn.textContent = '❤️ 重点记';
      pinBtn.type = 'button';
      pinBtn.onclick = () => this._setPref(w, 'pin');
      const muteBtn = el('button', 'btn-small');
      const isMuted = this._getPref(w) === 'mute';
      if (global.AiduIcons) global.AiduIcons.setButton(muteBtn, 'thumb-down', isMuted ? '取消太熟了' : '太熟了', { size: 15 });
      else muteBtn.textContent = isMuted ? '取消太熟了' : '👎 太熟了';
      muteBtn.type = 'button';
      muteBtn.onclick = () => this._setPref(w, isMuted ? '' : 'mute');
      const say = el('button', 'btn-small words-say');
      if (global.AiduIcons) global.AiduIcons.setButton(say, 'speaker', '朗读', { size: 15 });
      else say.textContent = '朗读';
      say.type = 'button';
      say.onclick = () => this._speak(w.lemma);
      prefsRow.append(pinBtn, muteBtn, say);
      if (this._history.length > 0) {
        const undo = el('button', 'btn-small', '撤销上一题');
        undo.type = 'button';
        undo.onclick = () => this._undo();
        prefsRow.appendChild(undo);
      }
      this._stage.appendChild(prefsRow);
      this._syncMediaSession(w);
    }

    _prefKey() {
      const u = global.AiduAuth && AiduAuth.user && AiduAuth.user();
      const uid = (u && u.id) || (global.AiduUserService && AiduUserService.currentId && AiduUserService.currentId()) || '';
      return uid ? ('aidulc.words.prefs.' + uid) : 'aidulc.words.prefs';
    }

    _getPref(w) {
      if (!w || !w.lemma) return '';
      try {
        const map = JSON.parse(localStorage.getItem(this._prefKey()) || '{}') || {};
        return map[String(w.lemma).toLowerCase()] || '';
      } catch (_) { return ''; }
    }

    _setPref(w, mode) {
      if (!w || !w.lemma) return;
      try {
        const key = this._prefKey();
        const map = JSON.parse(localStorage.getItem(key) || '{}') || {};
        if (!mode) delete map[String(w.lemma).toLowerCase()];
        else map[String(w.lemma).toLowerCase()] = mode;
        localStorage.setItem(key, JSON.stringify(map));
      } catch (_) {}
      if (mode === 'mute') {
        this._flipped = true;
        this._grade({ key: 'easy', label: '简单', event: 'review_easy', stage: 'mastered' });
      } else {
        if (global.AiduToast) AiduToast.show(mode ? '已设为重点词，优先推荐' : '已取消太熟标记', 'success');
        this._draw();
      }
    }

    /** 锁屏标题/播放态跟随当前词; 不支持就静默跳过 */
    _syncMediaSession(w) {
      const ms = typeof navigator !== 'undefined' ? navigator.mediaSession : null;
      if (!ms) return;
      try {
        if (typeof MediaMetadata === 'function') {
          ms.metadata = new MediaMetadata({
            title: (w && w.lemma) || '词库连播',
            artist: 'aidulc 词库',
            album: '背词 · 听词连播',
          });
        }
        ms.playbackState = this._listening ? 'playing' : 'paused';
      } catch (_) { /* 忽略 */ }
    }

    _flip() {
      this._flipped = !this._flipped;
      this._draw();
    }

    async _grade(g) {
      if (this._grading) return;
      const w = this.items[this._index];
      if (!w) return;
      this._grading = true;
      const prevStage = w.srs_stage || 'new';
      this._history.push({ index: this._index, word: w, prevStage });
      const ev = {
        event_id: [Date.now(), w.lang || this.lang, w.lemma, g.event].join('-'),
        lang: w.lang || this.lang,
        lemma: w.lemma,
        event_type: g.event,
        surface_form: w.lemma,
        context_sentence: w.example_sentence || '',
        book_key: w.source_book_key || '',
        chapter: -1,
        day: todayYmd(),
        created_at: Date.now(),
      };
      w.srs_stage = g.stage;
      if (this.onGraded) this.onGraded(w, g);
      this._next();
      try {
        if (global.AiduWordEventSink && AiduWordEventSink.submit) {
          AiduWordEventSink.submit([ev]);
        } else if (global.AiduWordsService) {
          AiduWordsService.events([ev]).catch(() => {});
        }
        if (global.AiduWordsService && AiduWordsService.patch) {
          const r = await AiduWordsService.patch(w.lang || this.lang, w.lemma, { srs_stage: g.stage }).catch(() => null);
          if (!r || !r.ok) {
            if (global.AiduSyncEngine && AiduSyncEngine.enabled && AiduSyncEngine.enabled()) {
              await AiduSyncEngine.enqueue({
                kind: 'vocab',
                data: { lang: w.lang || this.lang, lemma: w.lemma, srs_stage: g.stage, updated_at: Date.now() },
              });
            } else if (global.AiduToast) {
              AiduToast.show('评分同步失败: ' + ((r && r.error) || '网络异常'), 'error');
            }
          }
        }
      } finally {
        this._grading = false;
      }
    }

    _undo() {
      const last = this._history.pop();
      if (!last) return;
      last.word.srs_stage = last.prevStage;
      this._index = last.index;
      this._flipped = true;
      if (global.AiduWordsService && AiduWordsService.patch) {
        AiduWordsService.patch(last.word.lang || this.lang, last.word.lemma, { srs_stage: last.prevStage }).catch(() => {});
      }
      this._draw();
    }

    _next() {
      this._index += 1;
      this._flipped = !!this._listening;
      if (this._listening && this._index < this.items.length) this._speak(this.items[this._index].lemma);
      this._draw();
    }

    _speak(text) {
      if (this._muted || !text) return;
      if (!global.speechSynthesis) {
        if (!this._ttsWarned && global.AiduToast) {
          this._ttsWarned = true;
          AiduToast.show('当前设备不支持系统朗读', 'info');
        }
        return;
      }
      try {
        const u = new SpeechSynthesisUtterance(text);
        u.lang = this.lang === 'en' ? 'en-US' : this.lang;
        u.rate = 1;
        global.speechSynthesis.cancel();
        global.speechSynthesis.speak(u);
      } catch (_) { /* 浏览器不支持时静默降级 */ }
    }

    _startListening() {
      this._flipped = true;
      this._speak((this.items[this._index] || {}).lemma);
      this._timer = setInterval(() => {
        if (this._sleepDeadline && Date.now() >= this._sleepDeadline) {
          this._stopListening();
          this._sleepBtn.textContent = '睡眠定时 30 分';
          return;
        }
        // 播报结束 1.5s 后自动下一词 (docs/03 §5)
        if (!global.speechSynthesis || !global.speechSynthesis.speaking) {
          if (this._index + 1 < this.items.length) this._next();
          else this._stopListening();
        }
      }, 1500);
    }

    _stopListening() {
      this._listening = false;
      if (this._timer) clearInterval(this._timer);
      this._timer = null;
      if (global.speechSynthesis) {
        try { global.speechSynthesis.cancel(); } catch (_) { /* 忽略 */ }
      }
      this._draw();
    }

    close() {
      if (this._timer) clearInterval(this._timer);
      this._timer = null;
      if (this._onKey) document.removeEventListener('keydown', this._onKey);
      this._onKey = null;
      this._listening = false;
      if (global.speechSynthesis) {
        try { global.speechSynthesis.cancel(); } catch (_) { /* 忽略 */ }
      }
      // 释放锁屏控制器: 不释放的话退出后背词页的"下一首"会继续操作已销毁的实例
      const ms = typeof navigator !== 'undefined' ? navigator.mediaSession : null;
      if (ms && typeof ms.setActionHandler === 'function') {
        ['play', 'pause', 'previoustrack', 'nexttrack'].forEach((a) => {
          try { ms.setActionHandler(a, null); } catch (_) { /* 忽略 */ }
        });
        try { ms.metadata = null; ms.playbackState = 'none'; } catch (_) { /* 忽略 */ }
      }
      if (this._root && this._root.parentNode) this._root.parentNode.removeChild(this._root);
      this._root = null;
    }
  }

  global.AiduWordRunnerView = WordRunnerView;
})(typeof window !== 'undefined' ? window : globalThis);
