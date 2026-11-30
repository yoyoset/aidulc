/**
 * core/library_query.js —— 书架搜索/筛选/排序的纯逻辑 (P2-4a)
 *
 * 为什么不写在 bookshelf_view 里: 这些规则要能被单测覆盖 (大小写、标签交集、
 * 进度分段、URL round-trip), 而视图里混着 DOM 和请求取消。视图只负责把控件
 * 事件映射成 state, 再调用这里。
 *
 * state:
 *   q        string  搜索词 (书名/作者/标签)
 *   lang     'all' | 语种代码
 *   tag      'all' | 标签
 *   progress 'all' | 'new' | 'reading' | 'finished'
 *   sort     'recent' | 'title' | 'progress' | 'duration'
 */
(function (global) {
  'use strict';

  const SORTS = ['recent', 'title', 'progress', 'duration'];
  const PROGRESS = ['all', 'new', 'reading', 'finished'];

  function defaults() {
    return { q: '', lang: 'all', tag: 'all', progress: 'all', sort: 'recent' };
  }

  function toQuery(state) {
    const s = Object.assign(defaults(), state || {});
    const params = new URLSearchParams();
    if (s.q) params.set('q', s.q);
    if (s.lang && s.lang !== 'all') params.set('lang', s.lang);
    if (s.tag && s.tag !== 'all') params.set('tag', s.tag);
    if (s.progress && s.progress !== 'all') params.set('progress', s.progress);
    if (s.sort && s.sort !== 'recent') params.set('sort', s.sort);
    const qs = params.toString();
    return qs ? '?' + qs : '';
  }

  function fromQuery(query) {
    const s = defaults();
    try {
      const params = new URLSearchParams(String(query || '').replace(/^\?/, ''));
      s.q = params.get('q') || '';
      s.lang = params.get('lang') || 'all';
      s.tag = params.get('tag') || 'all';
      const p = params.get('progress');
      if (PROGRESS.indexOf(p) >= 0) s.progress = p;
      const sort = params.get('sort');
      if (SORTS.indexOf(sort) >= 0) s.sort = sort;
    } catch (_) { /* 非法 URL 参数退化为默认 */ }
    return s;
  }

  /** 阅读进度 0..1: 有 percent 用 percent; 否则用章号/总章数; 都没有当 0。 */
  function progressOf(book) {
    const raw = Number(book && (book.reading_percent != null ? book.reading_percent : book.progress));
    if (Number.isFinite(raw) && raw > 0) return Math.max(0, Math.min(1, raw > 1 ? raw / 100 : raw));
    const chapter = Number(book && book.reading_chapter) || 0;
    const total = Number(book && book.chapter_count) || 0;
    if (chapter > 0 && total > 0) return Math.max(0, Math.min(1, chapter / total));
    return 0;
  }

  function progressBucket(book) {
    const p = progressOf(book);
    const opened = Number(book && book.last_opened_at) > 0;
    if (p >= 0.999) return 'finished';
    if (p > 0 || opened) return 'reading';
    return 'new';
  }

  function matches(book, state) {
    const s = state || defaults();
    if (s.lang && s.lang !== 'all'
      && String(book.source_language || 'en').toLowerCase() !== String(s.lang).toLowerCase()) return false;
    if (s.tag && s.tag !== 'all') {
      const tags = Array.isArray(book.tags) ? book.tags : [];
      if (!tags.some((t) => String(t).toLowerCase() === String(s.tag).toLowerCase())) return false;
    }
    if (s.progress && s.progress !== 'all' && progressBucket(book) !== s.progress) return false;
    const q = String(s.q || '').trim().toLowerCase();
    if (!q) return true;
    const hay = [book.title, book.author, book.id]
      .concat(Array.isArray(book.tags) ? book.tags : [])
      .map((x) => String(x || '').toLowerCase());
    return hay.some((x) => x.includes(q));
  }

  function sortBooks(list, sort) {
    const out = list.slice();
    if (sort === 'title') {
      out.sort((a, b) => String(a.title || '').localeCompare(String(b.title || ''), 'zh-Hans-CN'));
    } else if (sort === 'progress') {
      out.sort((a, b) => progressOf(b) - progressOf(a));
    } else if (sort === 'duration') {
      out.sort((a, b) => Number(b.reading_time_ms || 0) - Number(a.reading_time_ms || 0));
    } else {
      out.sort((a, b) => (Number(b.last_opened_at) || 0) - (Number(a.last_opened_at) || 0)
        || String(a.title || '').localeCompare(String(b.title || ''), 'zh-Hans-CN'));
    }
    return out;
  }

  function apply(books, state) {
    const s = Object.assign(defaults(), state || {});
    return sortBooks((books || []).filter((b) => matches(b, s)), s.sort);
  }

  /** 筛选项词表: 语言 + 标签 (去重、忽略大小写, 保留首次出现的写法)。 */
  function facets(books) {
    const langs = new Map();
    const tags = new Map();
    (books || []).forEach((b) => {
      const l = String(b.source_language || 'en');
      if (!langs.has(l.toLowerCase())) langs.set(l.toLowerCase(), l);
      (Array.isArray(b.tags) ? b.tags : []).forEach((t) => {
        const key = String(t).trim().toLowerCase();
        if (key && !tags.has(key)) tags.set(key, String(t).trim());
      });
    });
    return {
      languages: Array.from(langs.values()),
      tags: Array.from(tags.values()).sort((a, b) => a.localeCompare(b, 'zh-Hans-CN')),
    };
  }

  global.AiduLibraryQuery = { defaults, toQuery, fromQuery, apply, facets, progressOf, progressBucket, matches, SORTS, PROGRESS };
})(typeof window !== 'undefined' ? window : globalThis);
