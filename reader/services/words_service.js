/**
 * services/words_service.js —— 纯词库用例层 (2.1 M3)
 *
 * 只走 `/api/v1/words*`、`/api/v1/word-events`、`/api/v1/word-stats/overview`。
 * 契约见 contracts/api_v2_words.schema.json; 排序公式在 core/word_sort_core.js,
 * 这里不重复实现任何排序逻辑 —— 服务端与前端各算一次并按同一 golden fixture 断言。
 */
(function (global) {
  'use strict';

  function call(path, options) {
    if (!global.AiduAuth || !AiduAuth.request) {
      return Promise.resolve({ ok: false, error: '当前形态没有可用的词库接口' });
    }
    return AiduAuth.request(path, options);
  }

  function query(params) {
    const qs = Object.keys(params || {})
      .filter((k) => params[k] !== undefined && params[k] !== null && params[k] !== '')
      .map((k) => encodeURIComponent(k) + '=' + encodeURIComponent(params[k]))
      .join('&');
    return qs ? '?' + qs : '';
  }

  const WordsService = {
    list(params) {
      return call('/api/v1/words' + query(params));
    },
    add(body) {
      return call('/api/v1/words', { method: 'POST', body: body });
    },
    patch(lang, lemma, body) {
      return call(
        '/api/v1/words/' + encodeURIComponent(lang) + '/' + encodeURIComponent(lemma),
        { method: 'PATCH', body: body }
      );
    },
    remove(lang, lemma) {
      return call(
        '/api/v1/words/' + encodeURIComponent(lang) + '/' + encodeURIComponent(lemma),
        { method: 'DELETE' }
      );
    },
    occurrences(lang, lemma, limit) {
      return call(
        '/api/v1/words/' + encodeURIComponent(lang) + '/' + encodeURIComponent(lemma) +
          '/occurrences' + query({ limit: limit || 5 })
      );
    },
    /** 批量上报点击/听读/复习事件; 服务端按 event_id 幂等, 重传安全。 */
    events(events) {
      return call('/api/v1/word-events', { method: 'POST', body: { events: events || [] } });
    },
    stats(lang, range) {
      return call('/api/v1/word-stats/overview' + query({ lang: lang, range: range || '30d' }));
    },
    exportCsvUrl(lang) {
      return '/api/v1/words/export.csv' + query({ lang: lang });
    },
  };

  global.AiduWordsService = WordsService;
})(typeof window !== 'undefined' ? window : globalThis);
