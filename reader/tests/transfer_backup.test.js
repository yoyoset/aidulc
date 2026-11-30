import { describe, it, expect, beforeAll } from 'vitest';

let Backup;

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/transfer_backup.js');
  Backup = globalThis.AiduTransferBackup;
});

describe('transfer_backup.summarize', () => {
  it('检测单账户备份', () => {
    const s = Backup.summarize({
      data: {
        highlights: { highlights_b1: [{ user_id: 'u1' }, { user_id: 'u1' }] },
        reading_state: { reading_state_b1: { chapter: 1 } },
      },
    });
    expect(s.highlights).toBe(2);
    expect(s.users).toEqual(['u1']);
    expect(s.mixed).toBe(false);
    expect(s.reading).toBe(1);
  });

  it('检测旧混合包的多账户摘录', () => {
    const s = Backup.summarize({
      data: {
        highlights: {
          highlights_b1: [{ user_id: 'u1' }, { user_id: 'u2' }],
          highlights_b2: [{ user_id: 'u2' }],
        },
      },
    });
    expect(s.highlights).toBe(3);
    expect(s.users).toEqual(['u1', 'u2']);
    expect(s.mixed).toBe(true);
    expect(s.hasUserField).toBe(true);
  });

  it('旧包没有 user_id 时不冒充已识别', () => {
    const s = Backup.summarize({
      data: { highlights: { highlights_b1: [{ id: 'h1' }] } },
    });
    expect(s.highlights).toBe(1);
    expect(s.users).toEqual([]);
    expect(s.hasUserField).toBe(false);
    expect(s.mixed).toBe(false);
  });
});
