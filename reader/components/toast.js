/**
 * components/toast.js —— 轻提示 (苹果级: 成功/失败/信息, 自动消失, 可堆叠)
 * 用法: AiduToast.show('已保存', 'success' | 'error' | 'info')
 */
(function (global) {
  'use strict';

  let container = null;

  function ensureContainer() {
    if (!container) {
      container = document.createElement('div');
      container.className = 'toast-container';
      // docs/06: toast 的唯一挂载点；老页面没有这个节点时回退 body（不静默丢提示）
      const root = document.getElementById('toast-root') || document.body;
      root.appendChild(container);
    }
    return container;
  }

  function show(message, type) {
    const c = ensureContainer();
    const kind = type || 'info';
    const el = document.createElement('div');
    el.className = 'toast toast-' + kind;
    el.setAttribute('role', kind === 'error' ? 'alert' : 'status');
    el.setAttribute('aria-live', kind === 'error' ? 'assertive' : 'polite');
    el.textContent = message;
    c.appendChild(el);
    // 动画: 进入
    requestAnimationFrame(() => el.classList.add('toast-in'));
    const duration = kind === 'error' ? 5000 : 2500;
    let timer = null;
    const hide = () => {
      el.classList.remove('toast-in');
      el.classList.add('toast-out');
      setTimeout(() => el.remove(), 250);
    };
    const arm = () => { timer = setTimeout(hide, duration); };
    el.addEventListener('mouseenter', () => { if (timer) { clearTimeout(timer); timer = null; } });
    el.addEventListener('mouseleave', () => { if (!timer) arm(); });
    arm();
  }

  /**
   * 带一个动作按钮的轻提示 (docs/04 §4 跨设备续听: "已同步至最新进度 · 撤销")。
   * 与 show() 共用容器; 动作点一次即消失, 不自动触发任何副作用。
   */
  function showAction(message, actionLabel, onAction, opts) {
    const c = ensureContainer();
    const el = document.createElement('div');
    el.className = 'toast toast-info toast-action';
    el.textContent = message;
    const btn = document.createElement('button');
    btn.className = 'btn-small toast-action-btn';
    btn.textContent = actionLabel || '撤销';
    let done = false;
    const dismiss = () => {
      if (done) return;
      done = true;
      el.classList.remove('toast-in');
      el.classList.add('toast-out');
      setTimeout(() => el.remove(), 250);
    };
    btn.onclick = () => {
      if (done) return;
      try { if (onAction) onAction(); } catch (_) { /* 动作失败不吞提示 */ }
      dismiss();
    };
    el.appendChild(btn);
    c.appendChild(el);
    requestAnimationFrame(() => el.classList.add('toast-in'));
    setTimeout(dismiss, (opts && opts.timeoutMs) || 6000);
  }

  global.AiduToast = { show, showAction };
})(window);
