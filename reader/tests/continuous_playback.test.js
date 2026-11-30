import { describe, it, expect, beforeAll } from 'vitest';

let C;

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/continuous_playback.js');
  C = globalThis.AiduContinuousPlayback;
});

describe('continuous_playback', () => {
  it('章末接下一章; 最后一章停并给原因', () => {
    const s = C.create({ chapters: 3 });
    expect(s.onChapterEnded(0, 1000)).toEqual({ action: 'next', nextIndex: 1 });
    expect(s.onChapterEnded(2, 1000)).toEqual({ action: 'stop', reason: 'end-of-book' });
  });

  it('关掉连播后章末即停', () => {
    const s = C.create({ chapters: 3, enabled: true });
    s.setEnabled(false);
    expect(s.onChapterEnded(0, 0)).toEqual({ action: 'stop', reason: 'disabled' });
  });

  it('分钟定时到点即停, 且只触发一次', () => {
    const s = C.create({ chapters: 5 });
    s.setSleep(15, 0);
    expect(s.tick(14 * 60000)).toBeNull();
    expect(s.snapshot(14 * 60000).remainingMs).toBe(60000);
    expect(s.tick(15 * 60000)).toEqual({ action: 'stop', reason: 'sleep-timer' });
    expect(s.tick(16 * 60000)).toBeNull();
  });

  it('“本章末”只在章末停, 播到一半不停', () => {
    const s = C.create({ chapters: 5 });
    s.setSleep('chapter-end', 0);
    expect(s.tick(60000)).toBeNull();
    expect(s.onChapterEnded(1, 60000)).toEqual({ action: 'stop', reason: 'sleep-chapter-end' });
    // 停过之后恢复连播语义
    expect(s.onChapterEnded(2, 70000)).toEqual({ action: 'next', nextIndex: 3 });
  });
});
