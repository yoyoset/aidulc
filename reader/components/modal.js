/**
 * components/modal.js —— 模态弹窗 (苹果级: 遮罩/Esc 关闭/焦点陷阱/标题+内容+操作)
 * 用法:
 *   const m = AiduModal.confirm({
 *     title: '删除《xx》?',
 *     message: '书的内容和音频都会移除。',
 *     confirmText: '删除', danger: true,
 *     onConfirm: () => {...}   // 返回 Promise 则按钮转"处理中"
 *   });
 *   m.close();  // 程序化关闭
 */
(function (global) {
  'use strict';

  let seq = 0;

  /**
   * 建遮罩 + 对话框并挂载。2.1 起统一走 OverlayManager（#overlay-root）:
   * 同层互斥/路由清场/锁滚都由管理器负责；管理器未加载时回退 body（旧行为可用）。
   */
  function buildOverlay(opts, onHostClose) {
    const ov = document.createElement('div');
    ov.className = 'modal-overlay';
    const box = document.createElement('div');
    box.className = 'modal-box';
    box.setAttribute('role', 'dialog');
    box.setAttribute('aria-modal', 'true');
    ov.appendChild(box);
    const id = 'modal-' + (++seq);
    if (!(opts && opts.standalone) && global.AiduOverlayHost) {
      global.AiduOverlayHost.manager().open({
        id,
        layer: 'modal',
        element: ov,
        onClose: onHostClose,
      });
      return { ov, box, id, managed: true };
    }
    document.body.appendChild(ov);
    return { ov, box, id, managed: false };
  }

  function makeConfirm(opts = {}) {
    const o = opts || {};
    const prevFocus = typeof document !== 'undefined' ? document.activeElement : null;
    let closed = false;
    let busy = false;
    let onKeyRef = null;
    const cleanupOnly = () => {
      if (closed) return;
      closed = true;
      if (onKeyRef) document.removeEventListener('keydown', onKeyRef);
      if (prevFocus && typeof prevFocus.focus === 'function') {
        try { prevFocus.focus(); } catch (_) { /* 忽略 */ }
      }
      if (o.onAfterClose) o.onAfterClose();
    };
    const { ov, box, id, managed } = buildOverlay(o, cleanupOnly);
    const title = document.createElement('h2');
    title.className = 'modal-title';
    title.textContent = opts.title || '';
    const msg = document.createElement('p');
    msg.className = 'modal-message';
    msg.textContent = opts.message || '';
    const actions = document.createElement('div');
    actions.className = 'modal-actions';

    const cancelBtn = document.createElement('button');
    cancelBtn.className = 'btn-small';
    cancelBtn.textContent = opts.cancelText || '取消';
    const confirmBtn = document.createElement('button');
    confirmBtn.className = opts.danger ? 'btn-small btn-danger' : 'btn-small btn-primary';
    confirmBtn.textContent = opts.confirmText || '确定';

    box.append(title, msg);
    // 2.0: 允许 dialog 里放一个普通 DOM 表单 (账户编辑/密钥展示用), 不新造第二套弹窗。
    if (opts.body && opts.body.nodeType === 1) box.appendChild(opts.body);
    // K15 (2026-08-14): 可选附加勾选项 (如"同时删除磁盘文件"), onConfirm 通过闭包读取勾选状态
    if (opts.checkboxLabel) {
      const row = document.createElement('label');
      row.className = 'modal-checkbox-row';
      const cb = document.createElement('input');
      cb.type = 'checkbox';
      cb.checked = !!opts.checkboxDefault;
      row.append(cb, document.createTextNode(' ' + opts.checkboxLabel));
      box.append(row);
      opts.checkboxRef = cb;
    }
    box.append(actions);
    actions.append(cancelBtn, confirmBtn);

    function close() {
      if (closed) return;
      cleanupOnly();
      if (managed && global.AiduOverlayHost) global.AiduOverlayHost.manager().close(id);
      else if (ov.parentNode) ov.parentNode.removeChild(ov);
    }

    function onKey(e) {
      if (e.key === 'Escape' && !busy) { close(); if (o.onCancel) o.onCancel(); }
    }
    onKeyRef = onKey;

    const showErr = (err) => {
      if (o.onError && global.AiduToast) o.onError(err);
      else if (global.AiduToast) AiduToast.show((err && err.message) || String(err), 'error');
    };

    // K28 (2026-08-14): 可选 onCancel——之前取消只关窗口, 调用方拿不到"用户选了取消"
    // 这个信号(比如"暂停后台/仍然继续"这类两个都是有效选择、不是单纯的"算了"的场景)。
    cancelBtn.onclick = () => { if (!busy) { close(); if (o.onCancel) o.onCancel(); } };
    confirmBtn.onclick = () => {
      if (busy) return;
      let r;
      try {
        r = o.onConfirm ? o.onConfirm() : null;
      } catch (err) {
        showErr(err);
        return;
      }
      if (r === false) return;
      if (r && typeof r.then === 'function') {
        busy = true;
        confirmBtn.disabled = true;
        cancelBtn.disabled = true;
        confirmBtn.textContent = o.processingText || '处理中…';
        r.then((val) => {
          busy = false;
          if (val === false) {
            confirmBtn.disabled = false;
            cancelBtn.disabled = false;
            confirmBtn.textContent = o.confirmText || '确定';
            return;
          }
          close();
        }).catch((err) => {
          busy = false;
          confirmBtn.disabled = false;
          cancelBtn.disabled = false;
          confirmBtn.textContent = o.confirmText || '确定';
          showErr(err);
        });
      } else {
        close();
      }
    };
    ov.addEventListener('click', (e) => { if (e.target === ov && !busy) { close(); if (o.onCancel) o.onCancel(); } });
    document.addEventListener('keydown', onKey);
    // 焦点: 进弹窗聚焦取消钮 (苹果式, 避免误触确认)
    cancelBtn.focus();
    // P3-2a: 调用方需要把输入框/表单塞进对话框 (review_view 的释义编辑曾经拿不到 box,
    // 输入框从未挂载)。overlay 暴露给需要点击遮罩判定的调用方。
    return { close, box, overlay: ov };
  }

  global.AiduModal = {
    confirm: makeConfirm,
  };
})(window);
