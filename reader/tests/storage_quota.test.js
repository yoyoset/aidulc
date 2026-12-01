/**
 * storage_quota.test.js —— 离线下载空间闸门 (docs/04 §3.2)
 * 200MB 阈值与"拿不到配额就不拦"的行为都锁住, 避免以后拍脑袋改数字。
 */
import { describe, it, expect, beforeAll } from 'vitest';

let Q;

beforeAll(async () => {
  await import('../core/storage_quota.js');
  Q = globalThis.AiduStorageQuota;
});

const MB = 1024 * 1024;

describe('AiduStorageQuota', () => {
  it('剩余 >= 200MB 放行', () => {
    const r = Q.check(1000 * MB, 700 * MB);
    expect(r.ok).toBe(true);
    expect(r.free).toBe(300 * MB);
  });

  it('剩余 < 200MB 拦截, 文案给出剩余与需要的 MB', () => {
    const r = Q.check(1000 * MB, 850 * MB);
    expect(r.ok).toBe(false);
    expect(r.message).toContain('150 MB');
    expect(r.message).toContain('200 MB');
    expect(r.message).toContain('释放');
  });

  it('没有 usage 时按 0 算, 不把 undefined 当成"没空间"', () => {
    expect(Q.check(500 * MB, undefined).ok).toBe(true);
  });

  it('拿不到配额 (旧浏览器) 时不拦', () => {
    expect(Q.check(undefined, 0).ok).toBe(true);
    expect(Q.check(0, 0).ok).toBe(true);
  });

  it('已用超过配额时剩余按 0 而不是负数', () => {
    const r = Q.check(100 * MB, 500 * MB);
    expect(r.ok).toBe(false);
    expect(r.free).toBe(0);
  });
});
