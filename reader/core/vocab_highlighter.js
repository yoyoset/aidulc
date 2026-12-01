/**
 * core/vocab_highlighter.js —— 阅读器"生词轻标"的匹配逻辑 (docs/03 §6, 零 DOM)
 *
 * 规则: 本地 IndexedDB 的 vocab 镜像里, new / learning 阶段的词在正文里加极淡的
 * 琥珀虚线下划线; 达到 mastered 后下划线自动消失 (进度正反馈)。匹配必须是 O(1)/词
 * 且零网络 —— 一章 3000+ span, 任何"每个词查一次数组"的写法都会卡在主线程上。
 *
 * 所以 buildSet 一次建 Map (归一化 lemma → 学习状态), 渲染时只做 map.get。
 * 输入是 prep 已经切好的 segments [[word, pos, lemma], ...] (词形归并在备料阶段做完),
 * 这里只负责"查表 + 判等级", 不做词形还原的第二套实现 —— 两套还原规则迟早分叉。
 */
(function (global) {
  'use strict';

  const LEARNING_STAGES = ['new', 'learning'];
  const LEVEL_LEARNING = 'learning';
  const LEVEL_MASTERED = 'mastered';

  /** 统一成小写词元: 去首尾标点/空白, 保留词内的连字符与撇号 (well-known / don't) */
  function normalizeLemma(raw) {
    return String(raw == null ? '' : raw)
      .toLowerCase()
      .replace(/^[^a-z0-9\u00c0-\u024f]+/u, '')
      .replace(/[^a-z0-9\u00c0-\u024f'-]+$/u, '')
      .trim();
  }

  /**
   * vocab 条目数组 → Map<lemma, {stage, lemma}>。
   * 同一 lemma 多条 (不同语种/历史脏数据) 时, 取"更该被标"的那条:
   * new/learning 优先于 mastered —— 已经掌握的同名词不该把还在学的盖掉。
   */
  function buildSet(entries) {
    const set = new Map();
    (entries || []).forEach((e) => {
      if (!e) return;
      const lemma = normalizeLemma(e.lemma || e.word);
      if (!lemma) return;
      const stage = String(e.srs_stage || e.stage || 'new');
      const prev = set.get(lemma);
      if (prev && prev.stage !== LEVEL_MASTERED && stage === LEVEL_MASTERED) return;
      set.set(lemma, { lemma, stage });
    });
    return set;
  }

  /** 兼容 Map (buildSet) 与纯 Set<lemma> 两种入参 */
  function lookup(set, lemma) {
    if (!set || !lemma) return null;
    if (typeof set.has === 'function' && set.has(lemma)) {
      if (typeof set.get === 'function') {
        const hit = set.get(lemma);
        if (hit && hit.stage) return String(hit.stage);
        return LEVEL_LEARNING; // Map 值形状不认识时按"在学"处理, 宁可多标
      }
      return LEVEL_LEARNING; // 纯 Set 只有词元, 没有阶段 → 只能当"在学"
    }
    return null;
  }

  /**
   * 单词语等级: 'learning' | 'mastered' | null。
   * activeLemma 是"当前正在朗读/高亮的词"的已知词元: 传给这里是为了避免对已知词
   * 再做一次词形猜测 (四通道中"正在朗读"是独立视觉通道, 等级判定不受它影响,
   * 两者可同时叠加)。找不到时退化为对 surface 做保守的复数回落。
   */
  function classify(word, set, activeLemma) {
    const w = normalizeLemma(word);
    if (!w) return null;
    const active = normalizeLemma(activeLemma);

    let stage = lookup(set, w);
    if (stage == null && active && active === w) stage = lookup(set, active);
    if (stage == null) {
      // 保守回落: 只处理 -s / -es 复数, 其余词形交给 prep 的 lemma 归并
      const base = w.replace(/es$/, '').replace(/s$/, '');
      if (base && base !== w) stage = lookup(set, base);
    }
    if (stage == null) return null;
    return LEARNING_STAGES.indexOf(stage) >= 0 ? LEVEL_LEARNING : LEVEL_MASTERED;
  }

  /**
   * 整句匹配: segments 是 [[word, pos, lemma], ...] (也接受 {word, pos, lemma})。
   * 返回与 segments 等长的等级数组, 顺序对齐 —— 渲染时按 index 取, 不需要再查表。
   */
  function matchSentence(segments, set) {
    const list = segments || [];
    return list.map((seg) => {
      let word;
      let lemma;
      if (Array.isArray(seg)) {
        word = seg[0];
        lemma = seg[2];
      } else if (seg && typeof seg === 'object') {
        word = seg.word;
        lemma = seg.lemma;
      }
      // prep 给的 lemma 优先 (权威词元), 缺失才退回原文词形
      return classify(lemma || word, set, lemma) || classify(word, set, lemma);
    });
  }

  global.AiduVocabHighlight = {
    LEVEL_LEARNING,
    LEVEL_MASTERED,
    normalizeLemma,
    buildSet,
    classify,
    matchSentence,
  };
})(typeof window !== 'undefined' ? window : globalThis);
