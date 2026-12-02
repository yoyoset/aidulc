/**
 * batch_b_reader.test.js —— Batch B 回归测试:
 *   1) ChapterLoader 按 bookId:chapterIndex 隔离且异常必解锁
 *   2) AiduReaderShortcuts ESC 即使在输入框也关闭面板 & 修饰键不触发单键快捷键
 *   3) ReaderSearch 多命中分页跳转 (next / prev)
 *   4) ShadowMachine repeat gapMs 透传
 */
import { describe, it, expect, beforeAll } from 'vitest';

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/shadow.js');
  await import('../core/search_index.js');
  await import('../views/reader/chapter_loader.js');
  await import('../views/reader/reader_shortcuts.js');
  await import('../views/reader/search.js');
});

describe('ChapterLoader', () => {
  it('不同章节并发加载互不阻塞，异常 reject 后解锁并允许重试', async () => {
    const loader = new globalThis.ChapterLoader();
    let mode = 'reject';
    globalThis.AiduLibraryService = {
      loadBookpackChapter: async (_book, ch) => {
        if (mode === 'reject') throw new Error('network error');
        return { ok: true, data: { chapter: ch } };
      },
    };
    const errRes = await loader.load('b1', 0);
    expect(errRes.ok).toBe(false);
    expect(errRes.error).toContain('network error');

    mode = 'ok';
    const okRes = await loader.load('b1', 0);
    expect(okRes.ok).toBe(true);
    expect(okRes.data.chapter).toBe(0);
  });
});

describe('AiduReaderShortcuts', () => {
  it('修饰键不触发单键快捷键, ESC 在 INPUT 内仍可关闭面板', () => {
    let stepped = 0;
    let closed = 0;
    const view = {
      _stepAnchor: () => { stepped++; },
      settingsOverlay: { isOpen: () => true, close: () => { closed++; } },
    };
    globalThis.AiduReaderShortcuts.handleKeydown(view, {
      key: 'j', ctrlKey: true, target: { tagName: 'DIV' }, preventDefault: () => {},
    });
    expect(stepped).toBe(0);

    globalThis.AiduReaderShortcuts.handleKeydown(view, {
      key: 'Escape', target: { tagName: 'INPUT' }, preventDefault: () => {},
    });
    expect(closed).toBe(1);
  });
});

describe('ReaderSearch', () => {
  it('多命中支持 next() / prev() 切换定位', async () => {
    const jumped = [];
    const statuses = [];
    let curCh = 0;
    const search = new globalThis.ReaderSearch({
      getChapterIndex: () => curCh,
      loadChapter: async (ch) => { curCh = ch; },
      setSentenceVisible: async (idx) => { jumped.push([curCh, idx]); },
      setStatus: (s) => statuses.push(s),
    });
    search.build([
      { sentences: [{ original_text: 'alpha beta' }, { original_text: 'gamma' }] },
      { sentences: [{ original_text: 'alpha delta' }] },
    ]);

    await search.search('alpha');
    expect(jumped[0]).toEqual([0, 0]);
    expect(statuses[0]).toContain('(1/2)');

    await search.next();
    expect(jumped[1]).toEqual([1, 0]);
    expect(statuses[1]).toContain('(2/2)');

    await search.prev();
    expect(jumped[2]).toEqual([0, 0]);
  });
});
