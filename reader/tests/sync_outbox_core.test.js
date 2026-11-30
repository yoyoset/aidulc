import { describe, it, expect, beforeAll } from 'vitest';

let Core;

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/sync_outbox_core.js');
  Core = globalThis.AiduSyncOutboxCore;
});

describe('sync_outbox_core', () => {
  it('groupOps 把 Outbox 拆成 /api/v1/sync 的六个字段', () => {
    const body = Core.groupOps([
      { kind: 'reading', data: { book_key: 'b' } },
      { kind: 'reading_session', data: { session_id: 's1' } },
      { kind: 'vocab', data: { lemma: 'bank' } },
      { kind: 'vocab_delete', data: { lang: 'en', lemma: 'old' } },
      { kind: 'highlight', data: { id: 'h1' } },
      { kind: 'highlight_delete', data: { id: 'h2' } },
      { kind: 'unknown', data: {} },
    ]);
    expect(body.reading).toHaveLength(1);
    expect(body.reading_sessions).toHaveLength(1);
    expect(body.vocab).toHaveLength(1);
    expect(body.vocab_deletes).toHaveLength(1);
    expect(body.highlights).toHaveLength(1);
    expect(body.highlight_deletes).toHaveLength(1);
  });

  it('groupOps 把 Outbox 的 client_id 带进请求项, settledIds 只清 accepted/rejected', () => {
    const body = Core.groupOps([
      { kind: 'vocab', client_id: 'c1', data: { lemma: 'bank' } },
      { kind: 'highlight', client_id: 'c2', data: { id: 'h1' } },
    ]);
    expect(body.vocab[0].client_id).toBe('c1');
    expect(body.highlights[0].client_id).toBe('c2');
    expect(Core.settledIds([
      { client_id: 'c1', status: 'accepted' },
      { client_id: 'c2', status: 'rejected' },
      { client_id: 'c3', status: 'retry' },
    ])).toEqual(['c1', 'c2']);
  });

  it('cursorFrom 兼容旧的单个数字 cursor', () => {
    expect(Core.cursorFrom(123)).toEqual({ reading: 123, vocab: 123, highlights: 123, tombstones: 123 });
    expect(Core.cursorFrom({ reading: 5, vocab: 6 })).toEqual({ reading: 5, vocab: 6, highlights: 0, tombstones: 0 });
  });

  it('nextCursor 按实体推进, 旧服务端 has_more 时不推进', () => {
    const current = { reading: 10, vocab: 10, highlights: 10, tombstones: 10 };
    const next = Core.nextCursor(current, {
      entity_cursors: { reading: 20, vocab: 30, highlights: 10, tombstones: 10 },
      has_more: true,
    });
    expect(next).toEqual({ reading: 20, vocab: 30, highlights: 10, tombstones: 10 });
    const old = Core.nextCursor(current, { has_more: true, server_time: 99 });
    expect(old).toEqual(current);
    const done = Core.nextCursor(current, { has_more: false, next_since: 99 });
    expect(done).toEqual({ reading: 99, vocab: 99, highlights: 99, tombstones: 99 });
  });

  it('mergeById 按 updated_at 新者胜, 旧数据不覆盖新数据', () => {
    const local = [{ id: 'h1', updated_at: 200, selected_text: 'new' }];
    const incoming = [
      { id: 'h1', updated_at: 100, selected_text: 'old' },
      { id: 'h2', updated_at: 50, selected_text: 'other' },
    ];
    const out = Core.mergeById(local, incoming, (x) => x.id);
    expect(out).toHaveLength(2);
    expect(out.find((x) => x.id === 'h1').selected_text).toBe('new');
  });

  it('mergeById 支持 camelCase updatedAt (生词 payload 的契约)', () => {
    const out = Core.mergeById(
      [{ word: 'bank', updatedAt: 10 }],
      [{ word: 'bank', updatedAt: 20, meaning: '新释义' }],
      (v) => v.word
    );
    expect(out[0].meaning).toBe('新释义');
  });

  it('applyTombstones 按语种+lemma 剔除已删生词, 不误伤其它语种', () => {
    const rows = [
      { lang: 'en', lemma: 'chat', word: 'chat' },
      { lang: 'fr', lemma: 'chat', word: 'chat' },
    ];
    const tombstones = [{ entity_type: 'vocab', entity_key: 'en:chat' }];
    const out = Core.applyTombstones(rows, tombstones, 'vocab');
    expect(out).toHaveLength(1);
    expect(out[0].lang).toBe('fr');
  });

  it('applyTombstones 按 id 剔除笔记', () => {
    const rows = [{ id: 'h1' }, { id: 'h2' }];
    const out = Core.applyTombstones(rows, [{ entity_type: 'highlight', entity_key: 'h1' }], 'highlight');
    expect(out.map((r) => r.id)).toEqual(['h2']);
  });

  it('没有墓碑时返回副本, 不改入参', () => {
    const rows = [{ id: 'a' }];
    const out = Core.applyTombstones(rows, [], 'highlight');
    expect(out).not.toBe(rows);
    expect(out).toEqual(rows);
  });
});
