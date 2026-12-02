import { describe, it, expect, beforeAll } from 'vitest';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

let S;

// 与 Rust include_str! 同一份数据: contracts/fixtures/word_sort_cases.json
// (ESM 里没有 __dirname, 用 import.meta.url 取所在目录再 path.resolve, 效果一致)
const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIXTURE = path.resolve(HERE, '../../contracts/fixtures/word_sort_cases.json');
const CASES = JSON.parse(fs.readFileSync(FIXTURE, 'utf8'));

beforeAll(async () => {
  globalThis.window = globalThis;
  await import('../core/word_sort_core.js');
  S = globalThis.AiduWordSort;
});

const lemmas = (items) => items.map((x) => x.lemma);

describe('word_sort_core · golden fixture (docs/03 §2.2)', () => {
  it('fixture 本身可用, 至少 4 个 case', () => {
    expect(Array.isArray(CASES.cases)).toBe(true);
    expect(CASES.cases.length).toBeGreaterThanOrEqual(4);
    CASES.cases.forEach((c) => {
      expect(Array.isArray(c.items)).toBe(true);
      expect(Array.isArray(c.expected)).toBe(true);
      expect(c.items.length).toBeGreaterThanOrEqual(c.expected.length);
    });
  });

  CASES.cases.forEach((c) => {
    it(c.name, () => {
      const filtered = S.filterItems(c.items, c.filter, { today: c.today });
      const sorted = S.sortItems(filtered, c.sort);
      expect(lemmas(sorted)).toEqual(c.expected);
      // 入参不得被就地改动 (列表页会复用同一份 IndexedDB 镜像)
      expect(lemmas(c.items)).toEqual(c.items.map((x) => x.lemma));
    });
  });

  it('reading_priority 分数与 docs §2.2 的算例一致', () => {
    // docs 原例: 当前在读书里刚点过 2 次 → 1000 + 200 + 20 + 50 = 1270
    expect(S.priorityScore({
      inCurrentBook: true, recentClicks7d: 2, clickCount: 2, isDue: true,
    })).toBe(1270);
    // 别的书累计点 15 次但最近没点 → 0 + 0 + 150 + 50 = 200
    expect(S.priorityScore({
      inCurrentBook: false, recentClicks7d: 0, clickCount: 15, isDue: true,
    })).toBe(200);
  });
});

describe('word_sort_core · 边界', () => {
  it('分数封顶: 近 7 天 50 次、累计 500 次之后不再增长', () => {
    const base = { inCurrentBook: true, isDue: true };
    const atCap = S.priorityScore(Object.assign({ recentClicks7d: 50, clickCount: 500 }, base));
    const overCap = S.priorityScore(Object.assign({ recentClicks7d: 500, clickCount: 9000 }, base));
    expect(atCap).toBe(1000 + 5000 + 5000 + 50);
    expect(overCap).toBe(atCap);
    // 负值/脏数据不产生负分
    expect(S.priorityScore({ inCurrentBook: false, recentClicks7d: -5, clickCount: -1, isDue: false })).toBe(0);
  });

  it('tie 稳定性: 四级决胜链能给出全序, 打乱输入结果不变', () => {
    const t = 1764550000000;
    const item = (lemma, extra) => Object.assign({
      lemma,
      in_current_book: 0,
      recent_clicks_7d: 0,
      click_count: 4,
      last_clicked_at: t - 1000,
      created_at: t - 2000,
      is_due: 0,
      added_day: 20261201,
    }, extra || {});

    const rows = [
      item('delta'),
      item('alpha'),
      item('charlie'),
      item('bravo'),
    ];
    // 四条除 lemma 外完全相同 → 只能按 lemma ASC 兜底
    expect(lemmas(S.sortItems(rows, 'reading_priority')))
      .toEqual(['alpha', 'bravo', 'charlie', 'delta']);
    // 换输入顺序结果一致 (分页稳定不抖动的前提)
    expect(lemmas(S.sortItems(rows.slice().reverse(), 'reading_priority')))
      .toEqual(['alpha', 'bravo', 'charlie', 'delta']);
    // 同一数组重复排序幂等
    const once = S.sortItems(rows, 'click_desc');
    expect(lemmas(S.sortItems(once, 'click_desc'))).toEqual(lemmas(once));
  });

  it('filter=today 只留 added_day === today, 未知 filter 回落 all', () => {
    const rows = [
      { lemma: 'a', added_day: 20261201 },
      { lemma: 'b', added_day: 20261130 },
      { lemma: 'c', added_day: 20261201 },
      { lemma: 'd', added_day: 0 },
    ];
    expect(lemmas(S.filterItems(rows, 'today', { today: 20261201 }))).toEqual(['a', 'c']);
    expect(lemmas(S.filterItems(rows, 'today', {}))).toEqual([]);
    expect(lemmas(S.filterItems(rows, 'nope', { today: 20261201 }))).toEqual(['a', 'b', 'c', 'd']);
    // 空输入不炸
    expect(S.filterItems(null, 'all')).toEqual([]);
    expect(S.sortItems(undefined, 'reading_priority')).toEqual([]);
  });

  it('isStubborn 的两条分支 (阶段 / ease 偏低)', () => {
    expect(S.isStubborn({ click_count: 3, srs_stage: 'new' })).toBe(true);
    expect(S.isStubborn({ click_count: 3, srs_stage: 'learning', ease_factor: 2.5 })).toBe(true);
    expect(S.isStubborn({ click_count: 3, srs_stage: 'mastered', ease_factor: 1.99 })).toBe(true);
    expect(S.isStubborn({ click_count: 3, srs_stage: 'mastered', ease_factor: 2.0 })).toBe(false);
    expect(S.isStubborn({ click_count: 2, srs_stage: 'new' })).toBe(false);
  });
});

