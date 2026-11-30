/**
 * core/continuous_playback.js —— 连续播放与睡眠定时的纯状态机 (P1-1 / P1-2)
 *
 * 零 DOM、零 I/O: 只回答"这一章播完了该怎么办", 由阅读器执行动作。
 * 独立于 player.js 的原因: 章末行为要能单测 (跨章/最后一章/定时到点/关掉连播),
 * 而 player 依赖 <audio>。
 *
 * 语义 (与设计一致):
 *  - 默认连播: 章末自动接下一章; 最后一章停下并给出明确原因。
 *  - 睡眠定时两种: 分钟数 (到点即停, 播到句中也停) / "本章末" (播完这一章才停)。
 *  - 定时到点只停一次, 之后回到 off, 不会因为继续点播放又立刻停。
 */
(function (global) {
  'use strict';

  function create(opts) {
    const o = opts || {};
    const total = Math.max(1, Number(o.chapters) || 1);
    let enabled = o.enabled !== false;
    let sleep = { mode: 'off', endsAt: 0, value: 0 };

    function snapshot(now) {
      return {
        enabled: enabled,
        sleepMode: sleep.mode,
        sleepValue: sleep.value,
        sleepEndsAt: sleep.endsAt,
        remainingMs: sleep.mode === 'minutes' ? Math.max(0, sleep.endsAt - (now != null ? now : Date.now())) : 0,
      };
    }

    return {
      isEnabled() { return enabled; },
      setEnabled(v) { enabled = !!v; return enabled; },
      snapshot: snapshot,
      /** minutes: >0 数字; 或 'chapter-end'; 或 0/'off' 取消 */
      setSleep(value, now) {
        if (value === 'chapter-end') sleep = { mode: 'chapter-end', endsAt: 0, value: 'chapter-end' };
        else if (Number(value) > 0) sleep = { mode: 'minutes', endsAt: (now != null ? now : Date.now()) + Number(value) * 60000, value: Number(value) };
        else sleep = { mode: 'off', endsAt: 0, value: 0 };
        return snapshot(now);
      },
      cancelSleep() { sleep = { mode: 'off', endsAt: 0, value: 0 }; },
      /** 章末: 返回 {action:'next', nextIndex} 或 {action:'stop', reason} */
      onChapterEnded(index, now) {
        const t = now != null ? now : Date.now();
        if (sleep.mode === 'chapter-end') {
          sleep = { mode: 'off', endsAt: 0, value: 0 };
          return { action: 'stop', reason: 'sleep-chapter-end' };
        }
        if (sleep.mode === 'minutes' && t >= sleep.endsAt) {
          sleep = { mode: 'off', endsAt: 0, value: 0 };
          return { action: 'stop', reason: 'sleep-timer' };
        }
        if (!enabled) return { action: 'stop', reason: 'disabled' };
        if (index + 1 >= total) return { action: 'stop', reason: 'end-of-book' };
        return { action: 'next', nextIndex: index + 1 };
      },
      /** 播放中定期调用; 到点返回 {action:'stop', reason:'sleep-timer'}, 否则 null */
      tick(now) {
        const t = now != null ? now : Date.now();
        if (sleep.mode === 'minutes' && t >= sleep.endsAt) {
          sleep = { mode: 'off', endsAt: 0, value: 0 };
          return { action: 'stop', reason: 'sleep-timer' };
        }
        return null;
      },
    };
  }

  global.AiduContinuousPlayback = { create };
})(typeof window !== 'undefined' ? window : globalThis);
