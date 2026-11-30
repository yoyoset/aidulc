/**
 * scripts/cdp_client.mjs —— 零依赖 Chrome DevTools Protocol 客户端
 *
 * 为什么自己写: 项目约定不引入 Playwright/Puppeteer (ADR D6), 但 P3 的移动端
 * 验收需要**真实 Chrome 的布局/触控**, 不能靠 jsdom 断言。旧截图脚本各自内联了
 * 一份极简 CDP (ux4/ux5), P0-5 把它们归档后必须先提取这层, 否则每个新脚本都要
 * 再复制一次。
 *
 * 依赖: Node >= 22 (全局 WebSocket)、本机 Chrome/Edge。找不到浏览器必须明确失败。
 *
 * 库用法:
 *   import { launch, newPage } from './cdp_client.mjs';
 *   const browser = await launch();
 *   const page = await browser.page({ width: 390, height: 844, dpr: 3, mobile: true });
 *   await page.goto('http://...'); await page.eval('document.title'); await page.shot('a.png');
 *   await browser.close();
 *
 * CLI 用法:
 *   node scripts/cdp_client.mjs --url http://10.1.1.13:8115 --out shot.png --width 390 --height 844
 */
import { spawn } from 'node:child_process';
import { mkdtempSync, mkdirSync, writeFileSync, rmSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';

const BROWSERS = [
  'C:/Program Files/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
  'C:/Program Files/Microsoft/Edge/Application/msedge.exe',
  '/usr/bin/google-chrome',
  '/usr/bin/chromium',
  '/usr/bin/chromium-browser',
];

export function findBrowser() {
  return BROWSERS.find((p) => existsSync(p)) || null;
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

class Cdp {
  constructor(ws) {
    this.ws = ws;
    this.id = 0;
    this.pending = new Map();
    ws.onmessage = (ev) => {
      const m = JSON.parse(ev.data);
      if (!m.id || !this.pending.has(m.id)) return;
      const { resolve, reject } = this.pending.get(m.id);
      this.pending.delete(m.id);
      if (m.error) reject(new Error(JSON.stringify(m.error)));
      else resolve(m.result);
    };
  }

  static async connect(url) {
    const ws = new WebSocket(url);
    await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
    return new Cdp(ws);
  }

  send(method, params) {
    const id = ++this.id;
    this.ws.send(JSON.stringify({ id, method, params: params || {} }));
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject }));
  }
}

async function httpJson(url) {
  const res = await fetch(url);
  return res.json();
}

export async function launch(opts) {
  const o = opts || {};
  const exe = o.executable || findBrowser();
  if (!exe) {
    throw new Error('找不到 Chrome/Edge。P3 验收必须在真实浏览器上跑, 不能静默跳过。');
  }
  const userDataDir = mkdtempSync(join(tmpdir(), 'aidulc-cdp-'));
  const args = [
    '--headless=new',
    '--remote-debugging-port=0',
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-gpu',
    `--user-data-dir=${userDataDir}`,
    'about:blank',
  ];
  const proc = spawn(exe, args, { stdio: ['ignore', 'ignore', 'pipe'] });
  const wsUrl = await new Promise((resolve, reject) => {
    let buf = '';
    const timer = setTimeout(() => reject(new Error('等待 DevTools 端口超时')), 20000);
    proc.stderr.on('data', (d) => {
      buf += d.toString();
      const m = buf.match(/DevTools listening on (ws:\/\/[^\s]+)/);
      if (m) { clearTimeout(timer); resolve(m[1]); }
    });
    proc.on('exit', (code) => { clearTimeout(timer); reject(new Error('浏览器提前退出: ' + code)); });
  });
  const port = new URL(wsUrl).port;
  const version = await httpJson(`http://127.0.0.1:${port}/json/version`);

  async function page(pageOpts) {
    const p = pageOpts || {};
    const target = await httpJson(`http://127.0.0.1:${port}/json/new?about:blank`).catch(async () => {
      // 新版 Chrome 的 /json/new 需要 PUT
      const res = await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: 'PUT' });
      return res.json();
    });
    const cdp = await Cdp.connect(target.webSocketDebuggerUrl);
    await cdp.send('Page.enable');
    await cdp.send('Runtime.enable');
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width: p.width || 1280,
      height: p.height || 900,
      deviceScaleFactor: p.dpr || 1,
      mobile: !!p.mobile,
    });
    if (p.mobile) await cdp.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
    return new Page(cdp, p);
  }

  return {
    version,
    page,
    async close() {
      try { proc.kill(); } catch (_) { /* 已退出 */ }
      await sleep(200);
      try { rmSync(userDataDir, { recursive: true, force: true }); } catch (_) { /* Windows 占用时留给系统清理 */ }
    },
  };
}

