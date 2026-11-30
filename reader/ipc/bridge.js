/**
 * ipc/bridge.js —— 唯一 IPC 出口 (3.7 安全边界)
 * - 桌面模式 (Tauri): 走 window.__TAURI__.core.invoke / event.listen
 * - 服务端模式 (13 Docker Web): 自动切换 HTTP /api/invoke/* + SSE /api/events + 网页上传/登录
 */
(function (global) {
  'use strict';

  function getCore() {
    return (typeof window !== 'undefined' && window.__TAURI__ && window.__TAURI__.core) || null;
  }

  function isDesktop() {
    return !!getCore();
  }

  // ---- Web 模式: SSE 事件订阅总线 ----
  let _sse = null;
  const _sseListeners = new Map();

  function ensureEventSource() {
    if (_sse || typeof EventSource === 'undefined') return;
    _sse = new EventSource('/api/events');
    _sse.onmessage = (ev) => {
      try {
        const msg = JSON.parse(ev.data);
        const list = _sseListeners.get(msg.event);
        if (list) list.forEach((fn) => fn({ payload: msg.payload }));
      } catch (_) { /* 忽略非 JSON 心跳 */ }
    };
  }

  function webListen(event, handler) {
    ensureEventSource();
    if (!_sseListeners.has(event)) _sseListeners.set(event, new Set());
    _sseListeners.get(event).add(handler);
    return function unlisten() {
      const set = _sseListeners.get(event);
      if (set) set.delete(handler);
    };
  }

  // ---- Web 模式: 口令登录模态 (401 时自动弹出) ----
  let _loginPromise = null;
  function promptWebLogin() {
    if (_loginPromise) return _loginPromise;
    _loginPromise = new Promise((resolve) => {
      const overlay = document.createElement('div');
      overlay.style.cssText = 'position:fixed;inset:0;z-index:9999;display:flex;align-items:center;justify-content:center;background:rgba(0,0,0,0.45);';
      const box = document.createElement('div');
      box.style.cssText = 'background:var(--md-sys-color-surface);color:var(--md-sys-color-on-surface);padding:24px;border-radius:16px;min-width:300px;box-shadow:0 8px 32px rgba(0,0,0,0.25);display:flex;flex-direction:column;gap:12px;';
      box.innerHTML = '<h3 style="margin:0;font-size:18px;">aidulc 访问验证</h3><p style="margin:0;font-size:13px;opacity:0.8;">输入管理员口令 (AIDULC_AUTH_TOKEN), 或管理员给的 6 位手机配对码</p>';
      const input = document.createElement('input');
      input.type = 'password';
      input.placeholder = '输入口令…';
      input.style.cssText = 'padding:10px 12px;border-radius:8px;border:1px solid var(--md-sys-color-outline);background:transparent;color:inherit;font-size:14px;';
      const err = document.createElement('div');
      err.style.cssText = 'color:var(--md-sys-color-error);font-size:12px;min-height:16px;';
      const btn = document.createElement('button');
      btn.textContent = '登录';
      btn.style.cssText = 'padding:10px;border:none;border-radius:8px;background:var(--md-sys-color-primary);color:var(--md-sys-color-on-primary);font-size:14px;cursor:pointer;';
      const submit = async () => {
        const res = await fetch('/api/auth/login', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ token: input.value }),
        });
        if (res.ok) {
          overlay.remove();
          _loginPromise = null;
          resolve(true);
        } else if (res.status === 429) {
          err.textContent = '尝试次数过多，请 10 分钟后再试';
        } else {
          err.textContent = '口令或配对码不正确，请重试';
        }
      };
      btn.onclick = submit;
      input.onkeydown = (e) => { if (e.key === 'Enter') submit(); };
      box.append(input, err, btn);
      overlay.appendChild(box);
      document.body.appendChild(overlay);
      input.focus();
    });
    return _loginPromise;
  }

  // ---- Web 模式: 浏览器选择 .zip 上传导入书包 ----
  function pickZipAndUpload() {
    return new Promise((resolve) => {
      const inp = document.createElement('input');
      inp.type = 'file';
      inp.accept = '.zip';
      let handled = false;
      inp.onchange = async () => {
        handled = true;
        const file = inp.files && inp.files[0];
        if (!file) return resolve({ ok: true, data: { cancelled: true } });
        try {
          const fd = new FormData();
          fd.append('file', file);
          const resp = await fetch('/api/books/import-zip', { method: 'POST', body: fd });
          const body = await resp.json();
          if (!resp.ok || !body.ok) resolve({ ok: false, error: body.error || '上传失败' });
          else resolve({ ok: true, data: body.data });
        } catch (e) {
          resolve({ ok: false, error: String(e) });
        }
      };
      window.addEventListener('focus', () => {
        setTimeout(() => { if (!handled && (!inp.files || !inp.files.length)) resolve({ ok: true, data: { cancelled: true } }); }, 400);
      }, { once: true });
      inp.click();
    });
  }

  // ---- Web 模式: 生词本发音降级为浏览器 Web Speech API ----
  function speakFallback(word) {
    try {
      if (typeof window !== 'undefined' && window.speechSynthesis && word) {
        window.speechSynthesis.cancel();
        const u = new SpeechSynthesisUtterance(word);
        u.lang = 'en-US';
        window.speechSynthesis.speak(u);
      }
    } catch (_) { /* 忽略不支持的环境 */ }
    return { ok: true, data: null };
  }

  async function webInvoke(cmd, args) {
    if (cmd === 'book_import') return pickZipAndUpload();
    if (cmd === 'tts_synth_word') return speakFallback(args && args.word);
    if (cmd === 'tts_prewarm' || cmd === 'tts_cache_word') return { ok: true, data: null };

    const headers = () => {
      const h = { 'Content-Type': 'application/json' };
      const t = window.AiduAuth && AiduAuth.token && AiduAuth.token();
      if (t) h.Authorization = 'Bearer ' + t;
      return h;
    };
    const doFetch = () => fetch('/api/invoke/' + encodeURIComponent(cmd), {
      method: 'POST',
      headers: headers(),
      body: JSON.stringify(args || {}),
    });

    try {
      let resp = await doFetch();
      if (resp.status === 401) {
        // 2.0: 登录页由 main.js 统一接管 —— 清会话即可, 不再用旧的 promptWebLogin 弹框
        if (window.AiduAuth) AiduAuth.clear();
        return { ok: false, error: '需要重新登录', error_code: 'AUTH_REQUIRED' };
      }
      const body = await resp.json();
      if (body && typeof body.ok === 'boolean') return body;
      return { ok: resp.ok, data: body };
    } catch (e) {
      // 2.0: 断网时读书包里已有的离线内容 (G11) —— 只有在本地确实下过这本书才兜底
      const offline = await offlineFallback(cmd, args);
      if (offline) return offline;
      return { ok: false, error: String(e) };
    }
  }

  /** 离线兜底: 只覆盖"打开已下载的书"这条路径, 不假装其它命令也成功。 */
  async function offlineFallback(cmd, args) {
    const off = window.AiduOffline;
    if (!off) return null;
    try {
      if (cmd === 'load_bookpack') {
        const bp = await off.bookpack(args && args.bookId);
        if (!bp) return null;
        return { ok: true, data: Object.assign({}, bp.head, { pack_dir: '', offline: true }) };
      }
      if (cmd === 'load_bookpack_chapter') {
        const id = args && args.bookId;
        const idx = Number(args && args.chapterIndex) || 0;
        const ch = await off.chapterJson(id, idx);
        return ch ? { ok: true, data: ch } : null;
      }
      if (cmd === 'reading_get') {
        const uid = window.AiduAuth && AiduAuth.user() ? AiduAuth.user().id : 'me';
        const rows = await off.loadMirror(uid, 'reading');
        const hit = (rows || []).find((r) => r.book_key === (args && args.bookKey));
        return { ok: true, data: hit || null };
      }
      if (cmd === 'vocab_all') {
        const uid = window.AiduAuth && AiduAuth.user() ? AiduAuth.user().id : 'me';
        return { ok: true, data: await off.loadMirror(uid, 'vocab') };
      }
      if (cmd === 'highlights_list') {
        const uid = window.AiduAuth && AiduAuth.user() ? AiduAuth.user().id : 'me';
        const rows = await off.loadMirror(uid, 'highlights');
        return { ok: true, data: (rows || []).filter((h) => h.book_key === (args && args.bookKey)) };
      }
      if (cmd === 'highlights_all') {
        const uid = window.AiduAuth && AiduAuth.user() ? AiduAuth.user().id : 'me';
        return { ok: true, data: await off.loadMirror(uid, 'highlights') };
      }
    } catch (_) {
      return null;
    }
    return null;
  }

  // ---- 公开能力探测 (Rev.2 §3.1-3): 启动时唯一免登录接口 ----
  async function publicCapabilities() {
    if (isDesktop()) return { ok: true, data: null };
    try {
      const resp = await fetch('/api/capabilities');
      if (!resp.ok) return { ok: false, error: '服务端返回 ' + resp.status };
      const body = await resp.json();
      return body && body.ok ? body : { ok: false, error: (body && body.error) || '能力探测失败' };
    } catch (e) {
      return { ok: false, error: String(e) };
    }
  }

  /** 登录态确认 (仅 Web): auth_required 时先弹口令框, 避免每个请求都吃一次 401。 */
  async function ensureWebLogin() {
    if (isDesktop()) return true;
    return promptWebLogin();
  }

  async function invoke(cmd, args) {
    const core = getCore();
    if (!core) return webInvoke(cmd, args);
    const start = Date.now();
    logBridge('invoke:' + cmd);
    try {
      const r = await core.invoke(cmd, args || {});
      logBridge('ok:' + cmd + ' ' + (Date.now() - start) + 'ms');
      return { ok: true, data: r };
    } catch (e) {
      logBridge('err:' + cmd + ' ' + (Date.now() - start) + 'ms ' + String(e).slice(0, 200));
      return { ok: false, error: String(e) };
    }
  }

  function logBridge(msg) {
    try {
      const core = getCore();
      if (core) {
        core.invoke('log_from_frontend', { level: 'info', module: 'bridge', message: msg }).catch(() => {});
      }
    } catch (_) {}
  }

  function listen(event, handler) {
    if (!isDesktop()) return webListen(event, handler);
    const p = window.__TAURI__.event.listen(event, handler);
    return function unlisten() {
      p.then((fn) => { if (typeof fn === 'function') fn(); }).catch(() => {});
    };
  }

  function pickFiles(extensions) {
    return invoke('pick_files', { extensions: extensions || ['epub', 'pdf', 'txt'] });
  }

  function openPath(path) {
    return invoke('plugin:opener|open_path', { path });
  }

  const library = {
    list: (kind, userId) => invoke('library_list', { kind: kind || null, userId: userId || null }),
    register: (b) => invoke('library_register', {
      id: b.id, title: b.title, sourcePath: b.sourcePath,
      packDir: b.packDir, profileId: b.profileId,
      chapterCount: b.chapterCount, failedCount: b.failedCount,
    }),
    remove: (id, deleteFiles) => invoke('library_remove', { id, deleteFiles }),
    open: (id) => invoke('library_open', { id }),
    editionLookup: (editionId) => invoke('edition_lookup', { editionId }),
  };

  const bookpack = {
    load: (bookId) => invoke('load_bookpack', { bookId }),
    loadChapter: (bookId, chapterIndex) => invoke('load_bookpack_chapter', { bookId, chapterIndex }),
    readAudio: (basePath, file) => invoke('read_audio', { basePath, file }),
    readImage: (basePath, file) => invoke('read_image', { basePath, file }),
    writeCoverThumb: (packDir, dataB64) => invoke('write_cover_thumb', { packDir, dataB64 }),
  };

  const profiles = {
    list: () => invoke('profile_list'),
    upsert: (profile) => invoke('profile_upsert', { profile }),
    remove: (id) => invoke('profile_delete', { id }),
  };
  const users = {
    list: () => invoke('users_list'),
    create: (name) => invoke('users_create', { name }),
    delete: (id) => invoke('users_delete', { id }),
  };
  const settings = {
    get: (profileId, userId) => invoke('settings_get', { profileId, userId }),
    upsert: (settings) => invoke('settings_upsert', { settings }),
  };

  const reading = {
    save: (s) => invoke('reading_save', { state: {
      user_id: s.userId || 'me',
      book_key: s.bookKey, chapter: s.chapter,
      position_ms: s.position_ms, bookmarks: s.bookmarks,
      verified: s.verified || {},
      time_spent_ms: s.time_spent_ms || 0,
    } }),
    get: (bookKey, userId) => invoke('reading_get', { bookKey, userId }),
  };

  const transfer = {
    exportData: (scope) => invoke('transfer_export', { scope: scope && scope.length ? scope : null }),
    // Web 管理端可显式选择目标账户；桌面单机传 null，后端仍是默认账户。
    importData: (backup, targetUserId) => invoke('transfer_import', {
      backup,
      targetUserId: targetUserId && global.AiduAuth && AiduAuth.isWeb && AiduAuth.isWeb()
        ? targetUserId
        : null,
    }),
  };

  const highlights = {
    list: (bookKey, userId) => invoke('highlights_list', { bookKey, userId }),
    all: (lang) => invoke('highlights_all', { lang: lang || null, userId: currentUser() }),
    save: (h) => invoke('highlights_save', { highlight: h }),
    remove: (id, userId) => invoke('highlights_remove', { id, userId: userId || currentUser() }),
  };

  const highlightTags = {
    list: (userId) => invoke('highlight_tag_list', { userId }),
    create: (tag) => invoke('highlight_tag_create', { tag }),
    rename: (userId, id, label) => invoke('highlight_tag_rename', { userId, id, label }),
    remove: (userId, id) => invoke('highlight_tag_delete', { userId, id }),
  };

  const srs = {
    preview: (userId, profileId, lemma) => invoke('srs_preview', { userId, profileId, lemma }),
    grade: (userId, profileId, lemma, grade) => invoke('srs_grade', { userId, profileId, lemma, grade }),
    restore: (userId, profileId, entry) => invoke('vocab_restore', { userId, profileId, entry }),
  };

  global.AiduBridge = { invoke, listen, pickFiles, openPath, publicCapabilities, ensureWebLogin, library, bookpack, profiles, users, settings, reading, transfer, highlights, highlightTags, srs };
})(window);
