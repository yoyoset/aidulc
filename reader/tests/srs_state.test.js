import { describe, it, expect, beforeAll } from 'vitest';

let S;

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/srs_state.js');
  S = globalThis.AiduSrsState;
});

const entry = (stage = 'new') => ({
  word: 'bank', lemma: 'bank', stage, intervalMs: 0, easeFactor: 2.5,
  reviews: 0, nextReview: 0, updatedAt: 0,
});

describe('srs_state', () => {
  it('新词四档与 Rust 常量一致', () => {
    expect(S.applyGrade(entry(), 1, 1000).intervalMs).toBe(60_000);
    expect(S.applyGrade(entry(), 2, 1000).intervalMs).toBe(600_000);
    expect(S.applyGrade(entry(), 3, 1000).intervalMs).toBe(3 * 86400000);
    expect(S.applyGrade(entry(), 4, 1000).intervalMs).toBe(8 * 86400000);
  });
  it('输出字段与服务端 VocabEntry 契约一致 (camelCase)', () => {
    const out = S.applyGrade(entry('review'), 3, 5000);
    expect(out.updatedAt).toBe(5000);
    expect(out.nextReview).toBeGreaterThan(5000);
    expect(out.interval).toBeGreaterThan(0);
    expect(out.interval_ms).toBeUndefined();
    expect(out.ease_factor).toBeUndefined();
  });
  it('复习评分更新 reviews 并夹住 ease', () => {
    const e = Object.assign(entry('review'), { intervalMs: 86400000, easeFactor: 1.35 });
    const out = S.applyGrade(e, 1, 5000);
    expect(out.stage).toBe('learning');
    expect(out.reviews).toBe(1);
    expect(out.easeFactor).toBeGreaterThanOrEqual(1.3);
  });
  it('四档预览与 applyGrade 一致', () => {
    const opts = S.options(entry('review'), 1000);
    expect(opts).toHaveLength(4);
    expect(opts[0].nextReview).toBe(S.applyGrade(entry('review'), 1, 1000).nextReview);
  });
});
