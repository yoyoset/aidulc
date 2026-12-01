/**
 * core/runtime_modules.js —— 运行形态/模块装配的纯逻辑 (Rev.2 §3.1-4, 2026-11-29)
 *
 * 后端 `domain/runtime_profile.rs` 是唯一真相源; 这里**只消费** `modules`, 不再
 * 按 `local_gpu_prep` 之类的特性自己推导该不该显示某个页面 (旧 main.js 用
 * `document.querySelector('[data-route=prep]').style.display='none'` 补这种洞,
 * 结果服务端一刷新又冒出来)。
 *
 * 保持零 DOM 依赖: 只做数组/对象判断, 由 vitest 直接覆盖。
 */
(function (global) {
  'use strict';

  /** 后端可能声明的全部模块 (顺序 = 导航顺序)。 */
  const MODULES = ['library', 'bookshelf', 'words', 'study', 'reader', 'vocab', 'prep', 'settings', 'me', 'admin', 'wizard'];

  /** 后端不可达时的兜底 (仅桌面端用; Web 端必须显示错误, 绝不能回退成桌面界面)。 */
  const DESKTOP_FALLBACK = {
    runtime: 'desktop',
    mode: 'desktop-full',
    api_version: '1',
    scope: 'admin',
    modules: ['library', 'reader', 'prep', 'settings', 'wizard'],
    features: {
      local_gpu_prep: true,
      local_llm_dict: true,
      local_tts_daemon: true,
      local_models: true,
      native_file_dialog: true,
      data_root_management: true,
      book_upload_import: true,
      remote_push: true,
      auth_required: false,
      audio_aac: false,
    },
  };

  /** 路由别名: 旧入口/旧书签不断链 (products→library, models→settings, review→vocab, dashboard→admin)。 */
  const ALIASES = { products: 'library', models: 'settings', review: 'vocab', dashboard: 'admin' };

  let _caps = null;

  /** main.js 探测到能力后存进来, 供 dictionary_panel 等深层组件读细粒度开关。 */
  function setCapabilities(caps) {
    _caps = caps || null;
  }

  function getCapabilities() {
    return _caps;
  }

  function modulesOf(caps) {
    if (!caps || !Array.isArray(caps.modules)) return DESKTOP_FALLBACK.modules.slice();
    return caps.modules.slice();
  }

  function hasModule(caps, id) {
    return modulesOf(caps).indexOf(id) >= 0;
  }

  /** 默认落点: 服务端是纯净书架, 生产端是"我的书"(原书→译本两层)。 */
  function defaultRoute(caps) {
    const mods = modulesOf(caps);
    if (mods.indexOf('bookshelf') >= 0) return 'bookshelf';
    if (mods.indexOf('library') >= 0) return 'library';
    if (mods.indexOf('reader') >= 0) return 'reader';
    return 'settings';
  }

  /**
   * 路由守卫: 模块未启用 → 静默回默认落点 (不显示空白页)。
   * 返回原文路由 (含别名), 交给 Router 自己处理别名重定向。
   */
  function guardRoute(caps, route) {
    const raw = String(route == null ? '' : route).split('?')[0];
    const target = ALIASES[raw] || raw;
    if (!target) return defaultRoute(caps);
    if (MODULES.indexOf(target) < 0) return defaultRoute(caps);
    if (!hasModule(caps, target)) return defaultRoute(caps);
    return raw;
  }

  /** 顶栏左侧的文字导航 (每日目的地); 服务端不出现"我的书/备料"。
   *  2.1: 词库 (#/words) 取代生词本成为一级入口; 旧 #/vocab 仍可直达 (兼容)。 */
  function navItems(caps) {
    const items = [];
    if (hasModule(caps, 'library')) items.push({ route: 'library', label: '我的书' });
    if (hasModule(caps, 'bookshelf')) items.push({ route: 'bookshelf', label: '书架' });
    if (hasModule(caps, 'words')) items.push({ route: 'words', label: '词库' });
    if (hasModule(caps, 'study')) items.push({ route: 'study', label: '学习' });
    // 没有独立学习域时才把生词本作为一级入口 (桌面形态)
    if (!hasModule(caps, 'words') && hasModule(caps, 'vocab') && !hasModule(caps, 'study')) {
      items.push({ route: 'vocab', label: '生词本' });
    }
    return items;
  }

  /** 细粒度能力开关: 未声明时按 fallback (桌面老行为) 处理, 不让新字段缺席关掉功能。 */
  function feature(caps, name, fallback) {
    const src = caps || _caps;
    const f = src && src.features;
    if (!f || typeof f[name] !== 'boolean') return fallback !== false;
    return f[name];
  }

  /** 缓存版: 深层组件 (词典面板等) 不持有 caps 对象, 走这里。 */
  function cachedFeature(name, fallback) {
    return feature(_caps, name, fallback);
  }

  global.AiduRuntimeModules = {
    MODULES,
    DESKTOP_FALLBACK,
    setCapabilities,
    getCapabilities,
    modulesOf,
    hasModule,
    defaultRoute,
    guardRoute,
    navItems,
    feature,
    cachedFeature,
  };
})(typeof window !== 'undefined' ? window : globalThis);
