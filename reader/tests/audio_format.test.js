import { describe, it, expect, beforeAll } from 'vitest';

let A;

beforeAll(async () => {
  await import('../core/audio_format.js');
  A = globalThis.AiduAudioFormat;
});

describe('AiduAudioFormat', () => {
  it('支持 Opus 时零额外开销走书包原文件', () => {
    const p = A.plan('audio/ch_001.opus', { canOggOpus: true, serverAac: true });
    expect(p.kind).toBe('opus');
    expect(p.file).toBe('audio/ch_001.opus');
    expect(p.message).toBe('');
  });

  it('不支持 Opus 且书包自带 AAC → 用 audio_aac 的 m4a', () => {
    const p = A.plan('audio/ch_001.opus', { canOggOpus: false, bundledAac: true, serverAac: true });
    expect(p.kind).toBe('bundled-aac');
    expect(p.file).toBe('audio_aac/ch_001.m4a');
  });

  it('不支持 Opus 且只有服务端转码 → ?fmt=aac', () => {
    const p = A.plan('audio/ch_001.opus', { canOggOpus: false, serverAac: true, pending: true });
    expect(p.kind).toBe('server-aac');
    expect(p.query).toBe('fmt=aac');
    expect(p.message).toContain('转换');
  });

  it('两档都不可用 → 明确提示而不是静默无声', () => {
    const p = A.plan('audio/ch_001.opus', { canOggOpus: false, serverAac: false });
    expect(p.kind).toBe('unsupported');
    expect(p.message).toContain('iOS 18.4');
    expect(p.message).toContain('AAC');
  });

  it('bundledAacFile 只改前缀和扩展名, 不动章节名', () => {
    expect(A.bundledAacFile('audio/ch_000.opus')).toBe('audio_aac/ch_000.m4a');
    expect(A.bundledAacFile('audio/part 1.OPUS')).toBe('audio_aac/part 1.m4a');
    expect(A.bundledAacFile('images/x.png')).toBe('images/x.png');
  });

  it('无 DOM 环境探测按支持处理 (桌面/测试不误伤)', () => {
    expect(A.probeCanOggOpus()).toBe(true);
  });
});