class Page {
  constructor(cdp, opts) {
    this.cdp = cdp;
    this.opts = opts || {};
  }

  async eval(expression) {
    const r = await this.cdp.send('Runtime.evaluate', {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (r.exceptionDetails) {
      throw new Error('eval 异常: ' + JSON.stringify(r.exceptionDetails).slice(0, 400));
    }
    return r.result ? r.result.value : undefined;
  }

  async goto(url, waitExpr) {
    await this.cdp.send('Page.navigate', { url });
    if (waitExpr) await this.waitFor(waitExpr);
  }

  async waitFor(expression, timeoutMs) {
    const t0 = Date.now();
    const limit = timeoutMs || 15000;
    while (Date.now() - t0 < limit) {
      try {
        if (await this.eval(expression)) return;
      } catch (_) { /* 页面可能还没就绪 */ }
      await sleep(150);
    }
    throw new Error('waitFor 超时: ' + expression);
  }

  async addInitScript(source) {
    await this.cdp.send('Page.addScriptToEvaluateOnNewDocument', { source });
  }

  async shot(file) {
    const r = await this.cdp.send('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, Buffer.from(r.data, 'base64'));
    return file;
  }

  async click(selector, text) {
    const sel = JSON.stringify(selector);
    const txt = JSON.stringify(text || '');
    const expr = `(() => {
      const els = Array.from(document.querySelectorAll(${sel}));
      const el = els.find((e) => { const t = (e.textContent || '').trim(); return ${text ? 't.includes(' + txt + ')' : 'true'}; });
      if (!el) return false; el.click(); return true;
    })()`;
    if (!(await this.eval(expr))) throw new Error('click 未找到: ' + selector + ' / ' + (text || ''));
  }

  async close() {
    try { await this.cdp.send('Page.close'); } catch (_) { /* 忽略 */ }
  }
}

/* ------------------------------ CLI ------------------------------ */

async function main() {
  const argv = process.argv.slice(2);
  const arg = (name, fallback) => {
    const i = argv.indexOf('--' + name);
    return i >= 0 && argv[i + 1] ? argv[i + 1] : fallback;
  };
  const url = arg('url', '');
  const out = arg('out', '');
  if (!url || !out) {
    console.error('用法: node scripts/cdp_client.mjs --url <url> --out <png> [--width 390] [--height 844] [--dpr 3] [--mobile]');
    process.exit(2);
  }
  const browser = await launch();
  try {
    const page = await browser.page({
      width: Number(arg('width', 1280)),
      height: Number(arg('height', 900)),
      dpr: Number(arg('dpr', 1)),
      mobile: argv.includes('--mobile'),
    });
    await page.goto(url);
    await sleep(Number(arg('wait', 800)));
    console.log('截图:', await page.shot(out));
  } finally {
    await browser.close();
  }
}

if (import.meta.url === `file://${process.argv[1].replace(/\\/g, '/')}`) {
  main().catch((e) => { console.error(e.message || e); process.exit(1); });
}
