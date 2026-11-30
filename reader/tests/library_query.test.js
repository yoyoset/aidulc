import { describe, it, expect, beforeAll } from 'vitest';

let Q;

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/library_query.js');
  Q = globalThis.AiduLibraryQuery;
});

const books = () => [
  { id: 'b1', title: 'Alice in Wonderland', author: 'Carroll', source_language: 'en', tags: ['kids'], chapter_count: 10, reading_chapter: 0, last_opened_at: 0, reading_time_ms: 0 },
  { id: 'b2', title: 'Banking English', author: 'Lee', source_language: 'en', tags: ['business'], chapter_count: 20, reading_chapter: 10, last_opened_at: 500, reading_time_ms: 60000 },
  { id: 'b3', title: '日本語の本', author: '山田', source_language: 'ja', tags: ['kids', 'business'], chapter_count: 5, reading_chapter: 5, last_opened_at: 900, reading_time_ms: 90000 },
];

describe('library_query', () => {
  it('搜索书名/作者/标签, 大小写不敏感', () => {
    expect(Q.apply(books(), { q: 'alice' }).map((b) => b.id)).toEqual(['b1']);
    expect(Q.apply(books(), { q: 'lee' }).map((b) => b.id)).toEqual(['b2']);
    expect(Q.apply(books(), { q: 'KIDS' }).map((b) => b.id).sort()).toEqual(['b1', 'b3']);
  });

  it('按语种/标签/进度筛选', () => {
    expect(Q.apply(books(), { lang: 'ja' }).map((b) => b.id)).toEqual(['b3']);
    expect(Q.apply(books(), { tag: 'business' }).map((b) => b.id).sort()).toEqual(['b2', 'b3']);
    expect(Q.apply(books(), { progress: 'new' }).map((b) => b.id)).toEqual(['b1']);
    expect(Q.apply(books(), { progress: 'finished' }).map((b) => b.id)).toEqual(['b3']);
    expect(Q.apply(books(), { progress: 'reading' }).map((b) => b.id)).toEqual(['b2']);
  });

  it('排序: 最近读/书名/进度/时长', () => {
    expect(Q.apply(books(), { sort: 'recent' }).map((b) => b.id)).toEqual(['b3', 'b2', 'b1']);
    expect(Q.apply(books(), { sort: 'progress' })[0].id).toBe('b3');
    expect(Q.apply(books(), { sort: 'duration' }).map((b) => b.id)).toEqual(['b3', 'b2', 'b1']);
    const titled = Q.apply(books(), { sort: 'title' });
    expect(titled).toHaveLength(3);
    for (let i = 1; i < titled.length; i += 1) {
      expect(String(titled[i - 1].title).localeCompare(String(titled[i].title), 'zh-Hans-CN')).toBeLessThanOrEqual(0);
    }
  });

  it('URL 往返, 非默认值才写 URL', () => {
    expect(Q.toQuery(Q.defaults())).toBe('');
    const st = { q: '英语 书', lang: 'ja', tag: 'kids', progress: 'reading', sort: 'title' };
    expect(Q.fromQuery(Q.toQuery(st))).toEqual(st);
    expect(Q.fromQuery('?sort=bogus&progress=bogus')).toEqual(Q.defaults());
  });

  it('facet 词表去重并保留写法', () => {
    const f = Q.facets(books());
    expect(f.languages.sort()).toEqual(['en', 'ja']);
    expect(f.tags).toEqual(['business', 'kids']);
  });

  it('progress 兼容 0..1 与 0..100 两种写法', () => {
    expect(Q.progressOf({ reading_percent: 50 })).toBeCloseTo(0.5);
    expect(Q.progressOf({ reading_percent: 0.5 })).toBeCloseTo(0.5);
    expect(Q.progressBucket({ reading_percent: 100 })).toBe('finished');
  });
});