describe('word_sort_core · groupByDay (今天 / 昨天 / M月D日)', () => {
  const rows = [
    { lemma: 'older', added_day: 20261128, created_at: 3 },
    { lemma: 'today_b', added_day: 20261201, created_at: 100 },
    { lemma: 'today_a', added_day: 20261201, created_at: 900 },
    { lemma: 'yday', added_day: 20261130, created_at: 5 },
    { lemma: 'no_day', created_at: 1 },
  ];

  it('按 added_day 倒序分组, 标签参数化 today', () => {
    const groups = S.groupByDay(rows, { today: 20261201 });
    expect(groups.map((g) => g.day)).toEqual([20261201, 20261130, 20261128]);
    expect(groups.map((g) => g.label)).toEqual(['今天', '昨天', '11月28日']);
    // 组内 created_at DESC
    expect(lemmas(groups[0].items)).toEqual(['today_a', 'today_b']);
    expect(lemmas(groups[1].items)).toEqual(['yday']);
  });

  it('跨月边界按日历算昨天 (12月1日的前一天是11月30日), 且 formatDay 可注入', () => {
    const groups = S.groupByDay(rows, {
      today: 20261201,
      formatDay: (day) => 'D' + day,
    });
    expect(groups.map((g) => g.label)).toEqual(['今天', '昨天', 'D20261128']);
    const janFirst = S.groupByDay([{ lemma: 'x', added_day: 20261231 }], { today: 20270101 });
    expect(janFirst[0].label).toBe('昨天');
  });
});

describe('word_sort_core · 听歌式今日提权与流式小批', () => {
  it('今日查过的词排在未查过的同书词之前，且置顶 > 今日 > 降权', () => {
    const now = 1764600000000;
    const items = [
      { lemma: 'cold', in_current_book: 1, recent_clicks_7d: 0, click_count: 1, last_clicked_at: now - 5 * 86400000 },
      { lemma: 'today_hit', in_current_book: 0, recent_clicks_7d: 1, click_count: 1, last_clicked_at: now - 3600000 },
      { lemma: 'pinned', in_current_book: 0, recent_clicks_7d: 0, click_count: 1, last_clicked_at: now - 10 * 86400000 },
      { lemma: 'muted', in_current_book: 1, recent_clicks_7d: 10, click_count: 10, last_clicked_at: now - 1000 },
    ];
    const stream = S.buildDailyStream(items, {
      now,
      limit: 3,
      prefs: { pinned: 'pin', muted: 'mute' },
    });
    expect(lemmas(stream)).toEqual(['pinned', 'today_hit', 'cold']);
  });
});
