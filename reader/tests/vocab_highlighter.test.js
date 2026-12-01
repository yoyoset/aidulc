import { describe, it, expect, beforeAll } from 'vitest';

let H;
let SET; // 在 beforeAll 里建: describe 体的顶层代码早于 beforeAll 执行, 那时 H 还不存在

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/vocab_highlighter.js');
  H = globalThis.AiduVocabHighlight;
  SET = H.buildSet(entries);
});

const entries = [
  { lemma: 'wander', srs_stage: 'learning' },
  { lemma: 'gaze', srs_stage: 'new' },
  { lemma: 'drift', srs_stage: 'mastered' },
  { lemma: 'review', srs_stage: 'review' },
];

describe('AiduVocabHighlight.buildSet', () => {
  it('建出以小写词元为键的 Map, 跳过空词条', () => {
    const set = H.buildSet([
      { lemma: 'Wander', srs_stage: 'new' },
      { word: 'gaze', stage: 'learning' }, // 兼容 word / stage
      { lemma: '' },
      null,
    ]);
    expect(set.size).toBe(2);
    expect(set.has('wander')).toBe(true);
    expect(set.has('gaze')).toBe(true);
    expect(set.has('')).toBe(false);
  });

  it('同一词元多条时, 在学的阶段优先于 mastered', () => {
    const set = H.buildSet([
      { lemma: 'wander', srs_stage: 'mastered' },
      { lemma: 'wander', srs_stage: 'learning' },
    ]);
    expect(set.get('wander').stage).toBe('learning');
    // 顺序反过来 (先在学后 mastered) 也不该被盖掉
    const set2 = H.buildSet([
      { lemma: 'gaze', srs_stage: 'learning' },
      { lemma: 'gaze', srs_stage: 'mastered' },
    ]);
    expect(set2.get('gaze').stage).toBe('learning');
  });

  it('空输入返回空 Map', () => {
    expect(H.buildSet().size).toBe(0);
    expect(H.buildSet([]).size).toBe(0);
  });
});

describe('AiduVocabHighlight.classify', () => {
  it('new / learning 命中 → learning', () => {
    expect(H.classify('wander', SET)).toBe('learning');
    expect(H.classify('gaze', SET)).toBe('learning');
  });

  it('mastered / review 阶段不返回 learning (只有 new/learning 才画琥珀虚线)', () => {
    // 这两个词在词库里, 但已经过了学习期: 返回 'mastered' 供"已在词库"通道使用,
    // 渲染时只要不是 'learning' 就不加琥珀虚线下划线 (docs/03 §6 的进步反馈)。
    expect(H.classify('drift', SET)).toBe('mastered');
    expect(H.classify('review', SET)).toBe('mastered');
    expect(H.classify('drift', SET)).not.toBe('learning');
  });

  it('未收录的词 → null', () => {
    expect(H.classify('zephyr', SET)).toBe(null);
    expect(H.classify('', SET)).toBe(null);
    expect(H.classify(null, SET)).toBe(null);
  });

  it('大小写归一: Bank / BANK 都命中小写的 bank', () => {
    const s = H.buildSet([{ lemma: 'bank', srs_stage: 'new' }]);
    expect(H.classify('Bank', s)).toBe('learning');
    expect(H.classify('BANK', s)).toBe('learning');
    expect(H.classify('  bank  ', s)).toBe('learning');
  });

  it('标点不误判: 首尾标点被剥掉, 词内撇号/连字符保留', () => {
    const s = H.buildSet([
      { lemma: 'wander', srs_stage: 'new' },
      { lemma: "don't", srs_stage: 'new' },
      { lemma: 'well-known', srs_stage: 'new' },
    ]);
    expect(H.classify('“wander,”', s)).toBe('learning');
    expect(H.classify('wander.', s)).toBe('learning');
    expect(H.classify("don't", s)).toBe('learning');
    expect(H.classify('well-known', s)).toBe('learning');
    // 纯标点 / 数字不该被当成词
    expect(H.classify('...', s)).toBe(null);
    expect(H.classify('—', s)).toBe(null);
    // 只剥首尾: 内部标点不会被"拼"成一个假词
    expect(H.classify('wan-der', s)).toBe(null);
  });

  it('activeLemma 传入时仍按同一等级判定 (四通道独立叠加)', () => {
    expect(H.classify('wander', SET, 'wander')).toBe('learning');
    expect(H.classify('Wander', SET, 'wander')).toBe('learning');
    expect(H.classify('drift', SET, 'drift')).toBe('mastered');
    expect(H.classify('nope', SET, 'wander')).toBe(null);
  });

  it('没有 lemma 时保守回落复数 (books → book), 不做其它词形猜测', () => {
    const s = H.buildSet([{ lemma: 'book', srs_stage: 'new' }]);
    expect(H.classify('books', s)).toBe('learning');
    expect(H.classify('booked', s)).toBe(null);
    expect(H.classify('booking', s)).toBe(null);
  });

  it('纯 Set<lemma> 入参也能工作 (没有阶段时按在学处理)', () => {
    const plain = new Set(['wander']);
    expect(H.classify('wander', plain)).toBe('learning');
    expect(H.classify('drift', plain)).toBe(null);
  });
});

describe('AiduVocabHighlight.matchSentence', () => {
  it('返回与 segments 等长的等级数组, 顺序对齐', () => {
    const segments = [
      ['He', 'PRON', 'he'],
      ['wandered', 'VERB', 'wander'],
      ['home', 'NOUN', 'home'],
      ['drift', 'NOUN', 'drift'],
    ];
    expect(H.matchSentence(segments, SET)).toEqual([null, 'learning', null, 'mastered']);
  });

  it('prep 给的 lemma 优先于 surface (归并过的词形也能命中)', () => {
    // 原文是 gazing, lemma=gaze 已在库里
    expect(H.matchSentence([['gazing', 'VERB', 'gaze']], SET)).toEqual(['learning']);
    // 原文词形与 lemma 不同, 且 lemma 未收录 → 即使 surface 长得像也不乱标
    expect(H.matchSentence([['gazes', 'VERB', 'gazelle']], SET)).toEqual([null]);
  });

  it('对象形态的 segment (渲染计划里的结构) 也支持', () => {
    const segments = [
      { word: 'He', pos: 'PRON', lemma: 'he' },
      { word: 'gaze', pos: 'NOUN', lemma: 'gaze' },
      { word: 'drift', pos: 'NOUN', lemma: 'drift' },
    ];
    expect(H.matchSentence(segments, SET)).toEqual([null, 'learning', 'mastered']);
  });

  it('空输入 / 缺 set 不抛', () => {
    expect(H.matchSentence([], SET)).toEqual([]);
    expect(H.matchSentence(null, SET)).toEqual([]);
    expect(H.matchSentence([['wander', 'VERB', 'wander']], null)).toEqual([null]);
    expect(H.matchSentence([null, []], SET)).toEqual([null, null]);
  });
});
