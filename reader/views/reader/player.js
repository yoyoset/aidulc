/**
 * views/reader/player.js —— 音频播放器 (R2 拆分自 reader_view.js)
 * 单一职责: <audio> 生命周期 + 分块加载 + 进度条/时间显示 + 跟读控制条。
 * 对外暴露: bindDOM / loadChapter / playFrom / stepSentence / seek / speed / destroy。
 * 内部: rAF tick 同步进度条 + 触发 renderer 高亮; shadow 状态机驱动重复/AB 循环。
 */
(function (global) {
  'use strict';

  class ReaderPlayer {
    constructor() {
      this.audio = null;
      this._blobUrl = null;
      this._generation = 0;
      this.playing = false;
      this._speed = 1.0;
      this.anchorIndex = -1; // 锚点句: 三角/全局键停止后, 重新开始时从这里播
      this.timeSpentMs = 0;  // M7 R18: 累计阅读时长 (播放计时, ms)
      this._lastTickTs = null;

      this.slider = null;      // <input type=range> (S5: 由 view 的外部进度轨注入)
      this.timeLabel = null;   // <span> (S5: 不再显示数字, 保留字段防旧调用)
      this.shadow = null;      // ShadowMachine 实例 (bindDOM 时注入)
      this.renderer = null;    // ReaderRenderer (loadChapter 时注入, 供 tick 高亮)
      this.sentences = [];

      // S5 (2026-08-10): 单句停止 (playOne) —— _oneShot 时播到 _stopAtMs 即停
      // (shadow repeat 未用完则重复, 用完 next → 停); _stopIndex 供锚点不越界
      this._oneShot = false;
      this._stopAtMs = null;
      this._stopIndex = -1;
      this._gapTimer = null;
      this._oneShotWaiters = [];

      this._onStatus = null;      // (text) => void
      this._onSaveProgress = null; // () => void
      this._onSentenceEnded = null; // (sentenceIndex) => void
      this._onAnchorChange = null;  // (sentenceIndex) => void (S5: 朗读句变化, 供 view 追锚点)
      this._onShadowAction = null;  // (action) => void (S5: 跟读动作, 供 view 刷节拍点)
      this._onPlayingChange = null; // (playing: bool) => void (S5: 供 view 复位 ▶/❙❙)
      this._onChapterEnded = null;  // (chapterIndex|null) => void (P1-1 章末, 供 view 连播)
      this._onChapterEdge = null;   // ('next'|'prev') => void (P1-2 锁屏/耳机在章边界)
      this._onTick = null;          // (now) => ({action:'stop'} | null) (P1-2 睡眠定时)
      this._onSentenceAdvance = null; // (finishedIdx) => number|null (A-B 循环下一句)
      this._lastAnchorSi = -1;
    }

    _clearGapTimer() {
      if (this._gapTimer) { clearTimeout(this._gapTimer); this._gapTimer = null; }
    }

    _resolveOneShotWaiters(ok) {
      const list = this._oneShotWaiters.splice(0);
      list.forEach((fn) => fn(ok));
    }

    /**
     * 语速: 写 player.speed 会**立刻**推给正在播的 audio。
     * 2026-09-01 补 setter —— 原来只在 playFrom/playOne 里设 playbackRate, 所以在设置页
     * 改语速对正在播的这一章不生效, 要等下一次点句才变。(高亮本身与语速无关:
     * audio.currentTime 是媒体时间, 不随 playbackRate 变快慢, 所以这不是"高亮跑太快"
     * 的原因 —— 那是时间轴区间重叠, 见 core/timing_offsets.js repairMonotonic。)
     */
    get speed() { return this._speed; }

    set speed(v) {
      const rate = (typeof v === 'number' && v > 0) ? v : 1.0;
      this._speed = rate;
      if (this.audio) this.audio.playbackRate = rate;
    }

    /**
     * @param {object} deps { shadow, onStatus, onSaveProgress, onAnchorChange, onShadowAction, onPlayingChange }
     */
    bindDOM(deps) {
      this.shadow = deps.shadow;
      this._onStatus = deps.onStatus || (() => {});
      this._onSaveProgress = deps.onSaveProgress || (() => {});
      this._onSentenceEnded = deps.onSentenceEnded || (() => {});
      this._onAnchorChange = deps.onAnchorChange || (() => {});
      this._onShadowAction = deps.onShadowAction || (() => {});
      this._onPlayingChange = deps.onPlayingChange || (() => {});
      this._onChapterEnded = deps.onChapterEnded || null;
      this._onChapterEdge = deps.onChapterEdge || null;
      this._onTick = deps.onTick || null;
      this._onSentenceAdvance = deps.onSentenceAdvance || null;
      this._lastAnchorSi = -1;
    }

    /** S5: 注入外部进度轨 (view 建的底部 3px rail 的 <input type=range>) */
    attachSlider(slider) {
      this.slider = slider;
      if (slider) {
        slider.addEventListener('input', () => {
          if (this.audio && this.audio.duration) {
            this.audio.currentTime = (parseFloat(slider.value) / 100) * this.audio.duration;
          }
        });
      }
    }

    /** 2.0 (G11): 断网时用本机离线包里的音频 (IndexedDB → blob URL); 没下过返回 null。 */
    /** P1-3/P2-5: 优先用本机缓存的音频 (在线时也走缓存, 省流量/秒开)。
     *  缓存键是 ch.audioFile; Opus 与 server-aac 两条路径下载时都用这个 rel
     *  (bundle 的 ?audio=aac 只是换 URL, 落库键相同), 所以按设备能力下载后,
     *  离线播放可以直接复用; bundled-aac 是打包内的另一个文件, 不走这个键。 */
    async _offlineAudioUrl(ch, opts) {
      if (!(opts && opts.bookId && ch && ch.audioFile && global.AiduOffline)) return null;
      const plan = (global.AiduAudioFormat && opts.audioOpts)
        ? global.AiduAudioFormat.plan(ch.audioFile, opts.audioOpts)
        : { kind: 'opus' };
      if (plan.kind !== 'opus' && plan.kind !== 'server-aac' && plan.kind !== 'bundled-aac') return null;
      // bundled-aac 是打包内另一份文件 (audio_aac/*.m4a), 缓存键用它自己的 rel。
      const rel = plan.kind === 'bundled-aac' ? plan.file : ch.audioFile;
      try {
        if (!(await AiduOffline.hasMedia(opts.bookId, rel))) return null;
        return await AiduOffline.audioUrl(opts.bookId, rel);
      } catch (_) {
        return null;
      }
    }

    /**
     * 加载一章音频: 分块读 (2MB/块) → base64 → Blob → ObjectURL。
     * 竞态防护: 切章/离开时 _generation 变化, 旧读取循环立即中止。
     *
     * 2026-11-29 (Rev.2 §3.2-3'): Web 模式改为直接 `<audio src=/api/books/.../media/...>`
     * 流式播放 (Range), 不再整章 base64; 不支持 Opus 的设备按三档选 AAC。
     * @param {object} ch 章节 (含 audioFile)
     * @param {object} opts { bookId, audioOpts: { canOggOpus, bundledAac, serverAac, pending } }
     */
    async loadChapter(ch, opts) {
      this._generation++;
      const gen = this._generation;
      // R1-1 (2026-08-08): audioReady —— 供 _restoreState await, 位置恢复不再被
      // "audio 还没就绪"静默跳过。在所有出口 resolve (成功/失败/竞态), 绝不挂死。
      let resolveReady;
      this.audioReady = new Promise((resolve) => { resolveReady = resolve; });
      const finishReady = () => { if (resolveReady) { resolveReady(); resolveReady = null; } };

      const audio = new Audio();
      audio.preload = 'auto';
      // 修复: 只在 blob 创建后设 this.audio; 旧调用 (gen 过时) 不碰全局状态
      const prevAudio = this.audio;
      this.audio = null;
      if (this.playing) {
        this.playing = false;
        this._onPlayingChange(false);
      }
      if (prevAudio) { prevAudio.pause(); prevAudio.src = ''; prevAudio.remove(); }
      const oldBlob = this._blobUrl;
      this._blobUrl = null;
      if (oldBlob) URL.revokeObjectURL(oldBlob);

      // 2026-11-29: 先按设备能力选格式 (三档), Web 模式拿媒体直出 URL
      const prep = this._prepareAudio(ch, opts);
      if (prep.error) { this._onStatus(prep.error); finishReady(); return; }
      let mediaUrl = prep.mediaUrl;
      let usedOffline = false;
      const offlineUrl = await this._offlineAudioUrl(ch, opts);
      if (gen !== this._generation) { finishReady(); return; }
      if (offlineUrl) {
        if (this._blobUrl) URL.revokeObjectURL(this._blobUrl);
        this._blobUrl = offlineUrl;
        mediaUrl = offlineUrl;
        usedOffline = true;
      }
      if (prep.kind === 'server-aac' && !usedOffline) {
        const probe = await this._probeAac(mediaUrl);
        if (probe.retry) {
          this._onStatus(probe.message);
          setTimeout(() => {
            if (gen === this._generation) this.loadChapter(ch, opts);
          }, probe.wait);
          finishReady();
          return;
        }
        if (probe.error) { this._onStatus(probe.error); finishReady(); return; }
        if (gen !== this._generation) { finishReady(); return; }
      }

      const parts = [];
      let offset = 0;
      const CHUNK = 2 * 1024 * 1024; // 2MB/块
      if (!mediaUrl) {
        try {
          for (;;) {
            // Bug fix (审查确认): 切章后立即中止旧章节读取循环
            if (gen !== this._generation) { finishReady(); return; }
            const r = await AiduLibraryService.readAudioRange(this.basePath, ch.audioFile, offset, CHUNK);
            if (!r.ok) throw new Error(r.error);
            // base64 → Uint8Array (修复: JSON 数字数组序列化开销大/截断 → blob 空, 无声音)
            const b64 = r.data && r.data.data_b64;
            if (!b64) throw new Error('音频数据为空');
            const bin = atob(b64);
            const bytes = new Uint8Array(bin.length);
            for (let j = 0; j < bin.length; j++) bytes[j] = bin.charCodeAt(j);
            parts.push(bytes);
            offset += r.data.read;
            if (r.data.end || r.data.read === 0) break;
          }
        } catch (e) {
          if (gen !== this._generation) { finishReady(); return; }
          this._onStatus('音频加载失败: ' + (e && e.message || e));
          finishReady();
          return;
        }
      }
      if (gen !== this._generation) { finishReady(); return; } // 旧章节结果丢弃
      if (mediaUrl) {
        audio.src = mediaUrl;
      } else {
        const blob = new Blob(parts, { type: 'audio/ogg; codecs=opus' });
        this._blobUrl = URL.createObjectURL(blob);
        audio.src = this._blobUrl;
      }
      this.audio = audio;  // 修复: blob 就绪后才设 this.audio (旧调用不覆盖)
      audio.playbackRate = this._speed; // 新建的 audio 元素默认 1.0, 补回当前语速
      audio.load();
      audio.addEventListener('loadedmetadata', finishReady, { once: true });
      // 修复: audio 挂到 reader-page; 替换旧实例 (否则 DOM 残留空 src 旧 audio)
      audio.id = 'reader-audio';
      audio.style.display = 'none';
      const page = document.querySelector('.reader-page');
      const old = document.getElementById('reader-audio');
      if (old) { old.onerror = null; old.remove(); }
      if (page) page.appendChild(audio);
      let authFallbackTried = false;
      audio.addEventListener('error', async () => {
        // UX7 #1: 切章/重开时 prevAudio.src='' 会让旧一代这个监听器异步触发,
        // 此时新章节已经在播——不判 gen 就是"音频正常但报错一闪而过"的假阳性。
        if (gen !== this._generation) return;
        // APK WebView / 跨域场景下 <audio> 可能丢 Cookie，尝试带 Bearer 的 fetch -> Blob URL 兜底
        if (mediaUrl && !usedOffline && !authFallbackTried) {
          authFallbackTried = true;
          const ok = await this._fallbackAuthBlob(audio, mediaUrl, gen);
          if (ok) return;
        }
        finishReady();
        this._onStatus('音频播放错误: ' + this._describeMediaError(audio.error));
      });

      // 跟读状态机动作: 重复本句 / 播下一句
      // S5: 单句模式 (oneShot) 下 repeat 正常重播; next 表示"本句重复用完"→ 停, 不接下一句
      this.shadow.onAction = (action) => {
        if (action.type === 'repeat') {
          const s = this.sentences[action.sentenceIndex];
          if (s && s.audio) {
            this._clearGapTimer();
            const gap = Number(action.gapMs) || 0;
            if (gap > 0) {
              audio.pause();
              const g = this._generation;
              this._gapTimer = setTimeout(() => {
                this._gapTimer = null;
                if (g !== this._generation || !this.audio) return;
                this.audio.currentTime = s.audio.start_ms / 1000;
                this.audio.play().catch((e) => this._reportPlayError(e));
              }, gap);
            } else {
              audio.currentTime = s.audio.start_ms / 1000;
              audio.play().catch((e) => this._reportPlayError(e));
            }
          }
        } else if (action.type === 'next') {
          this._clearGapTimer();
          const abTarget = this._onSentenceAdvance ? this._onSentenceAdvance(action.sentenceIndex - 1) : null;
          if (abTarget != null && abTarget >= 0 && abTarget < this.sentences.length) {
            if (this._oneShot) this.playOne(abTarget);
            else this.playFrom(abTarget);
          } else if (this._oneShot) {
            this._stopAtMs = null;
            this._stopIndex = -1;
            this._oneShot = false;
            audio.pause();
            this._resolveOneShotWaiters(true);
          } else if (action.sentenceIndex < this.sentences.length) {
            this.playFrom(action.sentenceIndex);
          }
        }
        this._onShadowAction(action);
      };
      audio.addEventListener('ended', () => {
        const idx = this.sentences.findIndex(s =>
          s.audio && Math.abs(audio.currentTime * 1000 - s.audio.end_ms) < 200);
        if (idx >= 0) this._onSentenceEnded(idx);
        // P1-1: 整章音频自然播完 —— 交给 view 决定连播下一章还是停。
        if (this._onChapterEnded) this._onChapterEnded(idx >= 0 ? idx : this.anchorIndex);
      });
      audio.addEventListener('play', () => {
        this.playing = true;
        this._onPlayingChange(true);
        if (global.AiduMediaSession) AiduMediaSession.setPlaybackState('playing');
        requestAnimationFrame(() => this._tick());
      });
      audio.addEventListener('pause', () => {
        this.playing = false;
        this._lastTickTs = null;
        this._onPlayingChange(false);
        if (global.AiduMediaSession) AiduMediaSession.setPlaybackState('paused');
        this._onSaveProgress();
      });
      audio.addEventListener('timeupdate', () => {
        if (gen !== this._generation || !this.playing || !this._onTick) return;
        const decision = this._onTick(Date.now());
        if (decision && decision.action === 'stop') this.stop();
      });

      // Rev.2 §3.2-3: 锁屏/耳机线控 —— 播放/暂停/上一句/下一句 (不支持则静默跳过)
      if (global.AiduMediaSession) {
        AiduMediaSession.setTrack(
          {
            title: (ch && ch.title) || '',
            artist: 'aidulc',
            album: (opts && opts.bookTitle) || '',
          },
          {
            play: () => { if (this.audio) this.audio.play(); },
            pause: () => { if (this.audio) this.audio.pause(); },
            prev: () => this.stepSentence(-1),
            next: () => this.stepSentence(1),
          },
        );
      }
    }

    /** 三档选源: 返回 {kind, mediaUrl, error}。mediaUrl=null 表示走本地分块。 */
    _prepareAudio(ch, opts) {
      const audioPlan = (global.AiduAudioFormat && opts && opts.audioOpts)
        ? global.AiduAudioFormat.plan(ch.audioFile, opts.audioOpts)
        : { kind: 'opus', file: ch.audioFile, message: '' };
      if (audioPlan.kind === 'unsupported') return { error: audioPlan.message };
      const directUrl = (opts && opts.bookId && AiduLibraryService.audioUrl)
        ? AiduLibraryService.audioUrl(
          opts.bookId,
          audioPlan.file,
          audioPlan.kind === 'server-aac' ? 'aac' : null,
        )
        : null;
      if (audioPlan.kind === 'opus') {
        // Web: 直接 Range 流式播放 (R3); 桌面: null → 走本地分块 (base64 IPC)
        return { kind: 'opus', mediaUrl: directUrl };
      }
      if (!directUrl) {
        return { error: audioPlan.message || '这台设备无法播放本书音频' };
      }
      return { kind: audioPlan.kind, mediaUrl: directUrl };
    }

    /** 探测服务端 AAC 是否已就绪: 202/503 → 提示 + 自动重试 (不静默无声)。 */
    async _probeAac(mediaUrl) {
      try {
        const probe = await fetch(mediaUrl, { headers: { Range: 'bytes=0-1' } });
        if (probe.status === 202 || probe.status === 503) {
          const body = await probe.json().catch(() => ({}));
          return {
            retry: true,
            message: body.error || '朗读正在转换…',
            wait: Math.min(10000, Number(body.retry_after_ms) || 1500),
          };
        }
        return { retry: false };
      } catch (e) {
        return { retry: false, error: '音频加载失败: ' + (e && e.message || e) };
      }
    }

    /** 从某个句子开始播放 (整章一条流, 定位到句音频区间起点)。锚点更新到该句。
     *  通篇模式: 一路往下 (S5 维持现状)。 */
    playFrom(index) {
      const s = this.sentences[index];
      if (!s || !s.audio || !this.audio) {
        this._onStatus('音频尚未就绪, 请稍候再试');
        return;
      }
      this.anchorIndex = index;
      // S5: 通篇模式不是 oneShot —— 清除单句停止标记
      this._oneShot = false;
      this._stopAtMs = null;
      this._stopIndex = -1;
      // R1: 目标句可能还没建 DOM(书签跳转/搜索跳转), 先补渲染, 高亮不会扑空
      if (this.renderer && index > this.renderer._renderedUpTo) {
        this.renderer.ensureRendered(index);
      }
      this.shadow.sentenceStarted(index);
      this._lastAnchorSi = index;
      this._onAnchorChange(index);
      this.audio.currentTime = s.audio.start_ms / 1000;
      this.audio.playbackRate = this.speed;
      this.audio.play().catch(e => this._reportPlayError(e));
    }

    /** S5: 只播这一句 (逐句模式 / 句前按钮)。
     *  设 _stopAtMs = 句末, _tick 越过即 pause。若当前是跟读类预设 (repeat N),
     *  shadow 状态机的 repeat 动作会重播本句, 直到 repeat 用完才 next → 停。 */
    playOne(index) {
      const s = this.sentences[index];
      if (!s || !s.audio || !this.audio) {
        this._onStatus('音频尚未就绪, 请稍候再试');
        return;
      }
      this.anchorIndex = index;
      if (this.renderer && index > this.renderer._renderedUpTo) {
        this.renderer.ensureRendered(index);
      }
      this.shadow.sentenceStarted(index);
      this._lastAnchorSi = index;
      this._onAnchorChange(index);
      // 零长度句 (end == start): 整章平移到章首之外时, 开头几句会被钳在 0ms 处。
      // 不守卫的话 _tick 第一帧就判越界 → 立刻 pause → play() 的 promise 被打断抛
      // AbortError → 面板报"播放失败"(实测用户撞上过)。
      // 提示必须给**下一步怎么办**, 只说"声音已经念过去了"是把问题丢回给用户 ——
      // 这是用户当场提的: "这个引导不太对吧, 是不是应该引导我该怎么做"。
      if (s.audio.end_ms <= s.audio.start_ms) {
        this._onStatus('这一句被校准推到章首之外了 —— 用 ⏱ 里的「高亮延后」调回来, 或「复位本章」');
        return;
      }
      this._oneShot = true;
      this._stopAtMs = s.audio.end_ms;
      this._stopIndex = index;
      this.audio.currentTime = s.audio.start_ms / 1000;
      this.audio.playbackRate = this.speed;
      this.audio.play().catch(e => this._reportPlayError(e));
    }

    playOneAsync(index) {
      const s = this.sentences[index];
      if (!s || !s.audio || !this.audio || s.audio.end_ms <= s.audio.start_ms) {
        this.playOne(index);
        return Promise.resolve(false);
      }
      return new Promise((resolve) => {
        this._oneShotWaiters.push(resolve);
        this.playOne(index);
      });
    }

    /** play() 的 promise 被 pause/新的 play 打断会抛 AbortError —— 那是正常的时序,
     *  不是故障。原来一律报"播放失败: ..." 是噪音, 实测被用户当成真故障报上来。 */
    _reportPlayError(e) {
      if (e && e.name === 'AbortError') return;
      if (e && e.name === 'NotAllowedError') {
        if (global.AiduToast) AiduToast.show('请再次点击播放音频', 'info');
        this._onStatus('请再次点击播放音频');
        return;
      }
      this._onStatus('播放失败: ' + ((e && e.message) || e));
    }

    /** Android WebView 等环境下 <audio src> 可能拿不到 Cookie，改用带 Bearer 的 fetch 转 Blob 播放 */
    async _fallbackAuthBlob(audio, mediaUrl, gen) {
      try {
        const token = global.AiduAuth && global.AiduAuth.token ? global.AiduAuth.token() : '';
        const headers = token ? { Authorization: 'Bearer ' + token } : {};
        const res = await fetch(mediaUrl, { headers });
        if (gen !== this._generation || !res.ok) return false;
        const blob = await res.blob();
        if (gen !== this._generation || !blob || blob.size === 0) return false;
        if (this._blobUrl) URL.revokeObjectURL(this._blobUrl);
        this._blobUrl = URL.createObjectURL(blob);
        const wasPlaying = this.playing;
        audio.src = this._blobUrl;
        audio.playbackRate = this._speed;
        audio.load();
        if (wasPlaying) audio.play().catch((e) => this._reportPlayError(e));
        return true;
      } catch (_) {
        return false;
      }
    }

    _describeMediaError(err) {
      if (!err) return '未知错误';
      const codeMap = {
        1: '播放被中止',
        2: '网络请求失败',
        3: '音频解码失败',
        4: '格式不支持或权限不足',
      };
      const label = codeMap[err.code] || ('错误码 ' + err.code);
      return err.message ? `${label} (${err.message})` : label;
    }

    /** 停止播放 (暂停; 锚点留在当前句, 下次开始从锚点句播) */
    stop() {
      this._clearGapTimer();
      this._resolveOneShotWaiters(false);
      if (!this.audio) return;
      const wasPlaying = this.playing;
      if (!this.audio.paused) this.audio.pause();
      this.playing = false;
      if (wasPlaying) this._onPlayingChange(false);
    }

    /** 是否正在播放指定句 (三角切换用) */
    isPlayingSentence(index) {
      return this.playing && this.shadow.currentSentence === index;
    }

    /** 上一句/下一句; 返回是否在本章内移动了 (章边界交给 _onChapterEdge)。
     *  2026-11-30 (P1-2): 锁屏/耳机的 next·prev 落在章边界时, 原来静默无反应,
     *  现在交给阅读器切章, 语义与顶栏/章节尺一致。 */
    stepSentence(delta) {
      if (!this.audio) return false;
      const ms = this.audio.currentTime * 1000;
      const idx = this.sentences.findIndex(s => s.audio && ms >= s.audio.start_ms && ms < s.audio.end_ms);
      if (idx < 0) return false;
      const target = idx + delta;
      if (target < 0 || target >= this.sentences.length) {
        if (this._onChapterEdge) this._onChapterEdge(delta > 0 ? 'next' : 'prev');
        return false;
      }
      this.playFrom(target);
      return true;
    }

    _tick() {
      if (!this.playing || !this.audio) return;
      if (this.audio.paused) { this.playing = false; this._lastTickTs = null; return; }
      // M7 R18: 播放计时 (rAF 每帧累加, 暂停即停)
      const now = Date.now();
      if (this._lastTickTs != null) this.timeSpentMs += now - this._lastTickTs;
      this._lastTickTs = now;
      // P1-2: 睡眠定时到点 —— 停一次, 状态机自己复位, 之后手动播放不再立刻停。
      if (this._onTick) {
        const decision = this._onTick(now);
        if (decision && decision.action === 'stop') { this.stop(); return; }
      }
      const ms = this.audio.currentTime * 1000;
      // 优先级: AB 循环先于单句停止 (重复/循环没结束就不停)
      if (this.shadow.shouldLoopBack(ms)) {
        this.audio.currentTime = this.shadow.loopBackPoint() / 1000;
      } else if (this._oneShot && this._stopAtMs != null && this.shadow.shouldStopAt(ms, this._stopAtMs)) {
        // S5: 越过句末 → 交给 shadow.sentenceEnded 决定: repeat 未用完 → onAction repeat
        // 重播本句; 用完 → onAction next → (oneShot) 停。锚点停在当前句, 不越界。
        this.shadow.sentenceEnded(this._stopIndex);
      } else {
        this.renderer.highlightAt(ms, this.sentences);
        // 锚点跟随当前正在播的句 (句间留白时保持上一句)
        const si = AiduTimeline.findSentenceIndex(this.sentences, ms);
        if (si >= 0) {
          this.anchorIndex = si;
          if (si !== this._lastAnchorSi) {
            this._lastAnchorSi = si;
            if (!this._oneShot && this.shadow) this.shadow.sentenceStarted(si);
            this._onAnchorChange(si);
          }
        }
      }
      // 进度轨同步 (3px, 无数字; 用 CSS 变量画已播放填充)
      if (this.slider && this.audio.duration) {
        const pct = (this.audio.currentTime / this.audio.duration) * 100;
        this.slider.value = String(pct);
        this.slider.style.setProperty('--rd-pos', pct + '%');
      }
      requestAnimationFrame(() => this._tick());
    }

    get currentTimeMs() {
      return this.audio ? Math.floor((this.audio.currentTime || 0) * 1000) : 0;
    }

    setPosition(ms) {
      if (this.audio && ms) this.audio.currentTime = ms / 1000;
    }

    /**
     * 全局播放键: 点一下开始 (从锚点句), 再点一下停止。
     * 锚点默认句 0; 未加载音频时不动作。
     */
    toggle() {
      if (!this.audio) return;
      if (this.playing) {
        this.stop();
      } else {
        this.playFrom(this.anchorIndex >= 0 ? this.anchorIndex : 0);
      }
    }

    /** 清除单句跟读态并继续播放整章音频 */
    resumeFlow() {
      if (!this.audio) return Promise.resolve();
      this._oneShot = false;
      this._stopAtMs = null;
      this._stopIndex = -1;
      const p = this.audio.play();
      return p && typeof p.catch === 'function' ? p.catch(() => {}) : Promise.resolve();
    }

    /** 切到无音频章或离开时彻底释放当前音频与在途加载 */
    clearAudio() {
      this._clearGapTimer();
      this._resolveOneShotWaiters(false);
      this._generation++;
      this._lastTickTs = null;
      this.audioReady = null;
      if (this.audio) {
        this.audio.pause();
        this.audio.src = '';
        if (typeof this.audio.remove === 'function') this.audio.remove();
        this.audio = null;
      }
      if (this._blobUrl) {
        URL.revokeObjectURL(this._blobUrl);
        this._blobUrl = null;
      }
      if (this.playing) {
        this.playing = false;
        this._onPlayingChange(false);
      }
    }

    cleanup() {
      // 离开前 flush 进度
      if (this.audio) this._onSaveProgress();
      this.clearAudio();
      if (global.AiduMediaSession) AiduMediaSession.clear();
    }
  }

  global.ReaderPlayer = ReaderPlayer;
})(window);
