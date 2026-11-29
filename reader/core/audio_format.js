/**
 * core/audio_format.js —— 朗读音频三档兼容的选择逻辑 (Rev.2 §3.2-3', 2026-11-29)
 *
 * 书包音频是 Ogg Opus; iOS/Safari < 18.4 不支持, 会静默无声。三档:
 *   ① 原生 Opus   —— canPlayType('audio/ogg; codecs=opus') 非空 (Android/桌面/iOS ≥ 18.4)
 *   ② AAC         —— 书包自带 audio_aac/ 优先, 否则请求服务端转码 (?fmt=aac)
 *   ③ 显式提示    —— 两者都不可用时说明原因与出路, 绝不静默无声
 *
 * 零 DOM 依赖: `canPlayOggOpus` 接受注入的 canPlayType 结果, 测试不碰真实 Audio。
 */
(function (global) {
  'use strict';

  /** 浏览器能力探测 (真实环境); 无 document 时按"支持"处理, 不误伤桌面/测试。 */
  function probeCanOggOpus() {
    try {
      if (typeof document === 'undefined' || !document.createElement) return true;
      const a = document.createElement('audio');
      return !!(a && a.canPlayType && a.canPlayType('audio/ogg; codecs=opus'));
    } catch (_) {
      return true;
    }
  }

  /** `audio/ch_001.opus` → `audio_aac/ch_001.m4a` (备料端直出 AAC 的约定路径) */
  function bundledAacFile(file) {
    return String(file || '')
      .replace(/^audio\//, 'audio_aac/')
      .replace(/\.opus$/i, '.m4a');
  }

  /**
   * @param {string} file 书包内 opus 路径
   * @param {object} opts { canOggOpus, bundledAac, serverAac, pending }
   * @returns {{kind:'opus'|'bundled-aac'|'server-aac'|'unsupported', file:string, query?:string, message:string}}
   */
  function plan(file, opts) {
    const o = opts || {};
    if (o.canOggOpus !== false) {
      return { kind: 'opus', file, message: '' };
    }
    if (o.bundledAac) {
      return { kind: 'bundled-aac', file: bundledAacFile(file), message: '' };
    }
    if (o.serverAac) {
      return {
        kind: 'server-aac',
        file,
        query: 'fmt=aac',
        message: o.pending ? '朗读正在转换成这台手机能播放的格式, 约几秒后自动开始' : '',
      };
    }
    return {
      kind: 'unsupported',
      file,
      message: '这台设备的浏览器不支持本书的朗读格式 (Ogg Opus)。可以升级到 iOS 18.4+ 再试, 或让管理员在服务器上打开 AAC 转码。',
    };
  }

  global.AiduAudioFormat = { probeCanOggOpus, bundledAacFile, plan };
})(typeof window !== 'undefined' ? window : globalThis);
