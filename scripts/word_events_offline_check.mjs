/**
 * scripts/word_events_offline_check.mjs —— IndexedDB v3 词事件镜像的真实浏览器验证
 *
 * 为什么单独一条: `sync_outbox_core` 的纯函数测试证明不了 IndexedDB 升级真的没清库、
 * 复合索引真的能按账户扫。这里用真实 Chrome + 真实 IndexedDB (file:// 加载前端), 验证:
 *   1) 库版本 = 3, 且 v2 的 books/outbox 等 store 仍在 (升级只加不删);
 *   2) word_events_mirror 按 event_id 覆盖 (重放不长第二份);
 *   3) by_uid_lang_day 前缀扫只返回本账户事件。
 * 用法: node scripts/word_events_offline_check.mjs   (与 P3 一样是手动验收, 不进 check.ps1)
 */
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch } from './cdp_client.mjs';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const INDEX = 'file:///' + join(ROOT, 'reader', 'index.html').replace(/\\/g, '/');

const browser = await launch();
try {
  const page = await browser.page({ width: 800, height: 900, dpr: 1, mobile: false });
  await page.goto(INDEX, '!!window.AiduOffline');
  const out = await page.eval(`(async () => {
    const put = await AiduOffline.wordEventsPut([
      { event_id: 'e2e-1', user_id: 'me', lang: 'en', lemma: 'bank', day: 20261201, created_at: 1 },
      { event_id: 'e2e-2', user_id: 'me', lang: 'en', lemma: 'shore', day: 20261201, created_at: 2 },
      { event_id: 'other-1', user_id: 'kid', lang: 'en', lemma: 'bank', day: 20261201, created_at: 3 },
    ]);
    // 覆盖写: 同 event_id 再来一次不应变成 4 条
    await AiduOffline.wordEventsPut([
      { event_id: 'e2e-1', user_id: 'me', lang: 'en', lemma: 'bank', day: 20261201, created_at: 9 },
    ]);
    const mine = await AiduOffline.wordEventsAll('me');
    // H-13: 验证 Outbox 入队 word_event -> groupOps 组装成 /api/v1/sync word_events 批
    await AiduOffline.outboxAdd({
      kind: 'word_event',
      data: { event_id: 'e2e-out-1', lang: 'en', lemma: 'bank', event_type: 'lookup', created_at: 100 },
    });
    const outbox = await AiduOffline.outboxAll();
    const grouped = AiduSyncOutboxCore.groupOps(outbox);
    const sorted = AiduWordSort.sortItems([
      { lemma: 'low', priority_score: 10, last_clicked_at: 1, created_at: 1 },
      { lemma: 'high', priority_score: 1000, last_clicked_at: 1, created_at: 1 },
    ], 'reading_priority', Date.now());
    const dbs = await indexedDB.databases();
    const db = dbs.find((d) => d.name === 'aidulc_offline_v1') || {};
    const raw = await new Promise((resolve) => {
      const rq = indexedDB.open('aidulc_offline_v1');
      rq.onsuccess = () => {
        const d = rq.result;
        const names = Array.from(d.objectStoreNames);
        d.close();
        resolve(names);
      };
      rq.onerror = () => resolve([]);
    });
    return {
      dbVersion: db.version || 0,
      stores: raw,
      written: put,
      mineCount: mine.length,
      mineIds: mine.map((r) => r.event_id).sort(),
      replayCreatedAt: (mine.find((r) => r.event_id === 'e2e-1') || {}).created_at,
      outboxGroupedCount: (grouped.word_events || []).length,
      offlineSortedTop: sorted[0] && sorted[0].lemma,
    };
  })()`);
  await page.close();

  const errors = [];
  if (out.dbVersion !== 3) errors.push('库版本不是 3: ' + out.dbVersion);
  for (const s of ['kv', 'outbox', 'books', 'chapters', 'media', 'manifest', 'word_events_mirror']) {
    if (!out.stores.includes(s)) errors.push('升级后丢了 store: ' + s);
  }
  if (out.mineCount !== 2) errors.push('本账户事件数应为 2, 实际 ' + out.mineCount);
  if (out.replayCreatedAt !== 9) errors.push('同 event_id 重放未覆盖, created_at=' + out.replayCreatedAt);
  if (out.mineIds.join(',') !== 'e2e-1,e2e-2') errors.push('账户隔离失败: ' + out.mineIds.join(','));
  if (out.outboxGroupedCount < 1) errors.push('Outbox word_event 未进入 /api/v1/sync 批');
  if (out.offlineSortedTop !== 'high') errors.push('离线排序结果不对: ' + out.offlineSortedTop);

  console.log(JSON.stringify(out, null, 2));
  if (errors.length) {
    errors.forEach((e) => console.error('FAIL ' + e));
    process.exitCode = 1;
  } else {
    console.log('OK: IndexedDB v3 只加不减; 事件镜像按 event_id 幂等; 账户前缀隔离正确');
  }
} finally {
  await browser.close();
}
