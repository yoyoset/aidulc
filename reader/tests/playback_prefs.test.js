import { describe, it, expect, beforeAll } from 'vitest';

let P;

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/playback_prefs.js');
  P = globalThis.AiduPlaybackPrefs;
});

describe('playback_prefs', () => {
  it('空存储返回默认值', () => {
    const s = P.memoryStorage();
    expect(P.read(s)).toEqual({ autoNext: true, sleepMinutes: 30, lastSleep: 'off' });
  });
  it('写回后能读回并保留其它键', () => {
    const s = P.memoryStorage();
    P.write({ autoNext: false }, s);
    P.write({ sleepMinutes: 45 }, s);
    expect(P.read(s).autoNext).toBe(false);
    expect(P.read(s).sleepMinutes).toBe(45);
  });
  it('损坏的 JSON 不影响启动', () => {
    const s = P.memoryStorage();
    s.setItem(P.KEY, '{oops');
    expect(P.read(s).autoNext).toBe(true);
  });
});
