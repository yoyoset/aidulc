import { describe, it, expect, beforeAll } from 'vitest';

let T;

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/word_event_tracker.js');
  T = globalThis.AiduWordTracker;
});

/** 可控时钟: 每次 set 后 track 都读同一个值, 避免真实时间漂移导致断言不稳 */
function makeClock(start) {
  let t = start;
  return {
    now: () => t,
    set: (v) => { t = v; },
    advance: (ms) => { t += ms; },
  };
}

const click = (extra) => Object.assign({
  lang: 'en',
  lemma: 'wander',
  event_type: 'lookup',
  surface_form: 'wandered',
  context_sentence: 'He wandered the streets.',
  book_key: 'bk_demo',
  chapter: 3,
  day: 20261201,
}, extra || {});

describe('AiduWordTracker.createTracker · 10 秒防抖 (docs/03 §3.2 必测)', () => {
  it('10s 内连点 5 次只生成 1 条事件', () => {
    const clock = makeClock(1796083200000);
    const emitted = [];
    const tr = T.createTracker({ now: clock.now, emit: (e) => emitted.push(e) });

    let accepted = 0;
    for (let i = 0; i < 5; i++) {
      if (tr.track(click())) accepted += 1;
      clock.advance(1500); // 0ms, 1.5s, 3s, 4.5s, 6s —— 都在 10s 窗内
    }

    expect(accepted).toBe(1);
    expect(tr.pending()).toHaveLength(1);
    expect(emitted).toHaveLength(1);
    expect(emitted[0].event_id).toBeTruthy();
    expect(emitted[0].created_at).toBe(1796083200000);
  });

  it('10s 边界后再次点击生成第 2 条; 队列被取走后防抖仍然有效', () => {
    const clock = makeClock(1796083200000);
    const tr = T.createTracker({ now: clock.now });

    expect(tr.track(click())).toBe(true);
    clock.advance(9999);
    expect(tr.track(click())).toBe(false); // 差 1ms
    clock.advance(1);
    expect(tr.track(click())).toBe(true); // 正好 10000ms, 边界放行

    expect(tr.pending()).toHaveLength(2);
    const drained = tr.flush();
    expect(drained).toHaveLength(2);
    expect(tr.pending()).toHaveLength(0);

    // 队列空了不等于"可以重新记录": 判据是时间戳, 不是队列长度
    clock.advance(500);
    expect(tr.track(click())).toBe(false);
    clock.advance(9600);
    expect(tr.track(click())).toBe(true);
  });

  it('不同词 / 不同 event_type / 不同语种互不抑制', () => {
    const clock = makeClock(1796083200000);
    const tr = T.createTracker({ now: clock.now });

    expect(tr.track(click({ lemma: 'wander' }))).toBe(true);
    expect(tr.track(click({ lemma: 'drift' }))).toBe(true);          // 换词
    expect(tr.track(click({ lemma: 'wander', event_type: 'audio_play' }))).toBe(true); // 换事件类型
    expect(tr.track(click({ lemma: 'wander', lang: 'fr' }))).toBe(true);              // 换语种

    expect(tr.pending()).toHaveLength(4);
    // 大小写归一: WANDER 与 wander 是同一个词, 仍被防抖
    expect(tr.track(click({ lemma: 'WANDER' }))).toBe(false);
  });

  it('时间回拨后仍能记录 (不会被永久阻塞)', () => {
    const clock = makeClock(1796083200000);
    const tr = T.createTracker({ now: clock.now });

    expect(tr.track(click())).toBe(true);
    clock.set(1796083200000 - 3600000); // NTP 把时钟拉回 1 小时
    expect(tr.track(click())).toBe(true);
    expect(tr.pending()).toHaveLength(2);

    // 回拨后的时间成为新窗口基准, 之后 10s 内依旧防抖
    clock.advance(1000);
    expect(tr.track(click())).toBe(false);
  });

  it('事件字段与 POST /api/v1/word-events 的 events[] 对齐, 空 lemma 不入队', () => {
    const clock = makeClock(1796083200000);
    const tr = T.createTracker({ now: clock.now });

    expect(tr.track(click())).toBe(true);
    expect(tr.track(click({ lemma: '' }))).toBe(false);
    expect(tr.track(click({ lemma: '   ' }))).toBe(false);

    const [ev] = tr.pending();
    expect(ev).toEqual({
      event_id: expect.any(String),
      lang: 'en',
      lemma: 'wander',
      event_type: 'lookup',
      surface_form: 'wandered',
      context_sentence: 'He wandered the streets.',
      book_key: 'bk_demo',
      chapter: 3,
      day: 20261201,
      created_at: 1796083200000,
    });
  });

  it('idFactory 可注入, 默认 id 同毫秒内不重复', () => {
    const clock = makeClock(1796083200000);
    const custom = T.createTracker({
      now: clock.now,
      idFactory: (ev, at) => ev.event_type + ':' + at,
    });
    custom.track(click());
    expect(custom.pending()[0].event_id).toBe('lookup:1796083200000');

    // 同一毫秒内两个不同 key → 两条事件, id 必须不同 (服务端 event_id 是主键)
    const same = T.createTracker({ now: clock.now });
    same.track(click({ lemma: 'a' }));
    same.track(click({ lemma: 'b' }));
    const ids = same.pending().map((e) => e.event_id);
    expect(new Set(ids).size).toBe(2);
  });

  it('emit 抛错不影响入队与返回值', () => {
    const clock = makeClock(1796083200000);
    const tr = T.createTracker({
      now: clock.now,
      emit: () => { throw new Error('outbox 挂了'); },
    });
    expect(tr.track(click())).toBe(true);
    expect(tr.pending()).toHaveLength(1);
  });

  it('resetTracker 返回全新实例, 防抖窗口不跨实例残留', () => {
    const clock = makeClock(1796083200000);
    const first = T.resetTracker({ now: clock.now, debounceMs: 60000 });
    expect(first.track(click())).toBe(true);
    const second = T.resetTracker({ now: clock.now });
    expect(second).not.toBe(first);
    expect(second.track(click())).toBe(true);
  });
});
