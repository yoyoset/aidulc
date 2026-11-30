import { describe, it, expect, beforeAll } from 'vitest';

let Session;

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/reading_session.js');
  Session = globalThis.AiduReadingSession;
});

describe('reading_session', () => {
  it('按累计时长切增量，每次一个稳定 session_id', () => {
    const s = Session.create('book-a', 1000);
    expect(Session.take(s, 1000)).toBeNull();
    const a = Session.take(s, 1600);
    expect(a.delta_ms).toBe(600);
    expect(a.session_id).toMatch(/^rs-book-a-/);
    const b = Session.take(s, 2000);
    expect(b.delta_ms).toBe(400);
    expect(b.session_id).not.toBe(a.session_id);
    expect(Session.take(s, 2000)).toBeNull();
  });

  it('累计回退不产生负数账单', () => {
    const s = Session.create('book-b', 500);
    expect(Session.take(s, 300)).toBeNull();
  });

  it('reset 用于恢复/切书后重新定基线', () => {
    const s = Session.create('book-c', 0);
    Session.reset(s, 900);
    expect(Session.take(s, 1000).delta_ms).toBe(100);
  });
});
