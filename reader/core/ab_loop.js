/**
 * core/ab_loop.js —— 跟读 A-B 区间循环纯逻辑状态机 (零 DOM 依赖, H-11)
 */
(function (global) {
  'use strict';

  function create() {
    return { a: null, b: null, active: false };
  }

  function setA(state, index) {
    const idx = Math.max(0, Number(index) || 0);
    const nextB = (state.b != null && state.b >= idx) ? state.b : null;
    return { a: idx, b: nextB, active: nextB != null };
  }

  function setB(state, index) {
    const idx = Math.max(0, Number(index) || 0);
    const a = state.a != null ? state.a : 0;
    if (idx < a) return { a: idx, b: a, active: true };
    return { a, b: idx, active: true };
  }

  function clear() {
    return create();
  }

  function nextTarget(state, finishedIndex) {
    if (!state || !state.active || state.a == null || state.b == null) return null;
    if (finishedIndex >= state.b || finishedIndex < state.a) return state.a;
    return null;
  }

  function label(state) {
    if (!state || state.a == null) return 'A-B';
    if (state.b == null) return `A:${state.a + 1}…`;
    return `A-B:${state.a + 1}-${state.b + 1}`;
  }

  global.AiduAbLoop = { create, setA, setB, clear, nextTarget, label };
})(window);
