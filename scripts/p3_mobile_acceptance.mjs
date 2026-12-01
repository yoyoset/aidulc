/**
 * scripts/p3_mobile_acceptance.mjs —— 390×844 移动端验收基线 (P3-1a)
 *
 * 用真实 Chrome (headless) + 真实前端代码, 通过拦截 `/api/*` 提供**固定 fixture**:
 * 不写生产库、不需要真服务器。报告与截图落在 docs/measurements/v2-mobile-390/。
 *
 * 断言分两类:
 *  - 阻断 (exit 1): 页面没启动、document 横向溢出。
 *  - 基线发现 (写进报告, 不阻断): 可见触控目标 < 44×44、底栏遮挡、浮层残留数量。
 *    这些是 P3-2 的输入, 基线阶段先量化, 不在本脚本里偷偷改 UI。
 *
 * 用法: node scripts/p3_mobile_acceptance.mjs
 */
import { existsSync, mkdirSync, writeFileSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch } from './cdp_client.mjs';

const __dirname = dirname(fileURLToPath(import.meta.url));
const ROOT = join(__dirname, '..');
const INDEX = 'file:///' + join(ROOT, 'reader', 'index.html').replace(/\\/g, '/');
const OUT = join(ROOT, 'docs', 'measurements', 'v2-mobile-390');
mkdirSync(OUT, { recursive: true });

const FIXTURE = JSON.parse(readFileSync(join(__dirname, 'p3_fixture_books.json'), 'utf8'));

const USER = {
  id: 'u-reader',
  username: 'kid',
  name: '小明',
  role: 'user',
  languages: ['en'],
  allowed_tags: [],
  target_lang: 'zh-CN',
};

const CAPS = {
  runtime: 'server',
  mode: 'reader-server',
  api_version: '1',
  scope: 'user',
  modules: ['bookshelf', 'study', 'reader', 'vocab', 'me'],
  features: {
    local_gpu_prep: false,
    local_llm_dict: false,
    local_tts_daemon: false,
    local_models: false,
    native_file_dialog: false,
    data_root_management: false,
    book_upload_import: false,
    remote_push: false,
    auth_required: true,
    audio_aac: false,
  },
  bookpack_schema: { min: 1, max: 1 },
  ai_lookup: { configured: false, enabled: false, model: '' },
};

