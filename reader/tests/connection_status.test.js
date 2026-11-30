import { describe, it, expect, beforeAll } from 'vitest';

let Status;

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/connection_status.js');
  Status = globalThis.AiduConnectionStatus;
});

describe('connection_status', () => {
  it('离线优先于 pending', () => {
    expect(Status.describe({ online: false, pending: 3, lastError: '离线' }).state).toBe('offline');
  });
  it('错误显示 failed', () => {
    expect(Status.describe({ online: true, lastError: '回传失败' }).state).toBe('failed');
  });
  it('pending 与已同步', () => {
    expect(Status.describe({ online: true, pending: 2, lastSync: 1 }).state).toBe('pending');
    expect(Status.describe({ online: true, pending: 0, lastSync: 1 }).state).toBe('synced');
  });
  it('未同步过是 unconfigured', () => {
    expect(Status.describe({ online: true, pending: 0, lastSync: 0 }).state).toBe('unconfigured');
  });
});
