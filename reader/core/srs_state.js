/**
 * core/srs_state.js —— 与 Rust domain/srs 对齐的纯 SRS 计算（客户端离线评分用）
 *
 * 只做 (entry, grade, now) → updatedEntry；不发网络、不碰 DOM。服务端仍是最终合并者，
 * 客户端产生的 updated_at / reviews 走同一套 LWW + reviews tie-break。
 */
(function (global) {
  'use strict';

  const MIN = 60 * 1000;
  const DAY = 24 * 60 * MIN;
  const EASE_MIN = 1.3;
  const EASE_MAX = 5.0;
  const clamp = (v) => Math.max(EASE_MIN, Math.min(EASE_MAX, v));

  function applyGrade(entry, grade, now) {
    const e = Object.assign({}, entry || {});
    const g = Math.max(1, Math.min(4, Number(grade) || 1));
    const stage = String(e.stage || 'new');
    let ease = Number(e.ease_factor != null ? e.ease_factor : e.easeFactor) || 2.5;
    let interval = Number(e.interval_ms != null ? e.interval_ms : e.intervalMs) || 0;
    let nextStage;
    let nextInterval;
    if (stage === 'new' || stage === 'learning' || stage === 'mastered') {
      if (g === 1) { nextStage = 'learning'; nextInterval = MIN; }
      else if (g === 2) { nextStage = 'learning'; nextInterval = 10 * MIN; }
      else if (g === 3) { nextStage = 'review'; nextInterval = 3 * DAY; }
      else { nextStage = 'review'; nextInterval = 8 * DAY; }
    } else if (stage === 'review') {
      if (g === 1) { ease -= 0.20; nextStage = 'learning'; nextInterval = MIN; }
      else if (g === 2) { ease -= 0.15; nextStage = 'review'; nextInterval = Math.max(10 * MIN, interval) * 12 / 10; }
      else if (g === 3) { nextStage = 'review'; nextInterval = Math.max(DAY, Math.max(10 * MIN, interval) * ease); }
      else { ease += 0.15; nextStage = 'review'; nextInterval = Math.max(10 * MIN, interval) * ease * 1.3; }
    } else {
      nextStage = g <= 2 ? 'learning' : 'review';
      nextInterval = g === 1 ? MIN : g === 2 ? 10 * MIN : g === 3 ? 3 * DAY : 8 * DAY;
    }
    ease = clamp(ease);
    // 输出字段与 VocabEntry serde 一致 (camelCase): 服务端 /api/v1/sync 按这份契约
    // 合并, snake_case 会被当成未知字段忽略。
    const out = Object.assign({}, e, {
      stage: nextStage,
      interval: nextInterval / DAY,
      intervalMs: Math.round(nextInterval),
      easeFactor: ease,
      reviews: (Number(e.reviews) || 0) + 1,
      nextReview: now + Math.round(nextInterval),
      lastReview: now,
      lastGrade: g,
      updatedAt: now,
    });
    return out;
  }

  function human(ms) {
    const n = Number(ms) || 0;
    if (n < 60 * 1000) return Math.round(n / 1000) + ' 秒';
    if (n < 3600 * 1000) return Math.round(n / 60000) + ' 分钟';
    if (n < DAY) return Math.round(n / 3600000) + ' 小时';
    return Math.round(n / DAY) + ' 天';
  }

  function options(entry, now) {
    return [1, 2, 3, 4].map((g) => {
      const o = applyGrade(entry, g, now);
      return { grade: g, nextReview: o.nextReview, human: human(o.intervalMs) };
    });
  }

  global.AiduSrsState = { applyGrade, options, human };
})(typeof window !== 'undefined' ? window : globalThis);
