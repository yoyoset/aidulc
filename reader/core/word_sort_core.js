/**
 * core/word_sort_core.js —— 纯词库排序/筛选/按日分组 (docs/03 §2.2, 零 DOM)
 *
 * 为什么单独拆成 core: 排序公式是"背词顺序"的唯一事实源, 前后端必须逐位一致
 * (docs/03 明确"零自由发挥")。Rust 侧 include_str! 直接吃
 * contracts/fixtures/word_sort_cases.json 断言同一份数据, 这里也必须吃同一份,
 * 一旦谁改了算法, 两边测试同时红。
 *
 * 约定:
 *  - 输入兼容两种命名: WordItemDTO 的 snake_case (in_current_book / click_count ...)
 *    与文案里的 camelCase (inCurrentBook / clickCount ...), 先 camelCase 后 snake。
 *  - 平局决胜链最后一级都是 lemma ASC, 且用纯字典序比较 (不用 localeCompare,
 *    否则中文/区域设置会让前端与 Rust 的 str Ord 分叉, 列表在两端口径不一)。
 *  - 不读系统时钟: 需要"今天"的地方由调用方传 today (YYYYMMDD), 见 groupByDay。
 */
(function (global) {
  'use strict';

  const SORTS = ['reading_priority', 'click_desc', 'added_desc', 'due_asc'];
  const FILTERS = ['all', 'current_book', 'today', 'due', 'stubborn'];

  // docs/03 §2.2 的封顶值: 近 7 天点击 50、累计点击 500
  const RECENT_CLICKS_CAP = 50;
  const CLICK_COUNT_CAP = 500;
  const DAY_MS = 86400000;

  function num(v, dflt) {
    const n = Number(v);
    return Number.isFinite(n) ? n : (dflt || 0);
  }

  function truthy(v) {
    return v === true || v === 1 || v === '1' || v === 'true';
  }

  /** 取字段: 先 camelCase 再 snake_case (DTO 是 snake_case, 文档公式写 camelCase)。 */
  function field(item, camel, snake) {
    if (!item) return undefined;
    return item[camel] !== undefined ? item[camel] : item[snake];
  }

  function lemmaOf(item) {
    return String((item && item.lemma) || '');
  }

  function stageOf(item) {
    return String(
      (item && (item.srs_stage || item.srsStage || item.stage)) || 'new'
    );
  }

  /** 纯字典序 (UTF-16 code unit), 与 Rust 的 str Ord 同义; 不用 localeCompare。 */
  function byStr(a, b) {
    return a < b ? -1 : (a > b ? 1 : 0);
  }

  /** 数字比较, dir='desc' 时大者在前; 相等返回 0 交给下一级 tie-breaker。 */
  function byNum(av, bv, dir) {
    const a = num(av, 0);
    const b = num(bv, 0);
    if (a === b) return 0;
    if (dir === 'desc') return b > a ? 1 : -1;
    return a > b ? 1 : -1;
  }

  /**
   * is_due (docs §2.2): srs_stage == 'new' 或 next_review <= now。
   * 服务端物化的 is_due 字段存在时直接用它 —— 列表接口已经把规则算过一次,
   * 前端不重复推导 (next_review 不在 WordItemDTO 里, 也推导不出来)。
   */
  function isDue(item, now) {
    const materialized = field(item, 'isDue', 'is_due');
    if (materialized !== undefined && materialized !== null) return truthy(materialized);
    if (stageOf(item) === 'new') return true;
    const next = field(item, 'nextReview', 'next_review');
    if (next === undefined || next === null) return false;
    const t = now != null ? num(now, 0) : Date.now();
    return num(next, 0) <= t;
  }

  /**
   * priority_score = (in_current_book ? 1000 : 0)
   *                + min(recent_clicks_7d, 50) * 100
   *                + min(click_count, 500) * 10
   *                + (is_due ? 50 : 0)
   * 全整数, 没有浮点误差 (docs/03 §2.2 原式)。
   * 参数既可传 camelCase, 也可直接传一条 WordItemDTO。
   */
  function priorityScore(word) {
    const w = word || {};
    const inBook = truthy(field(w, 'inCurrentBook', 'in_current_book')) ? 1 : 0;
    const recent = Math.min(Math.max(0, Math.floor(num(field(w, 'recentClicks7d', 'recent_clicks_7d'), 0))), RECENT_CLICKS_CAP);
    const clicks = Math.min(Math.max(0, Math.floor(num(field(w, 'clickCount', 'click_count'), 0))), CLICK_COUNT_CAP);
    const due = isDue(w) ? 1 : 0;
    return inBook * 1000 + recent * 100 + clicks * 10 + due * 50;
  }

  /** filter=stubborn: click_count>=3 且 (new/learning 或 ease<2.0) */
  function isStubborn(item) {
    if (num(field(item, 'clickCount', 'click_count'), 0) < 3) return false;
    const stage = stageOf(item);
    if (stage === 'new' || stage === 'learning') return true;
    return num(field(item, 'easeFactor', 'ease_factor'), 2.5) < 2.0;
  }

  /**
   * 比较器。sort 未识别时按默认 reading_priority (列表页下拉框漏传不会把词序打乱)。
   * 四级 / 三级决胜链见 docs/03 §2.3 表。
   */
  function compare(a, b, sort) {
    const s = SORTS.indexOf(sort) >= 0 ? sort : 'reading_priority';
    const lastA = num(field(a, 'lastClickedAt', 'last_clicked_at'), 0);
    const lastB = num(field(b, 'lastClickedAt', 'last_clicked_at'), 0);
    const createdA = num(field(a, 'createdAt', 'created_at'), 0);
    const createdB = num(field(b, 'createdAt', 'created_at'), 0);
    let r = 0;

    if (s === 'reading_priority') {
      r = byNum(priorityScore(a), priorityScore(b), 'desc');
      if (r) return r;
      r = byNum(lastA, lastB, 'desc');
      if (r) return r;
      r = byNum(createdA, createdB, 'desc');
      if (r) return r;
      return byStr(lemmaOf(a), lemmaOf(b));
    }

    if (s === 'click_desc') {
      r = byNum(field(a, 'clickCount', 'click_count'), field(b, 'clickCount', 'click_count'), 'desc');
      if (r) return r;
      r = byNum(lastA, lastB, 'desc');
      if (r) return r;
      return byStr(lemmaOf(a), lemmaOf(b));
    }

    if (s === 'added_desc') {
      r = byNum(field(a, 'addedDay', 'added_day'), field(b, 'addedDay', 'added_day'), 'desc');
      if (r) return r;
      r = byNum(createdA, createdB, 'desc');
      if (r) return r;
      return byStr(lemmaOf(a), lemmaOf(b));
    }

    // due_asc: 到期的先 (只做"优先展示", 不做排斥), 再按 next_review 升序。
    // next_review 缺失按 0 处理 —— 缺字段说明本地没有排程信息, 与"已到期"同序最不误导。
    const dueA = isDue(a) ? 1 : 0;
    const dueB = isDue(b) ? 1 : 0;
    r = byNum(dueA, dueB, 'desc');
    if (r) return r;
    r = byNum(field(a, 'nextReview', 'next_review'), field(b, 'nextReview', 'next_review'), 'asc');
    if (r) return r;
    return byStr(lemmaOf(a), lemmaOf(b));
  }

  /** 排序 (返回新数组, 不改入参; Array#sort 在本运行时的稳定/不稳定都无所谓, 决胜链是全序)。 */
  function sortItems(items, sort) {
    return (items || []).slice().sort((a, b) => compare(a, b, sort));
  }

  /**
   * 筛选。opts.today 是 YYYYMMDD 整数 (filter=today 必传)。
   * 未识别的 filter 当 all —— 宁可多显示也不要空列表 (空列表会被误当成"词库没了")。
   */
  function filterItems(items, filter, opts) {
    const list = items || [];
    const f = FILTERS.indexOf(filter) >= 0 ? filter : 'all';
    if (f === 'all') return list.slice();
    if (f === 'current_book') {
      return list.filter((it) => truthy(field(it, 'inCurrentBook', 'in_current_book')));
    }
    if (f === 'today') {
      // today 缺失 (调用方没算"今天") 时返回空列表, 而不是把 added_day=0 的脏行
      // 当成"今天新增"。0 是"没有归日"的哨兵值, 永远不等于任何真实日期。
      const today = num(opts && opts.today, 0);
      if (!today) return [];
      return list.filter((it) => {
        const day = num(field(it, 'addedDay', 'added_day'), 0);
        return day !== 0 && day === today;
      });
    }
    if (f === 'due') {
      const now = opts && opts.now != null ? num(opts.now, 0) : undefined;
      return list.filter((it) => stageOf(it) !== 'mastered' && isDue(it, now));
    }
    return list.filter(isStubborn);
  }

  /* ---------- 按日分组 (added_desc 列表的"今天 / 昨天 / 11月28日") ---------- */

  /**
   * YYYYMMDD → 自 1970-01-01 起的天序号 (UTC 计算, 与本地时区无关, 结果可重复)。
   * 用 Date.UTC 只为做日历减法 (跨月/跨年正确), 不读系统当前时间。
   */
  function ymdToDays(ymd) {
    const n = Math.floor(num(ymd, 0));
    if (n < 10000101) return NaN;
    const y = Math.floor(n / 10000);
    const m = Math.floor(n / 100) % 100;
    const d = n % 100;
    if (m < 1 || m > 12 || d < 1 || d > 31) return NaN;
    return Math.floor(Date.UTC(y, m - 1, d) / DAY_MS);
  }

  function daysToYmd(days) {
    const dt = new Date(days * DAY_MS);
    return dt.getUTCFullYear() * 10000 + (dt.getUTCMonth() + 1) * 100 + dt.getUTCDate();
  }

  /** 默认标签: M月D日 (由 YYYYMMDD 直接拆, 免时区)。 */
  function defaultLabel(day) {
    const n = Math.floor(num(day, 0));
    return Math.floor(n / 100) % 100 + '月' + (n % 100) + '日';
  }

  /**
   * 按 added_day 倒序分组。返回 [{day, label, items}], 组内按 added_desc 排。
   * 参数化 today 与 formatDay: core 不读全局时间, 也不决定文案语言 ——
   * formatDay(day, { today }) 由视图注入 (i18n / 测试都能替换)。
   * 没有 added_day 的条目跳过 (无法归日; 排序列表里它们仍在, 只是不进分组视图)。
   */
  function groupByDay(items, opts) {
    const o = opts || {};
    const today = num(o.today, 0);
    const formatDay = typeof o.formatDay === 'function' ? o.formatDay : null;
    const groups = new Map();
    (items || []).forEach((it) => {
      const day = num(field(it, 'addedDay', 'added_day'), 0);
      if (!day) return;
      if (!groups.has(day)) groups.set(day, []);
      groups.get(day).push(it);
    });
    const todayDays = ymdToDays(today);
    const out = [];
    Array.from(groups.keys())
      .sort((a, b) => byNum(a, b, 'desc'))
      .forEach((day) => {
        const dayDays = ymdToDays(day);
        let label;
        if (day === today) label = '今天';
        else if (!Number.isNaN(todayDays) && !Number.isNaN(dayDays) && dayDays === todayDays - 1) label = '昨天';
        else label = formatDay ? String(formatDay(day, { today })) : defaultLabel(day);
        out.push({
          day,
          label,
          items: groups.get(day).slice().sort((a, b) => compare(a, b, 'added_desc')),
        });
      });
    return out;
  }

  /** 听歌式推荐分数: 原 priorityScore + 今日查过(+2000) + 用户喜好置顶/降权(±5000) */
  function isClickedToday(item, opts) {
    const o = opts || {};
    const now = num(o.now, 0);
    const lastAt = num(field(item, 'lastClickedAt', 'last_clicked_at'), 0);
    if (now > 0 && lastAt > 0 && (now - lastAt) <= DAY_MS && lastAt <= now) return true;
    const today = num(o.today, 0);
    const lastDay = num(field(item, 'lastClickedDay', 'last_clicked_day'), 0);
    if (today > 0 && lastDay > 0 && lastDay === today) return true;
    return false;
  }

  function recommendScore(word, opts) {
    const o = opts || {};
    const base = priorityScore(word);
    const todayBonus = isClickedToday(word, o) ? 2000 : 0;
    const prefs = o.prefs || {};
    const pref = prefs[lemmaOf(word).toLowerCase()];
    const prefBonus = pref === 'pin' ? 5000 : (pref === 'mute' ? -5000 : 0);
    return base + todayBonus + prefBonus;
  }

  /**
   * 听歌式每日流式小批队列 (默认 20 词):
   * 今日刚查过 > 近 7 天反复查 > 当前书到期复习; 长期冷词/降权词自动沉底。
   */
  function buildDailyStream(items, opts) {
    const o = opts || {};
    const limit = Math.max(1, Math.floor(num(o.limit, 20)));
    const list = (items || []).slice();
    list.sort((a, b) => {
      const r = byNum(recommendScore(a, o), recommendScore(b, o), 'desc');
      if (r) return r;
      return compare(a, b, 'reading_priority');
    });
    return list.slice(0, limit);
  }

  global.AiduWordSort = {
    SORTS,
    FILTERS,
    RECENT_CLICKS_CAP,
    CLICK_COUNT_CAP,
    priorityScore,
    isClickedToday,
    recommendScore,
    buildDailyStream,
    isDue,
    isStubborn,
    compare,
    sortItems,
    filterItems,
    groupByDay,
  };
})(typeof window !== 'undefined' ? window : globalThis);
