/**
 * views/reader/shadow_deck.js —— 跟读控制台 (H-11: 4 预设 + A-B 循环 + 微调 + 本机录音对比)
 *
 * 严格遵循 docs/04 §4 & WBS M3-4:
 * - 4 预设胶囊：初听 / 跟读 / 盲跟 / 孩子 (复用 AiduFollowPresets)
 * - A-B 区间循环 (纯逻辑在 core/ab_loop.js)
 * - 纯前端本机录音对比 (MediaRecorder -> 内存 Blob URL, 严禁上传服务器; 切句/退出自动 revokeObjectURL + stop tracks)
 */
(function (global) {
  'use strict';

  class ShadowDeck {
    constructor(deps) {
      this.deps = deps;
      this.el = document.createElement('div');
      this.el.className = 'rd-follow';
      this._ab = global.AiduAbLoop ? global.AiduAbLoop.create() : { a: null, b: null, active: false };
      this._recorder = null;
      this._stream = null;
      this._chunks = [];
      this._recUrl = null;
      this._recAudio = null;
      this._recording = false;
      this._build();
    }

    _build() {
      const el = this.el;
      el.innerHTML = '';

      const left = document.createElement('div');
      left.className = 'rd-follow-left';

      const presetsWrap = document.createElement('div');
      presetsWrap.className = 'rd-follow-presets';
      (this.deps.presets || []).forEach((p) => {
        const b = document.createElement('button');
        b.className = 'rd-follow-preset';
        b.textContent = p.name;
        b.title = p.desc;
        b.dataset.key = p.key;
        if (p.key === this.deps.activePreset) b.classList.add('active');
        b.onclick = () => this.deps.onSelectPreset(p.key);
        presetsWrap.appendChild(b);
      });
      left.appendChild(presetsWrap);

      this.beatsEl = document.createElement('div');
      this.beatsEl.className = 'rd-follow-beats';
      this.paramsEl = document.createElement('div');
      this.paramsEl.className = 'rd-follow-params';

      this.fineEl = document.createElement('div');
      this.fineEl.className = 'rd-follow-fine';
      const fineToggle = document.createElement('button');
      fineToggle.className = 'rd-follow-fine-toggle';
      fineToggle.textContent = '微调';
      fineToggle.onclick = () => {
        this.fineEl.classList.toggle('open');
        fineToggle.classList.toggle('active');
      };
      this._fineInputs = {};
      left.append(this.beatsEl, this.paramsEl, fineToggle, this.fineEl);
      el.appendChild(left);

      const right = document.createElement('div');
      right.className = 'rd-follow-right';
      right.append(this._buildAbControls(), this._buildRecControls());

      const exit = document.createElement('button');
      exit.className = 'rd-follow-exit';
      exit.textContent = '退出跟读 (S)';
      exit.onclick = () => this.deps.onExit && this.deps.onExit();
      const hint = document.createElement('span');
      hint.className = 'rd-follow-hint';
      hint.textContent = 'Space 重播 · ↻ 切句';
      right.append(exit, hint);
      el.appendChild(right);
    }

    _buildAbControls() {
      const wrap = document.createElement('div');
      wrap.className = 'rd-follow-ab';
      const mk = (text, title, onClick) => {
        const b = document.createElement('button');
        b.className = 'rd-follow-ab-btn';
        b.textContent = text;
        b.title = title;
        b.onclick = onClick;
        return b;
      };
      this._abLabelEl = document.createElement('span');
      this._abLabelEl.className = 'rd-follow-ab-label';
      this._abLabelEl.textContent = 'A-B';
      const setA = mk('A', '设当前句为循环起点 A', () => {
        if (!global.AiduAbLoop) return;
        const idx = this.deps.getCurrentIndex ? this.deps.getCurrentIndex() : 0;
        this._ab = global.AiduAbLoop.setA(this._ab, Math.max(0, idx));
        this._refreshAbUI();
      });
      const setB = mk('B', '设当前句为循环终点 B', () => {
        if (!global.AiduAbLoop) return;
        const idx = this.deps.getCurrentIndex ? this.deps.getCurrentIndex() : 0;
        this._ab = global.AiduAbLoop.setB(this._ab, Math.max(0, idx));
        this._refreshAbUI();
      });
      const clr = mk('×', '清除 A-B 循环', () => {
        if (!global.AiduAbLoop) return;
        this._ab = global.AiduAbLoop.clear();
        this._refreshAbUI();
      });
      this._abClearBtn = clr;
      clr.hidden = true;
      wrap.append(this._abLabelEl, setA, setB, clr);
      return wrap;
    }

    _buildRecControls() {
      const wrap = document.createElement('div');
      wrap.className = 'rd-follow-rec-group';
      const recBtn = document.createElement('button');
      recBtn.className = 'rd-follow-rec';
      if (global.AiduIcons) global.AiduIcons.setButton(recBtn, 'mic', '录音', { size: 15 });
      else recBtn.textContent = '🎙 录音';
      recBtn.title = '本机录制当前句跟读（仅存内存，不上传）';
      recBtn.onclick = () => this._toggleRecord();
      this._recBtn = recBtn;

      const cmpBtn = document.createElement('button');
      cmpBtn.className = 'rd-follow-cmp';
      cmpBtn.textContent = '对比';
      cmpBtn.title = '先播原声，再播你的录音';
      cmpBtn.hidden = true;
      cmpBtn.onclick = () => this._playCompare();
      this._cmpBtn = cmpBtn;

      wrap.append(recBtn, cmpBtn);
      return wrap;
    }

    _refreshAbUI() {
      if (!this._abLabelEl || !global.AiduAbLoop) return;
      this._abLabelEl.textContent = global.AiduAbLoop.label(this._ab);
      this._abLabelEl.classList.toggle('active', !!this._ab.active);
      if (this._abClearBtn) this._abClearBtn.hidden = this._ab.a == null;
    }

    nextAbTarget(finishedIndex) {
      return global.AiduAbLoop ? global.AiduAbLoop.nextTarget(this._ab, finishedIndex) : null;
    }

    async _toggleRecord() {
      if (this._recording) {
        this._stopRecording();
        return;
      }
      if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia || typeof global.MediaRecorder === 'undefined') {
        if (global.AiduToast) AiduToast.show('当前浏览器不支持本机录音对比', 'info');
        return;
      }
      try {
        this._revokeRecording();
        this._stream = await navigator.mediaDevices.getUserMedia({ audio: true });
        this._chunks = [];
        const rec = new global.MediaRecorder(this._stream);
        rec.ondataavailable = (e) => { if (e.data && e.data.size > 0) this._chunks.push(e.data); };
        rec.onstop = () => {
          this._stopStreamTracks();
          if (this._chunks.length) {
            const blob = new Blob(this._chunks, { type: rec.mimeType || 'audio/webm' });
            this._recUrl = URL.createObjectURL(blob);
            if (this._cmpBtn) this._cmpBtn.hidden = false;
          }
          this._recording = false;
          this._updateRecButton();
        };
        this._recorder = rec;
        this._recording = true;
        this._updateRecButton();
        rec.start();
      } catch (_) {
        this._stopStreamTracks();
        this._recording = false;
        this._updateRecButton();
        if (global.AiduToast) AiduToast.show('未授予麦克风权限，已降级为仅跟读原声', 'info');
      }
    }

    _stopRecording() {
      if (this._recorder && this._recorder.state !== 'inactive') {
        try { this._recorder.stop(); } catch (_) { /* 忽略 */ }
      } else {
        this._stopStreamTracks();
        this._recording = false;
        this._updateRecButton();
      }
    }

    _stopStreamTracks() {
      if (this._stream) {
        this._stream.getTracks().forEach((t) => { try { t.stop(); } catch (_) { /* 忽略 */ } });
        this._stream = null;
      }
    }

    _revokeRecording() {
      if (this._recAudio) {
        try { this._recAudio.pause(); } catch (_) { /* 忽略 */ }
        this._recAudio = null;
      }
      if (this._recUrl) {
        try { URL.revokeObjectURL(this._recUrl); } catch (_) { /* 忽略 */ }
        this._recUrl = null;
      }
      if (this._cmpBtn) this._cmpBtn.hidden = true;
    }

    _updateRecButton() {
      if (!this._recBtn) return;
      this._recBtn.classList.toggle('recording', this._recording);
      if (global.AiduIcons) {
        global.AiduIcons.setButton(this._recBtn, this._recording ? 'stop' : 'mic', this._recording ? '停止' : '录音', { size: 15 });
      } else {
        this._recBtn.textContent = this._recording ? '⏹ 停止' : '🎙 录音';
      }
    }

    _playCompare() {
      if (!this._recUrl) return;
      if (this._comparing) {
        this._stopCompare();
        return;
      }
      this._comparing = true;
      const token = (this._cmpToken = (this._cmpToken || 0) + 1);
      if (this._recAudio) {
        try { this._recAudio.pause(); } catch (_) { /* 忽略 */ }
        this._recAudio = null;
      }
      if (this._cmpBtn) this._cmpBtn.textContent = '停止';
      const finish = () => {
        if (token === this._cmpToken) {
          this._comparing = false;
          if (this._cmpBtn) this._cmpBtn.textContent = '对比';
        }
      };
      const playMine = () => {
        if (token !== this._cmpToken || !this._recUrl) { finish(); return; }
        this._recAudio = new Audio(this._recUrl);
        this._recAudio.onended = finish;
        this._recAudio.onerror = finish;
        this._recAudio.play().catch(finish);
      };
      if (this.deps.onPlayOriginal) {
        Promise.resolve(this.deps.onPlayOriginal()).then((ok) => {
          if (token !== this._cmpToken || ok === false) { finish(); return; }
          this._cmpTimer = setTimeout(playMine, 300);
        }).catch(finish);
      } else {
        playMine();
      }
    }

    _stopCompare() {
      this._cmpToken = (this._cmpToken || 0) + 1;
      this._comparing = false;
      if (this._cmpTimer) { clearTimeout(this._cmpTimer); this._cmpTimer = null; }
      if (this._recAudio) {
        try { this._recAudio.pause(); } catch (_) { /* 忽略 */ }
        this._recAudio = null;
      }
      if (this._cmpBtn) this._cmpBtn.textContent = '对比';
      if (this.deps.onStopOriginal) this.deps.onStopOriginal();
    }

    onSentenceChange() {
      this._stopCompare();
      this._stopRecording();
      this._revokeRecording();
    }

    cleanup() {
      this._stopCompare();
      this._stopRecording();
      this._stopStreamTracks();
      this._revokeRecording();
    }

    _makeFineInput(key, label, value, step, min, max) {
      const lab = document.createElement('label');
      lab.className = 'rd-follow-fine-item';
      lab.textContent = label;
      const input = document.createElement('input');
      input.type = 'number';
      input.value = value;
      input.step = step;
      input.min = min;
      input.max = max;
      input.onchange = () => {
        let v = parseFloat(input.value);
        if (Number.isNaN(v)) v = 1;
        const patch = {};
        patch[key] = v;
        this.deps.onFineTune && this.deps.onFineTune(patch);
      };
      this._fineInputs[key] = input;
      lab.appendChild(input);
      return lab;
    }

    setPreset(p) {
      this.el.querySelectorAll('.rd-follow-preset').forEach((b) => {
        b.classList.toggle('active', b.dataset.key === p.key);
      });
      this.paramsEl.textContent = `${p.name}: ${p.repeat} 遍 · 留白 ${p.gapMs}ms · ${p.speed}x` + (p.blind ? ' · 只亮当前词' : '');
      this.fineEl.innerHTML = '';
      this._fineInputs = {};
      this.fineEl.append(
        this._makeFineInput('repeat', '重复', p.repeat, 1, 1, 10),
        this._makeFineInput('gapMs', '留白ms', p.gapMs, 100, 0, 3000),
        this._makeFineInput('speed', '速度', p.speed, 0.1, 0.5, 2),
      );
    }

    setBeats(currentPass, totalPasses) {
      this.beatsEl.innerHTML = '';
      for (let i = 1; i <= totalPasses; i++) {
        const dot = document.createElement('span');
        dot.className = 'rd-follow-beat';
        if (i === currentPass) dot.classList.add('active');
        dot.textContent = String(i);
        this.beatsEl.appendChild(dot);
      }
    }
  }

  global.ShadowDeck = ShadowDeck;
})(window);