function initScript() {
  const json = (v) => new Response(JSON.stringify(v), {
    status: 200,
    headers: { 'Content-Type': 'application/json' },
  });
  const invokeData = {
    runtime_capabilities: CAPS,
    library_list: FIXTURE.books,
    vocab_all: FIXTURE.vocab,
    highlights_all: FIXTURE.highlights,
    reading_get: null,
    reading_stats: { today_ms: 1200000, total_ms: 5400000, daily: [] },
    reviews_due_count: 3,
    vocab_stats: { total: 42, due: 3, new: 5 },
    profile_list: [{ id: 'default', name: '成人自读', explain_strategy: 'brief', voice: 'af_heart', speed: 1.0, highlight_granularity: 'sentence' }],
    users_list: [{ id: USER.id, name: USER.name, role: USER.role }],
    settings_get: { font_size: 18, line_height: 1.7, content_width: 760, theme: 'light', highlight_granularity: 'sentence', child_mode: false, display_mode: 'guess', pace: 'flow', preset: 'shadow', speed: 1.0, palette: 'clay' },
    components_health: [],
    load_bookpack: { bookpack: FIXTURE.bookpack, basePath: '', bookId: 'b1' },
    load_bookpack_chapter: FIXTURE.chapter,
    highlights_list: FIXTURE.highlights,
    timing_offsets_list: [],
    bookmarks_list: {},
  };
  // 包成函数源码, 由 Page.addScriptToEvaluateOnNewDocument 注入
  return `(() => {
    try { localStorage.setItem('aidulc.session.v2', ${JSON.stringify(JSON.stringify({ token: 'fixture-token', user: USER }))}); } catch (_) {}
    const invokeData = ${JSON.stringify(invokeData)};
    const fixture = ${JSON.stringify(FIXTURE)};
    const json = (v) => new Response(JSON.stringify(v), { status: 200, headers: { 'Content-Type': 'application/json' } });
    const realFetch = window.fetch.bind(window);
    window.fetch = (url, opts) => {
      const u = String(url);
      try {
        if (u.indexOf('/api/v1/bootstrap') === 0) return Promise.resolve(json({ ok: true, data: { initialized: true, users: [${JSON.stringify(USER)}] } }));
        if (u.indexOf('/api/capabilities') === 0) return Promise.resolve(json({ ok: true, data: { runtime: 'server', version: 'fixture' } }));
        if (u.indexOf('/api/v1/catalog') === 0) return Promise.resolve(json({ ok: true, data: { languages: ['en'], allowed_tags: [], books: fixture.books } }));
        if (u.indexOf('/api/v1/books/b1/bundle') === 0) {
          return Promise.resolve(json({ ok: true, data: {
            id: 'b1', content_sha256: 'sha-b1', source_language: 'en', target_language: 'zh-CN',
            tags: ['kids'], audio_variant: 'opus', bookpack: fixture.bookpack,
            files: [{ path: 'audio/ch01.opus', url: '/mock/audio1', bytes: 4, audio: true }],
            total_bytes: 4,
          } }));
        }
        if (u.indexOf('/mock/audio1') === 0) {
          return Promise.resolve(new Response(new Uint8Array([1, 2, 3, 4]), { status: 200, headers: { 'Content-Type': 'audio/ogg' } }));
        }
        if (u.indexOf('/api/invoke/') === 0) {
          const cmd = decodeURIComponent(u.slice('/api/invoke/'.length).split('?')[0]);
          const data = Object.prototype.hasOwnProperty.call(invokeData, cmd) ? invokeData[cmd] : null;
          return Promise.resolve(json({ ok: true, data: data }));
        }
      } catch (_) {}
      if (u.indexOf('/api/') === 0) return Promise.resolve(json({ ok: true, data: null }));
      return realFetch(url, opts);
    };
  })();`;
}

function loginInitScript() {
  return `(() => {
    try { localStorage.removeItem('aidulc.session.v2'); } catch (_) {}
    const json = (v) => new Response(JSON.stringify(v), { status: 200, headers: { 'Content-Type': 'application/json' } });
    const user = ${JSON.stringify({ id: 'u-reader', username: 'kid', name: '小明', role: 'user', languages: ['en'], allowed_tags: [] })};
    window.fetch = (url, opts) => {
      const u = String(url);
      if (u.indexOf('/api/v1/bootstrap') === 0) return Promise.resolve(json({ ok: true, data: { initialized: true, users: [user] } }));
      if (u.indexOf('/api/capabilities') === 0) return Promise.resolve(json({ ok: true, data: { runtime: 'server' } }));
      return Promise.resolve(json({ ok: true, data: null }));
    };
  })();`;
}

