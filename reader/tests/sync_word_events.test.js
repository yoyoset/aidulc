import { describe, it, expect, beforeAll } from 'vitest';

let Core;

const DAY = 86400000;
const now = 1790000000000;

function ev(id, lemma, kind, at, extra) {
  return Object.assign(
    { event_id: id, lang: 'en', lemma, event_type: kind, surface_form: lemma, created_at: at },
    extra || {}
  );
}

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/sync_outbox_core.js');
  Core = globalThis.AiduSyncOutboxCore;
});

describe('sync 词事件 (word_events)', () => {
  it('10s 内同词同类型只留 1 条, 超过 10s 或换词/换类型才另算', () => {
    const rows = [
      ev('e1', 'bank', 'lookup', 1000),
      ev('e2', 'bank', 'lookup', 5000), // 4s 后连点 → 丢
      ev('e3', 'bank', 'lookup', 9000), // 与 e1 差 8s, 但 e2 已丢, 以最后保留的 e1 算 → 仍丢
      ev('e4', 'bank', 'lookup', 11500), // 距 e1 10.5s → 保留
      ev('e5', 'Bank', 'lookup', 12000), // 大小写归一后同词, 距 e4 < 10s → 丢
      ev('e6', 'bank', 'audio_play', 12100), // 类型不同 → 保留
      ev('e7', 'shore', 'lookup', 12200), // 词不同 → 保留
    ];
    const kept = Core.coalesceEvents(rows, Core.CLICK_DEDUPE_MS).map((e) => e.event_id);
    expect(kept).toEqual(['e1', 'e4', 'e6', 'e7']);
  });

  it('results 混合状态: accepted/duplicate 出队, word_event 的 rejected 留在队列', () => {
    const results = [
      { client_id: 'a', status: 'accepted' },
      { client_id: 'b', status: 'duplicate' },
      { client_id: 'c', status: 'rejected', code: 'BAD_ITEM' },
      { client_id: 'd', status: 'retry' },
      { client_id: 'v', status: 'rejected', code: 'STALE_OR_TOMBSTONE' },
    ];
    const kinds = { a: 'word_event', b: 'word_event', c: 'word_event', d: 'word_event', v: 'vocab' };
    const settled = Core.settledIds(results, (id) => kinds[id]);
    expect(settled).toEqual(['a', 'b', 'v']);
    // 不传 kindOf 时保持旧语义: 拒绝即定局 (生词/笔记就是靠这个防死循环)
    expect(Core.settledIds(results)).toEqual(['a', 'b', 'c', 'v']);
    expect(Core.countStatus(results, 'rejected')).toBe(2);
  });

  it('30 天窗口: 拉取下限被夹到窗口起点, 窗口外的事件被过滤, 游标不倒退', () => {
    const floor = now - Core.EVENT_WINDOW_MS;
    expect(Core.eventsSince(0, now)).toBe(floor);
    expect(Core.eventsSince(now - 1000, now)).toBe(now - 1000);
    // 陈旧游标 (61 天前) 也不能把历史带出来
    expect(Core.eventsSince(now - 61 * DAY, now)).toBe(floor);

    const rows = [ev('old', 'bank', 'lookup', now - 61 * DAY), ev('new', 'bank', 'lookup', now - 2 * DAY)];
    expect(Core.filterEventsWindow(rows, Core.eventsSince(0, now)).map((e) => e.event_id)).toEqual(['new']);

    // 服务端返回的 events 游标推进; 但它永远不低于窗口下限
    expect(Core.nextEventsCursor(0, { entity_cursors: { events: now - DAY } }, now)).toBe(now - DAY);
    expect(Core.nextEventsCursor(0, { entity_cursors: { events: now } }, now)).toBe(now);
    expect(Core.nextEventsCursor(now - 40 * DAY, { entity_cursors: {} }, now)).toBe(floor);
    expect(Core.nextEventsCursor(123, { has_more: true }, now)).toBe(123);
  });

  it('outbox 把 word_event 组装进 word_events 字段 (event_id 与 client_id 都在)', () => {
    const body = Core.groupOps([
      { kind: 'word_event', client_id: 'c1', data: { event_id: 'e1', lemma: 'bank' } },
      { kind: 'vocab', data: { lemma: 'bank' } },
    ]);
    expect(body.word_events).toHaveLength(1);
    expect(body.word_events[0].event_id).toBe('e1');
    expect(body.word_events[0].client_id).toBe('c1');
    expect(body.vocab).toHaveLength(1);
  });

  it('mergeEvents 按 event_id 幂等, 重复拉同一页不长出第二份', () => {
    const first = Core.mergeEvents([], [ev('e1', 'bank', 'lookup', 1), ev('e2', 'run', 'lookup', 2)]);
    expect(first).toHaveLength(2);
    const again = Core.mergeEvents(first, [ev('e1', 'bank', 'lookup', 1)]);
    expect(again).toHaveLength(2);
    const updated = Core.mergeEvents(first, [ev('e2', 'run', 'lookup', 9, { context_sentence: 'x' })]);
    expect(updated.find((e) => e.event_id === 'e2').context_sentence).toBe('x');
  });
});
