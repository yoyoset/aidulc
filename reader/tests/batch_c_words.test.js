/**
 * batch_c_words.test.js —— Batch C 回归测试:
 *   1) AiduWordSort filter='due' 筛出到期词
 *   2) VocabPanel 使用 AiduReviewCore.classify 计算待背计数，失败显示重试
 *   3) WordsHubView 离线镜像正确调用 AiduWordSort & cleanup 移除 _runnerHost
 */
import { describe, it, expect, beforeAll } from 'vitest';

function makeEl(tag) {
  const classes = new Set();
  const el = {
    tagName: String(tag || 'div').toUpperCase(),
    className: '',
    textContent: '',
    innerHTML: '',
    hidden: false,
    disabled: false,
    value: '',
    dataset: {},
    children: [],
    parentNode: null,
    style: {},
    classList: {
      add: (...cs) => cs.forEach((c) => classes.add(c)),
      remove: (...cs) => cs.forEach((c) => classes.delete(c)),
      toggle: (c, f) => (f ? classes.add(c) : classes.delete(c)),
      contains: (c) => classes.has(c),
    },
    querySelectorAll: () => [],
    appendChild(c) { c.parentNode = el; el.children.push(c); return c; },
    append(...ns) { ns.forEach((n) => el.appendChild(n)); },
    remove() { if (el.parentNode) el.parentNode.children = el.parentNode.children.filter((x) => x !== el); el.parentNode = null; },
  };
  return el;
}

beforeAll(async () => {
  globalThis.window = globalThis;
  globalThis.document = {
    body: makeEl('body'),
    createElement: (t) => makeEl(t),
    createTextNode: (t) => makeEl('#text'),
  };
  await import('../core/word_sort_core.js');
  await import('../core/review.js');
  await import('../views/study/vocab_panel.js');
  await import('../views/words/words_hub_view.js');
});

describe('AiduWordSort due filter', () => {
  it('filter=due 仅保留到期或新词', () => {
    const now = 10000;
    const list = [
      { lemma: 'a', srs_stage: 'new', next_review: null },
      { lemma: 'b', srs_stage: 'review', next_review: 5000 },
      { lemma: 'c', srs_stage: 'review', next_review: 99999 },
      { lemma: 'd', srs_stage: 'mastered', next_review: 0 },
    ];
    const out = globalThis.AiduWordSort.filterItems(list, 'due', { now });
    expect(out.map((x) => x.lemma)).toEqual(['a', 'b']);
  });
});

describe('Study VocabPanel', () => {
  it('使用 classify 正确统计待背词数，接口失败时显示错误态', async () => {
    globalThis.AiduDictionaryService = {
      vocabAll: async () => ({
        ok: true,
        data: [
          { lemma: 'a', stage: 'new' },
          { lemma: 'b', stage: 'review', next_review: Date.now() - 1000 },
          { lemma: 'c', stage: 'mastered' },
        ],
      }),
    };
    const panel = new globalThis.VocabPanel({});
    const host = makeEl('div');
    await panel.render(host);
    const numEl = host.children[0].children[0].children[0].children[0];
    expect(numEl.textContent).toBe('2');

    const host2 = makeEl('div');
    globalThis.AiduDictionaryService.vocabAll = async () => ({ ok: false, error: '离线' });
    await panel.render(host2);
    expect(host2.children[0].children[0].className).toBe('global-error');
  });
});

describe('WordsHubView offline mirror & cleanup', () => {
  it('离线镜像正确调用 AiduWordSort 并按 q 过滤，cleanup 移除 _runnerHost', async () => {
    globalThis.AiduAuth = { user: () => ({ id: 'u1' }), primaryLang: () => 'en' };
    globalThis.AiduOffline = {
      loadMirror: async () => [
        { lemma: 'apple', click_count: 5, srs_stage: 'new', meaning: '苹果' },
        { lemma: 'banana', click_count: 1, srs_stage: 'mastered', meaning: '香蕉' },
      ],
    };
    const hub = new globalThis.WordsHubView({});
    hub._state.q = 'app';
    const ok = await hub._loadOfflineMirror(hub._state);
    expect(ok).toBe(true);
    expect(hub._state.items.map((x) => x.lemma)).toEqual(['apple']);

    let removed = false;
    hub._runnerHost = { remove: () => { removed = true; } };
    hub.cleanup();
    expect(removed).toBe(true);
    expect(hub._runnerHost).toBeNull();
  });
});