function adminInitScript() {
  const admin = {
    id: 'u-admin', username: 'admin', name: '家长', role: 'admin',
    languages: ['en'], allowed_tags: [], target_lang: 'zh-CN',
  };
  const caps = {
    runtime: 'server', mode: 'reader-server', api_version: '1', scope: 'admin',
    modules: ['bookshelf', 'study', 'reader', 'vocab', 'me', 'admin'],
    features: {
      local_gpu_prep: false, local_llm_dict: false, local_tts_daemon: false,
      local_models: false, native_file_dialog: false, data_root_management: false,
      book_upload_import: true, remote_push: false, auth_required: true, audio_aac: true,
    },
    bookpack_schema: { min: 1, max: 1 },
    ai_lookup: { configured: false, enabled: false, model: '' },
  };
  return `(() => {
    try { localStorage.setItem('aidulc.session.v2', ${JSON.stringify(JSON.stringify({ token: 'fixture-admin', user: admin }))}); } catch (_) {}
    const admin = ${JSON.stringify(admin)};
    const caps = ${JSON.stringify(caps)};
    const books = ${JSON.stringify(FIXTURE.books)};
    const json = (v) => new Response(JSON.stringify(v), { status: 200, headers: { 'Content-Type': 'application/json' } });
    const invokeData = {
      runtime_capabilities: caps,
      library_list: books,
      users_list: [admin],
      profile_list: [{ id: 'default', name: '成人自读', explain_strategy: 'brief', voice: 'af_heart', speed: 1.0, highlight_granularity: 'sentence' }],
      settings_get: { font_size: 18, line_height: 1.7, content_width: 760, theme: 'light', highlight_granularity: 'sentence', child_mode: false, display_mode: 'guess', pace: 'flow', preset: 'shadow', speed: 1.0, palette: 'clay' },
    };
    window.fetch = (url) => {
      const u = String(url);
      if (u.indexOf('/api/v1/bootstrap') === 0) return Promise.resolve(json({ ok: true, data: { initialized: true, users: [admin] } }));
      if (u.indexOf('/api/capabilities') === 0) return Promise.resolve(json({ ok: true, data: { runtime: 'server' } }));
      if (u.indexOf('/api/v1/catalog') === 0) return Promise.resolve(json({ ok: true, data: { books, languages: ['en'], allowed_tags: [] } }));
      if (u.indexOf('/api/v1/admin/storage') === 0) return Promise.resolve(json({ ok: true, data: {
        total_bytes: 241591910, shared_pack_dirs: 3, disk_free_bytes: 91364352000, disk_free_known: true,
        books: books.map((b) => ({ id: b.id, title: b.title, bytes: b.pack_size_bytes, pack_present: true, shared: false })),
      } }));
      if (u.indexOf('/api/v1/admin/book-tags') === 0) return Promise.resolve(json({ ok: true, data: { tags: [
        { tag: 'classic', books: 2 }, { tag: 'kids', books: 1 }, { tag: 'business', books: 1 }, { tag: 'advanced', books: 1 },
      ] } }));
      if (u.indexOf('/api/invoke/') === 0) {
        const cmd = decodeURIComponent(u.slice('/api/invoke/'.length).split('?')[0]);
        const data = Object.prototype.hasOwnProperty.call(invokeData, cmd) ? invokeData[cmd] : null;
        return Promise.resolve(json({ ok: true, data }));
      }
      return Promise.resolve(json({ ok: true, data: null }));
    };
  })();`;
}

async function measure(page) {
  return page.eval(`(() => {
    const de = document.documentElement;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const overflowX = Math.max(0, de.scrollWidth - vw);
    const all = Array.from(document.querySelectorAll('button, a[href], input, select, textarea, [role="button"]'));
    const small = [];
    for (const e of all) {
      const r = e.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0) continue;
      const s = getComputedStyle(e);
      if (s.visibility === 'hidden' || s.display === 'none' || Number(s.opacity) === 0) continue;
      if (r.bottom < -40 || r.top > vh + 40) continue;
      if (r.width < 44 || r.height < 44) {
        small.push({
          tag: e.tagName.toLowerCase(),
          cls: String(e.className || '').slice(0, 60),
          w: Math.round(r.width), h: Math.round(r.height),
          text: (e.textContent || '').replace(/\\s+/g, ' ').trim().slice(0, 24),
        });
      }
    }
    const tab = document.querySelector('.app-tabbar');
    const tabStyle = tab ? getComputedStyle(tab) : null;
    const tabRect = tab && tabStyle.display !== 'none' && tabStyle.visibility !== 'hidden' ? tab.getBoundingClientRect() : null;
    const fixed = Array.from(document.querySelectorAll('body > *'))
      .filter((e) => { const s = getComputedStyle(e); return s.position === 'fixed' && e.offsetHeight > 0 && s.visibility !== 'hidden'; })
      .map((e) => String(e.className || e.tagName).slice(0, 60));
    return {
      vw, vh, overflowX,
      smallCount: small.length,
      small: small.slice(0, 12),
      tabbar: tabRect ? { height: Math.round(tabRect.height) } : null,
      fixedLayers: fixed,
      bodyClass: document.body.className,
    };
  })()`);
}

