/**
 * views/reader/highlight_ai.js —— 摘录「AI 精析」的网络与卡片构造
 *
 * 2026-11-30 从 highlights.js 拆出: 原因不是行数本身, 而是 highlights.js 里
 * 同时装着"划句交互 + 面板渲染 + 导出 + AI 卡片构造"四件事, 单函数/单文件
 * 都已经过大。这里只保留 AI 这一步: 调服务端 /api/v1/study/analyze, 把返回的
 * card 投影成一条 highlight 记录。DOM 浮层与保存仍然留在 highlights.js。
 */
(function (global) {
  'use strict';

  /** 调服务端代调在线模型。成功返回 card 对象, 失败弹 toast 并返回 null。 */
  async function analyze(deps, lang, block, text) {
    const res = await global.AiduAuth.request('/api/v1/study/analyze', {
      method: 'POST',
      body: {
        text: String(text || '').slice(0, 500),
        context: (block.textContent || '').slice(0, 1000),
        edition_id: deps.bookKey(),
        lang: lang,
        save: false,
      },
    });
    if (!res || !res.ok) {
      if (global.AiduToast) AiduToast.show((res && res.error) || 'AI 精析失败', 'error');
      return null;
    }
    return (res.data && res.data.card) || {};
  }

  /** card → highlight 记录 (与 _save() 的字段保持同一套快照语义) */
  function buildCard(deps, lang, block, text, card, userId, snap) {
    const now = Date.now();
    const s = snap || {};
    return {
      id: 'hl-' + now + '-' + Math.random().toString(36).slice(2, 6),
      user_id: userId,
      book_key: s.bookKey != null ? s.bookKey : deps.bookKey(),
      chapter: s.chapter != null ? s.chapter : deps.getChapterIndex(),
      sentence_index: s.sentenceIndex != null ? s.sentenceIndex : (parseInt(block.dataset.index, 10) || 0),
      selected_text: String(text || '').slice(0, 500),
      note: '',
      start_seg: null,
      end_seg: null,
      kind: '',
      lang: lang,
      category: (card && card.category) || 'idiom',
      context_sentence: s.contextSentence != null ? s.contextSentence : (block.textContent || '').trim().slice(0, 1000),
      translation: (card && card.translation) || '',
      explanation: (card && card.explanation) || '',
      book_title: s.bookTitle != null ? s.bookTitle : (deps.getBookTitle ? (deps.getBookTitle() || '') : ''),
      srs_stage: 'none',
      next_review: null,
      created_at: now,
      updated_at: now,
    };
  }

  global.AiduHighlightAI = { analyze, buildCard };
})(typeof window !== 'undefined' ? window : globalThis);
