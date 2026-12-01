import { describe, it, expect, beforeAll } from 'vitest';

let R;

const desktop = {
  runtime: 'desktop',
  mode: 'desktop-full',
  modules: ['library', 'reader', 'vocab', 'prep', 'settings', 'wizard'],
  features: { local_gpu_prep: true, local_llm_dict: true },
};
const prep = {
  mode: 'prep-workbench',
  modules: ['library', 'reader', 'prep', 'settings', 'wizard'],
  features: { local_gpu_prep: true },
};
const server = {
  runtime: 'server',
  mode: 'reader-server',
  modules: ['bookshelf', 'reader', 'vocab', 'admin'],
  features: { local_gpu_prep: false, local_llm_dict: false, book_upload_import: true },
};

beforeAll(async () => {
  await import('../core/runtime_modules.js');
  R = globalThis.AiduRuntimeModules;
});

describe('AiduRuntimeModules', () => {
  it('hasModule 按后端 modules 判断, 不看 features', () => {
    expect(R.hasModule(server, 'bookshelf')).toBe(true);
    expect(R.hasModule(server, 'library')).toBe(false);
    expect(R.hasModule(server, 'prep')).toBe(false);
    // 无 GPU 桌面端仍然有备料台 (Rev.2 §3.6)
    expect(R.hasModule({ ...desktop, features: { local_gpu_prep: false } }, 'prep')).toBe(true);
  });

  it('默认落点: 服务端=书架, 桌面=我的书', () => {
    expect(R.defaultRoute(server)).toBe('bookshelf');
    expect(R.defaultRoute(desktop)).toBe('library');
    expect(R.defaultRoute(prep)).toBe('library');
  });

  it('路由守卫: 未启用模块静默回默认落点, 别名路由放行', () => {
    expect(R.guardRoute(server, 'prep')).toBe('bookshelf');
    expect(R.guardRoute(server, 'library')).toBe('bookshelf');
    expect(R.guardRoute(server, 'settings')).toBe('bookshelf');
    expect(R.guardRoute(server, 'wizard')).toBe('bookshelf');
    expect(R.guardRoute(server, 'reader')).toBe('reader');
    expect(R.guardRoute(server, 'admin')).toBe('admin');
    // 别名: review→vocab 仍存在时可进, 目标模块不在则回默认
    expect(R.guardRoute(desktop, 'review')).toBe('review');
    expect(R.guardRoute(server, 'review')).toBe('review');
    expect(R.guardRoute(server, 'models')).toBe('bookshelf'); // settings 未启用
    expect(R.guardRoute(desktop, 'models')).toBe('models');
    expect(R.guardRoute(server, 'nonsense')).toBe('bookshelf');
  });

  it('导航项: 服务端是 书架/词库, 桌面是 我的书/生词本 (兼容)', () => {
    const v21 = { ...server, modules: ['bookshelf', 'words', 'vocab', 'me', 'admin'] };
    expect(R.navItems(v21).map((x) => x.route)).toEqual(['bookshelf', 'words']);
    expect(R.navItems(v21).map((x) => x.label)).toEqual(['书架', '词库']);
    // 没有 words 模块的旧服务端仍显示生词本 — 不砍在用的入口
    expect(R.navItems(server).map((x) => x.label)).toEqual(['书架', '生词本']);
    expect(R.navItems(desktop).map((x) => x.label)).toEqual(['我的书', '生词本']);
    expect(R.navItems(prep).map((x) => x.route)).toEqual(['library']);
  });

  it('me 模块: reader 可达, 不在桌面形态出现', () => {
    const readerMe = { runtime: 'server', mode: 'reader-server', modules: ['bookshelf', 'study', 'reader', 'vocab', 'me'], features: {} };
    expect(R.hasModule(readerMe, 'me')).toBe(true);
    expect(R.guardRoute(readerMe, 'me')).toBe('me');
    expect(R.hasModule(desktop, 'me')).toBe(false);
    expect(R.guardRoute(desktop, 'me')).toBe('library');
  });

  it('feature: 未声明时按 fallback, 显式 false 才算关', () => {
    expect(R.feature(server, 'local_llm_dict', true)).toBe(false);
    expect(R.feature(server, 'audio_aac', true)).toBe(true); // 字段缺席 → 不误关
    expect(R.feature(desktop, 'local_llm_dict', false)).toBe(true);
    expect(R.feature(null, 'local_llm_dict', true)).toBe(true);
    expect(R.feature(null, 'local_llm_dict', false)).toBe(false);
  });

  it('缓存: setCapabilities 后 cachedFeature 读得到, 兜底是桌面形态', () => {
    R.setCapabilities(server);
    expect(R.cachedFeature('local_llm_dict', true)).toBe(false);
    expect(R.getCapabilities()).toBe(server);
    R.setCapabilities(null);
    expect(R.defaultRoute(null)).toBe('library');
    expect(R.modulesOf(null)).toEqual(R.DESKTOP_FALLBACK.modules);
  });
});