async function main() {
  const browser = await launch();
  const report = {
    generated_at: new Date().toISOString(),
    fixture: 'scripts/p3_fixture_books.json',
    chrome: browser.version.Browser,
    note: 'headless: 安全区为 0, 真机 safe-area 需 Android/iOS 设备复核',
    viewports: [],
    blocking: [],
  };
  try {
    const matrix = [
      { name: '390x844', width: 390, height: 844, dpr: 3, mobile: true },
      { name: '375x812', width: 375, height: 812, dpr: 3, mobile: true },
      { name: '844x390', width: 844, height: 390, dpr: 2, mobile: true },
      { name: '768x1024', width: 768, height: 1024, dpr: 2, mobile: true },
      { name: '760x900', width: 760, height: 900, dpr: 1, mobile: false },
      { name: '767x900', width: 767, height: 900, dpr: 1, mobile: false },
      { name: '800x900', width: 800, height: 900, dpr: 1, mobile: false },
      { name: '1024x768', width: 1024, height: 768, dpr: 1, mobile: false },
    ];
    const routes = [
      { route: 'bookshelf', hash: '#/bookshelf', wait: "!!document.querySelector('.bookshelf-view')" },
      { route: 'study', hash: '#/study', wait: "!!document.querySelector('.study-view, .study-page, .study-dashboard')" },
      { route: 'me', hash: '#/me', wait: "!!document.querySelector('.me-view')" },
    ];

    for (const vp of matrix) {
      const page = await browser.page(vp);
      await page.addInitScript(initScript());
      await page.goto(INDEX, "!!document.querySelector('#app') && !!document.querySelector('.app-tabbar')");
      const entry = { viewport: vp.name, size: [vp.width, vp.height], dpr: vp.dpr, routes: [] };
      for (const r of routes) {
        await page.eval(`location.hash = ${JSON.stringify(r.hash)}`);
        let ok = true;
        try {
          await page.waitFor(r.wait, 8000);
        } catch (e) {
          ok = false;
        }
        const m = await measure(page);
        const row = { route: r.route, mounted: ok, ...m };
        if (!ok) report.blocking.push(`${vp.name} ${r.route}: 页面未挂载`);
        if (m.overflowX > 1) report.blocking.push(`${vp.name} ${r.route}: 横向溢出 ${m.overflowX}px`);
        entry.routes.push(row);
        if (vp.name === '390x844') {
          await page.shot(join(OUT, `${r.route}-390x844.png`));
        }
        if (vp.name === '844x390' && r.route === 'bookshelf') {
          await page.shot(join(OUT, 'bookshelf-844x390.png'));
        }
        // 2.1 (M3-3): iPad 断点的证据 —— 左侧 Rail + 680 版心的实际渲染
        if (vp.name === '768x1024') {
          await page.shot(join(OUT, `${r.route}-768x1024.png`));
        }
        if (vp.name === '1024x768') {
          await page.shot(join(OUT, `${r.route}-1024x768.png`));
        }
        if (vp.name === '760x900') {
          await page.shot(join(OUT, `${r.route}-760x900.png`));
        }
      }
      report.viewports.push(entry);
      await page.close();
    }

    // 登录页 (无会话) 390×844: 只量溢出/触控目标, 截图归档
    {
      const page = await browser.page({ width: 390, height: 844, dpr: 3, mobile: true });
      await page.addInitScript(loginInitScript());
      await page.goto(INDEX, "!!document.querySelector('.auth-view, .login-view, #app')");
      const ok = await page.eval("!!document.querySelector('.auth-mode') || !!document.querySelector('.auth-input') || !!document.querySelector('.login-card')");
      const m = await measure(page);
      report.login390 = { mounted: ok, ...m };
      if (m.overflowX > 1) report.blocking.push(`390x844 login: 横向溢出 ${m.overflowX}px`);
      await page.shot(join(OUT, 'login-390x844.png'));
      await page.close();
    }

    // 管理台 390×844 (P3-3b): 书库与标签 / 用户 / 制片密钥 / 热备与迁移
    {
      const page = await browser.page({ width: 390, height: 844, dpr: 3, mobile: true });
      await page.addInitScript(adminInitScript());
      await page.goto(INDEX, "!!document.querySelector('.app-tabbar')");
      await page.eval("location.hash = '#/dashboard'");
      await page.waitFor("!!document.querySelector('.settings-tabs')", 10000);
      report.admin390 = [];
      const tabs = [
        ['books', '书库与标签', ".admin-book-row, .book-empty"],
        ['users', '用户与权限', ".admin-user-row, .settings-form"],
        ['keys', '制片密钥', ".settings-form"],
        ['sync', '热备与迁移', ".connection-panel, .settings-form"],
      ];
      for (const [id, label, waitSel] of tabs) {
        try {
          await page.click('.settings-tab', label);
          await page.waitFor(`!!document.querySelector(${JSON.stringify(waitSel)})`, 8000);
        } catch (_) { /* 分区未渲染也继续量, mounted=false 会记录 */ }
        const m = await measure(page);
        const mounted = await page.eval(`!!document.querySelector(${JSON.stringify(waitSel)})`);
        report.admin390.push({ tab: id, mounted, ...m });
        if (m.overflowX > 1) report.blocking.push(`390x844 admin/${id}: 横向溢出 ${m.overflowX}px`);
        await page.shot(join(OUT, `admin-${id}-390x844.png`));
      }
      await page.close();
    }

    // 阅读器 390×844 基线 (P3-4 布局证据): 打开真实 reader_view, 量根溢出 + 底部工具条
    {
      const page = await browser.page({ width: 390, height: 844, dpr: 3, mobile: true });
      await page.addInitScript(initScript());
      await page.goto(INDEX, "!!document.querySelector('.app-tabbar')");
      await page.eval("location.hash = '#/reader?book=b1'");
      await page.waitFor("!!document.querySelector('.reader-page')", 10000);
      await page.waitFor("document.querySelectorAll('.atomic-block').length > 0", 8000);
      const m = await measure(page);
      const bar = await page.eval("(() => { const b = document.querySelector('.rd-mobile-bar'); if (!b) return null; const r = b.getBoundingClientRect(); return { visible: getComputedStyle(b).display !== 'none', height: Math.round(r.height) }; })()");
      report.reader390 = { ...m, mobileBar: bar };
      if (m.overflowX > 1) report.blocking.push(`390x844 reader: 横向溢出 ${m.overflowX}px`);
      // P2-5a: 真实 IndexedDB 离线下载 → manifest 状态 → 命名空间读取
      const offline = await page.eval(`(async () => {
        const r = await AiduOffline.downloadBook('b1', {});
        const rows = await AiduOffline.stats();
        const status = await AiduOffline.offlineStatus('b1');
        const pack = await AiduOffline.bookpackWithChapters('b1');
        const media = await AiduOffline.hasMedia('b1', 'audio/ch01.opus');
        const uid = AiduOffline.uid();
        return { status: status, bytes: r.bytes, failed: (r.failed || []).length,
          books: rows.map((x) => [x.id, x.status]), chapters: pack ? pack.bookpack.chapters.length : 0,
          media: media, uid: uid };
      })()`);
      report.offline = offline;
      if (offline.status !== 'ready') report.blocking.push(`离线下载状态=${offline.status} (期望 ready)`);
      if (!offline.media) report.blocking.push('离线音频未落库 (hasMedia=false)');
      if (!offline.chapters) report.blocking.push('离线 bookpack 未重组出章节');
      await page.shot(join(OUT, 'reader-390x844.png'));
      await page.close();
    }
    // 浮层生命周期: 阅读器打开再返回, body 下不应残留 .rd-* 浮层
    const page = await browser.page({ width: 390, height: 844, dpr: 3, mobile: true });
    await page.addInitScript(initScript());
    await page.goto(INDEX, "!!document.querySelector('.app-tabbar')");
    await page.eval("location.hash = '#/reader?book=b1'");
    await page.waitFor("!!document.querySelector('.reader-page')", 10000);
    await page.eval("location.hash = '#/bookshelf'");
    await page.waitFor("!!document.querySelector('.bookshelf-view')", 8000);
    const leaked = await page.eval(`Array.from(document.body.children).map((e) => String(e.className || e.tagName)).filter((c) => /rd-|hl-panel|bookmarks-panel|chapter-menu|modal-|settings-overlay/.test(c))`);
    report.overlayLeakAfterReader = leaked;
    await page.close();
  } finally {
    await browser.close();
  }

  const jsonFile = join(OUT, 'p3-mobile-baseline.json');
  writeFileSync(jsonFile, JSON.stringify(report, null, 2));
  const md = [
    '# 390×844 移动端基线 (P3-1)',
    '',
    `- 生成: ${report.generated_at}`,
    `- 浏览器: ${report.chrome}`,
    `- fixture: ${report.fixture}`,
    `- ${report.note}`,
    '',
    '| 视口 | 路由 | 挂载 | 横向溢出 | <44px 触控目标 | 底栏 |',
    '|---|---|---|---|---|---|',
  ];
  report.viewports.forEach((v) => v.routes.forEach((r) => {
    md.push(`| ${v.viewport} | ${r.route} | ${r.mounted ? '✓' : '✗'} | ${r.overflowX}px | ${r.smallCount} | ${r.tabbar ? r.tabbar.height + 'px' : '—'} |`);
  }));
  md.push('', '## 阻断项', '');
  md.push(report.blocking.length ? report.blocking.map((x) => '- ' + x).join('\n') : '- 无');
  md.push('', '## 管理台 390×844', '');
  (report.admin390 || []).forEach((r) => {
    md.push(`- ${r.tab}: ${r.mounted ? '✓' : '✗'} · 溢出 ${r.overflowX}px · <44px ${r.smallCount}`);
  });
  md.push('', '## 登录页 390×844', '');
  if (report.login390) {
    md.push(`- 挂载: ${report.login390.mounted ? '✓' : '✗'}`);
    md.push(`- 横向溢出: ${report.login390.overflowX}px`);
    md.push(`- <44px 触控目标: ${report.login390.smallCount}`);
    md.push('- 截图: `login-390x844.png`');
  }
  md.push('', '## 阅读器 390×844', '');
  if (report.reader390) {
    md.push(`- 横向溢出: ${report.reader390.overflowX}px`);
    md.push(`- <44px 触控目标: ${report.reader390.smallCount}`);
    md.push(`- 底部工具条: ${report.reader390.mobileBar ? (report.reader390.mobileBar.visible ? '可见 ' + report.reader390.mobileBar.height + 'px' : '隐藏') : '未渲染'}`);
    md.push(`- 截图: \`reader-390x844.png\``);
  }
  md.push('', '## 离线下载 (真实 IndexedDB)', '');
  if (report.offline) {
    md.push(`- manifest 状态: ${report.offline.status}`);
    md.push(`- 字节: ${report.offline.bytes} · 失败文件: ${report.offline.failed}`);
    md.push(`- 书架缓存记录: ${JSON.stringify(report.offline.books)}`);
    md.push(`- bookpack 章节重组: ${report.offline.chapters} · 音频落库: ${report.offline.media ? '是' : '否'}`);
    md.push(`- 命名空间 uid: ${report.offline.uid}`);
  }
  md.push('', '## 阅读器返回后 body 浮层残留', '');
  md.push(report.overlayLeakAfterReader && report.overlayLeakAfterReader.length
    ? report.overlayLeakAfterReader.map((x) => '- ' + x).join('\n')
    : '- 无');
  writeFileSync(join(OUT, 'P3_BASELINE.md'), md.join('\n') + '\n');

  console.log('报告:', jsonFile);
  console.log('阻断项:', report.blocking.length);
  report.blocking.forEach((b) => console.log('  -', b));
  process.exit(report.blocking.length ? 1 : 0);
}

main().catch((e) => {
  console.error('P3 基线失败:', e && e.message || e);
  process.exit(1);
});
