/**
 * services/auth_client.js —— 账户会话 / 请求封装 (Aidulc 2.0)
 *
 * 职责 (只有这一处):
 *  - 保存当前登录会话 (token + user) 到 localStorage, 重启仍在
 *  - 所有 /api/v1/* 请求统一带 Bearer (Cookie 也由服务端下发, 双保险)
 *  - 401 → 清会话并通知外层回登录页 (不在这里弹窗, 避免和旧 promptWebLogin 打架)
 *
 * 桌面端 (__TAURI__) 不经过这里: 桌面是单机备料台, 没有账户概念。
 */
(function (global) {
  'use strict';

  const STORAGE_KEY = 'aidulc.session.v2';

  let _session = null;
  let _loaded = false;

  function load() {
    if (_loaded) return _session;
    _loaded = true;
    try {
      const raw = global.localStorage && localStorage.getItem(STORAGE_KEY);
      _session = raw ? JSON.parse(raw) : null;
    } catch (_) {
      _session = null;
    }
    if (_session && (!_session.token || !_session.user || !_session.user.id)) _session = null;
    return _session;
  }

  function save(session) {
    _session = session || null;
    _loaded = true;
    try {
      if (_session) localStorage.setItem(STORAGE_KEY, JSON.stringify(_session));
      else localStorage.removeItem(STORAGE_KEY);
    } catch (_) {}
    if (typeof global.dispatchEvent === 'function' && typeof CustomEvent === 'function') {
      global.dispatchEvent(new CustomEvent('aidulc:account-changed', { detail: _session }));
    }
  }

  function isWeb() {
    return !global.__TAURI__;
  }

  function user() {
    const s = load();
    return s ? s.user : null;
  }

  function token() {
    const s = load();
    return s ? s.token : '';
  }

  function isLoggedIn() {
    return !!token();
  }

  function isAdmin() {
    const u = user();
    return !!u && u.role === 'admin';
  }

  function languages() {
    const u = user();
    return u && Array.isArray(u.languages) && u.languages.length ? u.languages : ['en'];
  }

  function primaryLang() {
    return languages()[0] || 'en';
  }

  /** 统一的 JSON 请求。返回 {ok, data|error, error_code, status}。 */
  async function request(path, options) {
    const opts = Object.assign({ method: 'GET', headers: {} }, options || {});
    opts.headers = Object.assign({ 'Content-Type': 'application/json' }, opts.headers);
    const t = token();
    if (t) opts.headers.Authorization = 'Bearer ' + t;
    if (opts.body && typeof opts.body !== 'string') opts.body = JSON.stringify(opts.body);
    let res;
    try {
      res = await fetch(path, opts);
    } catch (e) {
      return { ok: false, error: '无法连接服务器，请检查网络或主库状态', status: 0 };
    }
    let payload = null;
    try {
      const text = await res.text();
      payload = text ? JSON.parse(text) : null;
    } catch (_) {
      payload = null;
    }
    if (res.status === 401 && isWeb() && !String(path || '').startsWith('/api/v1/auth/login')) {
      // 会话失效: 清掉本地登录态, 交给登录页处理 (登录接口本身 401 只返回表单错误)
      save(null);
    }
    const data = payload && payload.data !== undefined ? payload.data : payload;
    const fallbackErr = !res.ok && !payload ? ('服务器响应异常 (HTTP ' + res.status + ')') : null;
    return {
      ok: res.ok && (!payload || payload.ok !== false),
      status: res.status,
      data,
      error: (payload && (payload.error && (payload.error.message || payload.error) || payload.error)) || fallbackErr,
      error_code: payload && payload.error && payload.error.code,
    };
  }

  /** 公开接口: 服务器是否已建管理员 + 可选成员列表 (登录页用, 不需要会话) */
  async function bootstrap() {
    const res = await request('/api/v1/bootstrap');
    return res;
  }

  async function login(username, password) {
    const res = await request('/api/v1/auth/login', {
      method: 'POST',
      body: { username: username, password: password || '' },
    });
    if (res.ok && res.data && res.data.token && res.data.user) {
      save({ token: res.data.token, user: res.data.user, at: Date.now() });
    }
    return res;
  }

  async function setup(username, name, password) {
    const res = await request('/api/v1/auth/setup', {
      method: 'POST',
      body: { username: username, name: name || username, password: password },
    });
    if (res.ok && res.data && res.data.token) {
      save({ token: res.data.token, user: res.data.user, at: Date.now() });
    }
    return res;
  }

  async function me() {
    const res = await request('/api/v1/me');
    if (res.ok && res.data && res.data.user) {
      const s = load() || { token: token() };
      save({ token: s.token, user: res.data.user, at: s.at || Date.now() });
    }
    return res;
  }

  async function updateMe(patch) {
    const res = await request('/api/v1/me', { method: 'PATCH', body: patch || {} });
    if (res.ok && res.data) {
      const s = load() || { token: token() };
      save({ token: s.token, user: res.data, at: s.at || Date.now() });
    }
    return res;
  }

  async function logout() {
    try {
      await request('/api/v1/auth/logout', { method: 'POST', body: {} });
    } catch (_) {}
    save(null);
  }

  /** 需要重新登录时把用户送回登录页 (main.js 监听这个事件) */
  function watchSession() {
    const kick = () => {
      if (isWeb() && !isLoggedIn() && typeof global.dispatchEvent === 'function') {
        global.dispatchEvent(new CustomEvent('aidulc:need-login'));
      }
    };
    if (typeof global.addEventListener === 'function') {
      global.addEventListener('aidulc:account-changed', (e) => {
        if (!e || !e.detail) kick();
      });
    }
  }

  function clear() {
    save(null);
  }

  global.AiduAuth = {
    STORAGE_KEY,
    user,
    token,
    clear,
    isLoggedIn,
    isAdmin,
    isWeb,
    languages,
    primaryLang,
    request,
    bootstrap,
    login,
    setup,
    me,
    updateMe,
    logout,
    clear: () => save(null),
    watchSession,
  };
})(window);
