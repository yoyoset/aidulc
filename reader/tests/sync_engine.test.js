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
});
