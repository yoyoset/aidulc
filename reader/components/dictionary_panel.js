/**
 * components/dictionary_panel.js —— 词典面板 (I-A)
 * 右侧滑出: 词/词性/音标/释义/例句/上下文 + 发音 + 加入生词本
 * 卡片 DOM 渲染拆在 components/dictionary_card_render.js。
 */
(function (global) {
  'use strict';

  function todayYmd() {
    const d = new Date();
    return d.getFullYear() * 10000 + (d.getMonth() + 1) * 100 + d.getDate();
  }

  class DictionaryPanel {
    constructor() {
      this.el = null;
      this.onClose = null;
      this.onVocabAdded = null;
      this._lookupGen = 0;
    }

    _lang() {
      return (this._source && this._source.lang)
        || (global.AiduAuth && AiduAuth.primaryLang && AiduAuth.primaryLang())
        || 'en';
    }

    show(word, profileId, context, source) {
      if (!this.el) this._build();
      this._hideToken = (this._hideToken || 0) + 1;
      this._closedNotified = false;
      this.nudgeEl = null;
      this._mount();
      this._setLoading(word);
      this._word = word;
      this._profileId = profileId;
      this._context = context;
      this._source = source || null;
      requestAnimationFrame(() => this.el.classList.add('open'));
      this._bindDocClick();
      this._lookup();
      const submitted = this._trackEvent('lookup');
      if (submitted && typeof submitted.then === 'function') {
        submitted.then((r) => this._maybeNudge(r)).catch(() => {});
      }
      this._autoBoostWord(word);
    }

    /** 听歌式无感提权：查词自动纳入待背词池并提升今日优先级 */
    _autoBoostWord(word) {
      try {
        if (global.localStorage && localStorage.getItem('aidulc.words.auto_enqueue') === '0') return;
      } catch (_) {}
      if (!word || !global.AiduWordsService || !AiduWordsService.add) return;
      const lemma = String(word).trim().toLowerCase();
      if (!lemma) return;
      const lang = this._lang();
      AiduWordsService.add({
        lang,
        lemma,
        word,
        example_sentence: typeof this._context === 'string' ? this._context : '',
        source_book_key: (this._source && this._source.editionId) || '',
      }).then((r) => {
        if (r && r.ok && this.onVocabAdded) this.onVocabAdded(word);
      }).catch(() => {});
    }

    _maybeNudge(resp) {
      const list = resp && resp.ok && resp.data && resp.data.nudge_promote;
      if (!Array.isArray(list) || !list.length || !this.el || !this._word) return;
      const lemma = String(this._word).trim().toLowerCase();
      const hit = list.find((n) => n && String(n.lemma || '').toLowerCase() === lemma);
      if (!hit) return;
      if (this.nudgeEl && this.nudgeEl.parentNode) this.nudgeEl.remove();
      const tip = document.createElement('div');
      tip.className = 'dict-nudge';
      const text = document.createElement('span');
      text.textContent = '你已查过该词 ' + (hit.recent_clicks_14d || 3) + ' 次';
      const add = document.createElement('button');
      add.className = 'btn-small btn-primary';
      add.textContent = '一键加入词库';
      add.onclick = () => {
        AiduWordsService.add({
          lang: hit.lang || 'en',
          lemma: lemma,
          word: this._word,
          example_sentence: typeof this._context === 'string' ? this._context : '',
          source_book_key: (this._source && this._source.editionId) || '',
        }).then((r) => {
          if (!r.ok) { AiduToast.show('加入失败: ' + (r.error || ''), 'error'); return; }
          add.textContent = '已加入';
          add.disabled = true;
          if (this.onVocabAdded) this.onVocabAdded(this._word);
        });
      };
      tip.append(text, add);
      this.body.insertBefore(tip, this.body.firstChild);
      this.nudgeEl = tip;
    }

    _mount() {
      if (typeof document !== 'undefined' && document.body) document.body.classList.add('dict-open');
      if (global.AiduOverlayHost) {
        global.AiduOverlayHost.manager().open({
          id: 'drawer-dict',
          layer: 'drawer',
          element: this.el,
          onClose: () => {
            if (this.el) this.el.classList.remove('open');
            this._notifyClosed();
          },
        });
      } else {
        document.body.appendChild(this.el);
      }
    }

    _notifyClosed() {
      if (typeof document !== 'undefined' && document.body) document.body.classList.remove('dict-open');
      if (this._closedNotified) return;
      this._closedNotified = true;
      this._unbindDocClick();
      if (this.onClose) this.onClose();
    }

    _trackEvent(type) {
      if (!this._word) return;
      const lang = this._lang();
      const src = this._source || {};
      const ev = {
        lang: lang,
        lemma: String(this._word).trim().toLowerCase(),
        event_type: type,
        surface_form: String(this._word).trim(),
        context_sentence: typeof this._context === 'string' ? this._context : '',
        book_key: src.editionId || '',
        chapter: typeof src.chapterIndex === 'number' ? src.chapterIndex : -1,
        day: todayYmd(),
        created_at: Date.now(),
      };
      const trackerApi = global.AiduWordTracker;
      if (trackerApi && trackerApi.createTracker) {
        let submitted = null;
        this._tracker = this._tracker || trackerApi.createTracker({
          emit: (e) => {
            if (global.AiduWordEventSink) submitted = global.AiduWordEventSink.submit([e]);
          },
        });
        this._tracker.track(ev);
        return submitted;
      }
      ev.event_id = [Date.now(), ev.lang, ev.lemma, type].join('-');
      if (global.AiduWordEventSink) return global.AiduWordEventSink.submit([ev]);
      return null;
    }

    _speakAndTrack(word) {
      const lang = this._lang();
      const u = new SpeechSynthesisUtterance(word);
      u.lang = lang === 'en' ? 'en-US' : lang;
      u.onerror = () => AiduToast.show('发音失败: 系统可能没有安装对应语音包', 'error');
      speechSynthesis.speak(u);
      this._trackEvent('audio_play');
    }

    _lookup() {
      const gen = ++this._lookupGen;
      this._setLoading(this._word);
      AiduDictionaryService.lookup(this._word, this._profileId, this._context).then((res) => {
        if (gen !== this._lookupGen) return;
        if (!res.ok) { this._setError(res.error, res.error_code); return; }
        this._render(res.data);
      }).catch((e) => {
        if (gen !== this._lookupGen) return;
        this._setError((e && e.message) || '查词失败，请检查网络');
      });
    }

    hide() {
      if (this.el) this.el.classList.remove('open');
      this._unbindDocClick();
      const token = ++this._hideToken;
      const finish = () => {
        if (this._hideToken !== token) return;
        if (global.AiduOverlayHost) global.AiduOverlayHost.manager().close('drawer-dict');
        else if (this.el) this.el.remove();
        this._notifyClosed();
      };
      if (this.el) setTimeout(finish, 200);
      else finish();
    }

    _bindDocClick() {
      if (this._docClickBound) return;
      this._docClickBound = true;
      this._onDocClick = (e) => {
        const t = e.target;
        if (!this.el || !this.el.isConnected && !this.el.parentNode) return;
        if (!this.el.classList.contains('open')) return;
        if (this.el.contains(t)) return;
        if (t && t.closest && t.closest('.bubble')) return;
        this.hide();
      };
      document.addEventListener('click', this._onDocClick);
    }

    _unbindDocClick() {
      if (this._docClickBound && this._onDocClick) {
        document.removeEventListener('click', this._onDocClick);
        this._docClickBound = false;
      }
    }

    _build() {
      const el = document.createElement('div');
      el.className = 'dict-panel';
      el.innerHTML = `
        <div class="dict-header">
          <button class="btn-small dict-close" aria-label="关闭词典面板">✕</button>
        </div>
        <div class="dict-body"></div>
      `;
      el.querySelector('.dict-close').onclick = () => this.hide();
      el.addEventListener('click', (e) => { if (e.target === el) this.hide(); });
      this.el = el;
      this.body = el.querySelector('.dict-body');
    }

    _setStatusView(word, text) {
      this.body.textContent = '';
      const w = document.createElement('div');
      w.className = 'dict-word';
      w.textContent = word;
      const s = document.createElement('div');
      s.className = 'dict-loading';
      s.textContent = text;
      this.body.append(w, s);
    }

    _setLoading(word) {
      this._setStatusView(word, '查词中…');
    }

    _setError(msg, code) {
      this.body.innerHTML = '';
      const err = document.createElement('div');
      err.className = 'dict-error';
      err.textContent = msg || '查词失败, 本地与 AI 均未找到释义';
      this.body.append(err);
      const localLlm = typeof AiduRuntimeModules === 'undefined'
        ? true
        : AiduRuntimeModules.cachedFeature('local_llm_dict', true);
      if (!localLlm) {
        this._maybeAppendAiSetup(code);
        this._maybeAppendOnlineLookup();
        return;
      }
      const retry = document.createElement('button');
      retry.className = 'btn-small';
      retry.textContent = '重置本地模型并重试';
      retry.onclick = () => {
        retry.disabled = true;
        retry.textContent = '重置中…';
        Promise.resolve(AiduDictionaryService.dictDaemonReset()).catch(() => {}).then(() => this._lookup());
      };
      this.body.appendChild(retry);
      this._maybeAppendGpuFix();
      this._maybeAppendOnlineLookup();
    }

    _maybeAppendAiSetup(code) {
      const caps = typeof AiduRuntimeModules === 'undefined' ? null : AiduRuntimeModules.getCapabilities();
      const isAdmin = !caps || !caps.scope || caps.scope === 'admin';
      const tip = document.createElement('div');
      tip.className = 'dict-error';
      if (code === 'AI_NOT_CONFIGURED' || code === 'UPSTREAM_AI_ERROR') {
        tip.textContent = isAdmin
          ? '在线 AI 查词还没配好，去「管理面板 → AI 与词典」填 Endpoint、模型和 API Key。'
          : '在线 AI 查词还没配好, 请联系管理员配置。';
      } else {
        tip.textContent = isAdmin ? '可以检查「管理面板 → AI 与词典」的配置。' : '需要管理员处理。';
      }
      this.body.appendChild(tip);
      if (!isAdmin) return;
      const go = document.createElement('button');
      go.className = 'btn-small btn-primary';
      go.textContent = '去 AI 查词设置';
      go.onclick = () => { this.hide(); window.location.hash = '#/admin'; };
      this.body.appendChild(go);
    }

    _maybeAppendGpuFix() {
      if (typeof AiduMiscService === 'undefined' || !AiduMiscService.gpuStatus) return;
      AiduMiscService.gpuStatus().then((res) => {
        if (!res.ok || !res.data) return;
        const status = res.data;
        const procs = status.foreignProcesses || [];
        if (!status.shouldWarn || !procs.length) return;
        const names = procs.map((p) => p.name.split(/[\\/]/).pop()).join('、');
        const freeGb = (status.freeMb / 1024).toFixed(1);
        const hint = document.createElement('div');
        hint.className = 'dict-error';
        hint.textContent = `检测到显卡剩余显存只有 ${freeGb}GB, ${names} 正占着显卡, 本地模型可能因此拉不起来。`;
        this.body.appendChild(hint);
        const fixBtn = document.createElement('button');
        fixBtn.className = 'btn-small';
        fixBtn.textContent = '关闭占用进程并重试';
        fixBtn.onclick = () => {
          fixBtn.disabled = true;
          fixBtn.textContent = '处理中…';
          Promise.all(procs.map((p) => AiduMiscService.gpuKillProcess(p.pid).catch(() => {})))
            .then(() => AiduDictionaryService.dictDaemonReset().catch(() => {}))
            .then(() => this._lookup());
        };
        this.body.appendChild(fixBtn);
      }).catch(() => {});
    }

    _maybeAppendOnlineLookup() {
      if (global.AiduMiscService && AiduMiscService.onlineConfigGet) {
        AiduMiscService.onlineConfigGet().then((res) => {
          if (res && res.ok && res.data && res.data.lookup_enabled) this._appendOnlineLookup();
        }).catch(() => {});
      }
    }

    _appendOnlineLookup() {
      const server = !(typeof AiduRuntimeModules !== 'undefined'
        && AiduRuntimeModules.getCapabilities && AiduRuntimeModules.getCapabilities()
        && AiduRuntimeModules.getCapabilities().runtime === 'desktop');
      const onlineBtn = document.createElement('button');
      onlineBtn.className = 'btn-small';
      onlineBtn.textContent = server ? '让服务端 AI 现查一次' : '用在线 AI 查一次';
      onlineBtn.onclick = () => {
        const before = this.body.querySelector('.dict-online-send');
        const confirm = document.createElement('div');
        confirm.className = 'dict-online-send';
        confirm.textContent = '将发送: ' + this._word + (this._context ? ' + 「' + String(this._context).slice(0, 60) + '」' : '')
          + (server ? ' 到服务器配置的在线 AI' : ' 到在线引擎 (你配置的 endpoint)');
        const go = document.createElement('button');
        go.className = 'btn-small';
        go.textContent = '确认发送';
        go.onclick = () => {
          const gen = this._lookupGen;
          this._setStatusView(this._word, '在线查词中…');
          AiduDictionaryService.lookupOnline(this._word, this._context).then((r) => {
            if (gen !== this._lookupGen) return;
            if (!r.ok) { this._setOnlineError(r.error); return; }
            this._render({ word: this._word, pos: r.data[0], phonetic: r.data[1], meanings: r.data[2], examples: r.data[3], example_zh: r.data[4], usage: r.data[5], phrases: r.data[6], source: 'online' });
          }).catch((e) => {
            if (gen !== this._lookupGen) return;
            this._setOnlineError((e && e.message) || '在线查词失败');
          });
        };
        if (before) before.remove();
        confirm.appendChild(go);
        this.body.appendChild(confirm);
      };
      this.body.appendChild(onlineBtn);
    }

    _setOnlineError(msg) {
      this.body.innerHTML = '';
      const err = document.createElement('div');
      err.className = 'dict-error';
      err.textContent = msg || '在线查词失败';
      this.body.appendChild(err);
      const isUnconfigured = /未配置/.test(msg || '');
      const btn = document.createElement('button');
      btn.className = 'btn-small';
      btn.textContent = isUnconfigured ? '去设置配置在线引擎' : '再试一次';
      btn.onclick = () => {
        if (isUnconfigured) window.location.hash = '#/settings';
        else this._lookup();
      };
      this.body.appendChild(btn);
    }

    _render(d) {
      if ((d.meanings || []).some((m) => /词义查询失败|词义待补充/.test(m))) {
        this._setError((d.meanings || [])[0] || '查词失败');
        return;
      }
      const R = global.AiduDictCardRender;
      const parts = [
        R.renderHeader(d, (w) => this._speakAndTrack(w)),
        ...R.renderDefinitions(d),
        ...R.renderContextExamples(d),
        ...R.renderActions(d, {
          onEnrich: (btn, label) => this._handleEnrich(btn, label),
          onSaveOnline: (btn) => this._handleSaveOnline(btn, d),
          onAddVocab: (btn) => this._handleAddVocab(btn, d),
        }),
      ];
      this.body.innerHTML = '';
      parts.forEach((p) => this.body.appendChild(p));
      this._maybeAppendOnlineLookup();
    }

    _handleEnrich(btn, label) {
      const gen = this._lookupGen;
      btn.disabled = true;
      btn.textContent = '生成中…';
      AiduDictionaryService.lookup(this._word, this._profileId, this._context, true).then((res) => {
        if (gen !== this._lookupGen) return;
        if (!res.ok) {
          btn.disabled = false;
          btn.textContent = label;
          AiduToast.show(res.error || '生成失败', 'error');
          return;
        }
        this._render(res.data);
      }).catch((e) => {
        if (gen !== this._lookupGen) return;
        btn.disabled = false;
        btn.textContent = label;
        AiduToast.show((e && e.message) || '生成失败', 'error');
      });
    }

    _handleSaveOnline(btn, d) {
      btn.disabled = true;
      btn.textContent = '存入中…';
      AiduDictionaryService.confirmOnlineSave(this._word, this._profileId, d).then((res) => {
        if (!res.ok) {
          btn.disabled = false;
          btn.textContent = '存入我的词典';
          AiduToast.show(res.error || '存入失败', 'error');
          return;
        }
        btn.textContent = '✓ 已存入我的词典';
      }).catch((e) => {
        btn.disabled = false;
        btn.textContent = '存入我的词典';
        AiduToast.show((e && e.message) || '存入失败', 'error');
      });
    }

    _handleAddVocab(btn, d) {
      const prevLabel = btn.textContent || '+ 加入生词本';
      btn.disabled = true;
      btn.textContent = '加入中…';
      AiduDictionaryService.addToVocab(d.word, this._profileId, this._context, this._source).then((r) => {
        if (!r.ok) {
          btn.disabled = false;
          btn.textContent = prevLabel;
          AiduToast.show('加入失败: ' + (r.error || ''), 'error');
          return;
        }
        btn.textContent = '✓ 已加入生词本';
        this.onVocabAdded && this.onVocabAdded(d.word);
        AiduDictionaryService.ttsCacheWord(d.word).catch(() => {});
        if (r.data && r.data.common_word) {
          AiduToast.show('「' + d.word + '」是很常见的词, 确认要背它吗?', 'info');
        }
      }).catch((e) => {
        btn.disabled = false;
        btn.textContent = prevLabel;
        AiduToast.show('加入失败: ' + ((e && e.message) || e), 'error');
      });
    }
  }

  global.DictionaryPanel = DictionaryPanel;
})(window);
