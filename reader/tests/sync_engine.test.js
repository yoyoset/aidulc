import { describe, it, expect, beforeAll, beforeEach } from 'vitest';

let Engine;

beforeAll(async () => {
  globalThis.window = globalThis;
  try {
    Object.defineProperty(globalThis, 'navigator', {
      value: { onLine: true },
      configurable: true,
      writable: true,
    });
  } catch (_) { /* node 已提供 navigator 时沿用 */ }
  await import('../core/sync_outbox_core.js');
  await import('../services/sync_engine.js');
  Engine = globalThis.AiduSyncEngine;
});

beforeEach(() => {
  globalThis.AiduAuth = {
    isWeb: () => true,
    isLoggedIn: () => true,
    user: () => ({ id: 'u1' }),
    request: async () => ({ ok: true, data: { results: [] } }),
  };
  globalThis.AiduOffline = {
    available: () => true,
    outboxAll: async () => [],
    outboxCount: async () => 0,
    outboxRemove: async () => {},
    outboxAdd: async () => {},
  };
});

describe('sync_engine flush', () => {
  it('只删除 accepted/rejected 的项，retry 留在 Outbox', async () => {
    const removed = [];
    globalThis.AiduOffline.outboxAll = async () => [
      { id: 1, kind: 'vocab', client_id: 'c1', data: { client_id: 'c1' } },
      { id: 2, kind: 'vocab', client_id: 'c2', data: { client_id: 'c2' } },
      { id: 3, kind: 'vocab', client_id: 'c3', data: { client_id: 'c3' } },
    ];
    globalThis.AiduOffline.outboxCount = async () => 1;
    globalThis.AiduOffline.outboxRemove = async (ids) => { removed.push(...ids); };
    globalThis.AiduAuth.request = async () => ({
      ok: true,
      data: {
        results: [
          { client_id: 'c1', status: 'accepted' },
          { client_id: 'c2', status: 'rejected' },
          { client_id: 'c3', status: 'retry' },
        ],
      },
    });

    await Engine.flush();
    expect(removed).toEqual([1, 2]);
  });

  it('enqueue 把 highlight 写进本地镜像', async () => {
    const mirrors = {};
    globalThis.AiduOffline.loadMirror = async (_uid, kind) => mirrors[kind] || [];
    globalThis.AiduOffline.saveMirror = async (_uid, kind, rows) => { mirrors[kind] = rows; };
    await Engine.enqueue({ kind: 'highlight', data: { id: 'h1', updated_at: 10, selected_text: 'x' } });
    expect(mirrors.highlights).toHaveLength(1);
    expect(mirrors.highlights[0].id).toBe('h1');
  });

  it('旧服务端没有 results 时保留整批，不用 HTTP 200 猜成功', async () => {
    const removed = [];
    globalThis.AiduOffline.outboxAll = async () => [
      { id: 1, kind: 'vocab', client_id: 'c1', data: { client_id: 'c1' } },
    ];
    globalThis.AiduOffline.outboxCount = async () => 1;
    globalThis.AiduOffline.outboxRemove = async (ids) => { removed.push(...ids); };
    globalThis.AiduAuth.request = async () => ({ ok: true, data: { applied: { vocab: 1 } } });

    await Engine.flush();
    expect(removed).toEqual([]);
  });

  it('enqueue 附带 user_id 且 outboxAll 按 user_id 隔离', async () => {
    const added = [];
    globalThis.AiduOffline.outboxAdd = async (op) => { added.push(op); };
    globalThis.AiduOffline.outboxAll = async (uid) => added.filter((o) => o.user_id === uid);
    globalThis.AiduOffline.outboxCount = async (uid) => added.filter((o) => o.user_id === uid).length;
    globalThis.AiduOffline.loadMirror = async () => [];
    globalThis.AiduOffline.saveMirror = async () => {};

    await Engine.enqueue({ kind: 'vocab', data: { lemma: 'apple' } });
    expect(added[0].user_id).toBe('u1');

    // 切到 u2 时，outboxAll('u2') 为空，不会推送 u1 数据
    let pushed = 0;
    globalThis.AiduAuth.user = () => ({ id: 'u2' });
    globalThis.AiduAuth.request = async () => { pushed++; return { ok: true, data: { results: [] } }; };
    await Engine.flush();
    expect(pushed).toBe(0);
    Engine.stop();
  });

  it('pull 失败时更新 lastError/online 且 has_more 时循环续拉', async () => {
    const kv = new Map();
    globalThis.AiduOffline.kvGet = async (k) => kv.get(k);
    globalThis.AiduOffline.kvSet = async (k, v) => { kv.set(k, v); };
    globalThis.AiduOffline.loadMirror = async () => [];
    globalThis.AiduOffline.saveMirror = async () => {};

    globalThis.AiduAuth.request = async () => ({ ok: false, status: 0, error: '无法连接服务器' });
    const failRes = await Engine.pull();
    expect(failRes.ok).toBe(false);
    expect(Engine.summary().online).toBe(false);
    expect(Engine.summary().lastError).toBe('无法连接服务器');

    let page = 0;
    globalThis.AiduAuth.request = async () => {
      page++;
      return {
        ok: true,
        data: { vocab: [], highlights: [], reading: [], tombstones: [], has_more: page < 2 },
      };
    };
    const okRes = await Engine.syncNow();
    expect(okRes.ok).toBe(true);
    expect(page).toBe(2);
    expect(Engine.summary().online).toBe(true);
    expect(Engine.summary().lastError).toBe('');
    Engine.stop();
  });

  it('start 的 60s 轮询与 schedule(800) 互不阻塞', async () => {
    let postCalls = 0;
    const ops = [{ id: 1, user_id: 'u1', kind: 'vocab', client_id: 'c1', data: { client_id: 'c1' } }];
    globalThis.AiduOffline.outboxAdd = async () => {};
    globalThis.AiduOffline.outboxAll = async () => ops;
    globalThis.AiduOffline.outboxCount = async () => ops.length;
    globalThis.AiduOffline.kvGet = async () => 0;
    globalThis.AiduOffline.kvSet = async () => {};
    globalThis.AiduOffline.loadMirror = async () => [];
    globalThis.AiduOffline.saveMirror = async () => {};
    globalThis.AiduAuth.request = async (_url, opt) => {
      if (opt && opt.method === 'POST') postCalls++;
      return { ok: true, data: { results: [], vocab: [], highlights: [], reading: [], tombstones: [] } };
    };

    Engine.start();
    await Engine.enqueue({ kind: 'vocab', data: { lemma: 'hi' } });
    await new Promise((r) => setTimeout(r, 900));
    expect(postCalls).toBeGreaterThanOrEqual(2);
    Engine.stop();
  });
});
