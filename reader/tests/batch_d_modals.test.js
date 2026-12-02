/**
 * batch_d_modals.test.js —— Batch D 回归测试:
 *   1) AiduModal.confirm 支持 onConfirm 返回 false 阻断关窗、同步 throw 捕获、onClose 清理 keydown
 *   2) AiduPromptModal.ask 校验失败不关窗、取消或关闭必 resolve(null)
 */
import { describe, it, expect, beforeAll, beforeEach } from 'vitest';

function makeEl(tag) {
  const listeners = new Map();
  const classes = new Set();
  const el = {
    nodeType: 1,
    tagName: String(tag || 'div').toUpperCase(),
    className: '',
    textContent: '',
    value: '',
    type: 'text',
    disabled: false,
    children: [],
    parentNode: null,
    style: {},
    classList: {
      add: (...cs) => cs.forEach((c) => classes.add(c)),
      remove: (...cs) => cs.forEach((c) => classes.delete(c)),
    },
    setAttribute: () => {},
    focus: () => {},
    select: () => {},
    addEventListener: (t, fn) => {
      if (!listeners.has(t)) listeners.set(t, new Set());
      listeners.get(t).add(fn);
    },
    removeEventListener: (t, fn) => {
      if (listeners.has(t)) listeners.get(t).delete(fn);
    },
    appendChild(c) { c.parentNode = el; el.children.push(c); return c; },
    append(...ns) { ns.forEach((n) => el.appendChild(n)); },
    removeChild(c) {
      el.children = el.children.filter((x) => x !== c);
      c.parentNode = null;
      return c;
    },
    remove() {
      if (el.parentNode) el.parentNode.children = el.parentNode.children.filter((x) => x !== el);
      el.parentNode = null;
    },
  };
  return el;
}

const docListeners = new Map();

beforeAll(async () => {
  globalThis.window = globalThis;
  globalThis.document = {
    body: makeEl('body'),
    activeElement: null,
    createElement: (t) => makeEl(t),
    createTextNode: (t) => makeEl('#text'),
    addEventListener: (t, fn) => {
      if (!docListeners.has(t)) docListeners.set(t, new Set());
      docListeners.get(t).add(fn);
    },
    removeEventListener: (t, fn) => {
      if (docListeners.has(t)) docListeners.get(t).delete(fn);
    },
  };
  globalThis.AiduToast = { show: () => {} };
  await import('../components/modal.js');
  await import('../components/prompt_modal.js');
});

beforeEach(() => {
  docListeners.clear();
  globalThis.document.body.children = [];
});

describe('AiduModal', () => {
  it('onConfirm 返回 false 或同步 throw 时不关闭弹窗', () => {
    let mode = 'false';
    const m = globalThis.AiduModal.confirm({
      title: 'Test',
      message: 'msg',
      onConfirm: () => {
        if (mode === 'false') return false;
        if (mode === 'throw') throw new Error('boom');
      },
    });
    const actions = m.box.children[2];
    const confirmBtn = actions.children[1];

    confirmBtn.onclick();
    expect(m.overlay.parentNode).toBe(globalThis.document.body);

    mode = 'throw';
    confirmBtn.onclick();
    expect(m.overlay.parentNode).toBe(globalThis.document.body);

    mode = 'ok';
    confirmBtn.onclick();
    expect(m.overlay.parentNode).toBeNull();
    expect((docListeners.get('keydown') || new Set()).size).toBe(0);
  });
});

describe('AiduPromptModal', () => {
  it('校验失败不关闭，取消后 resolve(null)', async () => {
    const p = globalThis.AiduPromptModal.ask({ title: '输入', minLength: 4 });
    const ov = globalThis.document.body.children[0];
    const box = ov.children[0];
    const body = box.children[2];
    const input = body.children[0].children[0];
    const err = body.children[1];
    const actions = box.children[3];
    const cancelBtn = actions.children[0];
    const confirmBtn = actions.children[1];

    input.value = 'ab';
    confirmBtn.onclick();
    expect(err.textContent).toContain('至少 4 位');
    expect(ov.parentNode).toBe(globalThis.document.body);

    cancelBtn.onclick();
    const res = await p;
    expect(res).toBeNull();
  });
});
