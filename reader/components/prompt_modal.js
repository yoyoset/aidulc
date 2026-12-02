/**
 * components/prompt_modal.js —— 用 AiduModal 替代 window.prompt (P3-3b)
 *
 * 原生 prompt 在手机上样式不可控、会被 WebView 拦截, 也无法校验长度/给出错误。
 * 这里只做一件事: 打开带输入框的确认框, resolve 输入值或 null。
 */
(function (global) {
  'use strict';

  function ask(opts) {
    const o = opts || {};
    return new Promise((resolve) => {
      const wrap = document.createElement('label');
      wrap.className = 'prompt-modal-field';
      const input = document.createElement('input');
      input.type = o.password ? 'password' : 'text';
      input.className = 'prep-input';
      input.placeholder = o.placeholder || '';
      input.value = o.value || '';
      input.autocomplete = 'off';
      wrap.appendChild(input);

      const err = document.createElement('div');
      err.className = 'settings-hint prompt-modal-error';
      err.style.display = 'none';

      const body = document.createElement('div');
      body.append(wrap, err);

      let done = false;
      const finish = (v) => { if (!done) { done = true; resolve(v); } };

      const m = global.AiduModal.confirm({
        title: o.title || '',
        message: o.message || '',
        body,
        confirmText: o.confirmText || '确定',
        cancelText: o.cancelText || '取消',
        onCancel: () => finish(null),
        onAfterClose: () => finish(null),
        onConfirm: () => {
          const v = input.value.trim();
          if (o.required !== false && !v) {
            err.textContent = '不能为空';
            err.style.display = '';
            input.focus();
            return false; // 不关闭, 让用户继续改
          }
          if (o.minLength && v.length < o.minLength) {
            err.textContent = '至少 ' + o.minLength + ' 位';
            err.style.display = '';
            input.focus();
            return false;
          }
          finish(v);
        },
      });
      // Esc/遮罩关闭不会走 onCancel 的场景兜底: 关闭后若未 resolve 视为取消。
      const close = m.close;
      m.close = () => { close(); finish(null); };
      setTimeout(() => { try { input.focus(); input.select(); } catch (_) { /* 忽略 */ } }, 0);
    });
  }

  global.AiduPromptModal = { ask };
})(typeof window !== 'undefined' ? window : globalThis);
