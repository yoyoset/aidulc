/**
 * services/offline_store.js —— 设备本地存储 (IndexedDB + 媒体 Blob) · Aidulc 2.0
 *
 * 为什么不用 Cache Storage / Service Worker: 全节点跑在 Tailscale 的 **http://** 内网,
 * 浏览器把非 localhost 的 http 当不安全上下文 —— SW 与 Cache API 都不可用 (实测按
 * 规范直接抛错)。所以离线书包一律用 IndexedDB 存, 音频存 ArrayBuffer, 播放时转
 * blob URL 交给 <audio>。
 *
 * P2-5 (2026-12-01) v2: 所有书包键按 **当前登录账户** 命名空间 (`uid|...`), 换账号不串缓存,
 * A 账户释放不影响 B; 新增 manifest 记录下载状态 (downloading/ready/partial/incomplete)
 * 与失败文件清单, 不再用"books 里有一行"当 ready。旧 v1 书包是共享键、无法判断归属,
 * 升级时一次性清空 (离线包是派生物, 可重新下载; 学习数据镜像在 kv, 不受影响)。
 *
 * 分级策略 (G11):
 *  - 学习数据 (生词/笔记/进度): 体积只有 MB 级, 登录后即全量镜像到 `kv`, 断网可背词;
 *  - 书包 (~45MB/本): 书架里显式「离线下载」才拉, 可单独「释放本机缓存」。
 */
(function (global) {
  'use strict';

  const DB_NAME = 'aidulc_offline_v1';
  // v3 (2026-12-01): 新增 word_events_mirror 镜像。升级回调**只 createObjectStore/索引**,
  // 绝不删已有 store —— 库里躺着还没回传的 Outbox (地铁里点了一整天的词) 和已下载的
  // 书包, 这两样都重建不了。v1→v2 那次清书包是例外, 属于"旧键无法判断归属"的迁移。
  const DB_VERSION = 3;
  const SEP = '|';
  let _db = null;

  function available() {
    try {
      return typeof indexedDB !== 'undefined' && !!indexedDB;
    } catch (_) {
      return false;
    }
  }

  /** 当前账户命名空间; 未登录时用 'me' (与旧数据/桌面单机一致)。 */
  function uid() {
    try {
      const u = global.AiduAuth && AiduAuth.user && AiduAuth.user();
      if (u && u.id) return u.id;
    } catch (_) { /* 忽略 */ }
    return 'me';
  }

  function open() {
    if (!available()) return Promise.reject(new Error('当前浏览器不支持离线存储'));
    if (_db) return Promise.resolve(_db);
    return new Promise((resolve, reject) => {
      const req = indexedDB.open(DB_NAME, DB_VERSION);
      req.onupgradeneeded = (ev) => {
        const db = req.result;
        if (!db.objectStoreNames.contains('kv')) db.createObjectStore('kv');
        if (!db.objectStoreNames.contains('outbox')) {
          db.createObjectStore('outbox', { keyPath: 'id', autoIncrement: true });
        }
        // v1 → v2: 书包/章节/媒体从共享键改为 uid 命名空间, 无法判断旧包归属,
        // 一次性丢弃 (可重新下载); 新库重建 + 新增 manifest。
        if ((ev && ev.oldVersion) < 2) {
          ['books', 'chapters', 'media'].forEach((name) => {
            if (db.objectStoreNames.contains(name)) db.deleteObjectStore(name);
          });
        }
        if (!db.objectStoreNames.contains('books')) {
          db.createObjectStore('books', { keyPath: 'key' });
        }
        if (!db.objectStoreNames.contains('chapters')) db.createObjectStore('chapters');
        if (!db.objectStoreNames.contains('media')) db.createObjectStore('media');
        if (!db.objectStoreNames.contains('manifest')) {
          db.createObjectStore('manifest', { keyPath: 'key' });
        }
        // v2 → v3: 只加这一张表, 已有 store 原样保留 (见 DB_VERSION 注释)。
        if (!db.objectStoreNames.contains('word_events_mirror')) {
          const events = db.createObjectStore('word_events_mirror', { keyPath: 'event_id' });
          // 复合索引供"本账户某语种某天"的统计/回溯读取; 拉取写入按 event_id 覆盖即可。
          events.createIndex('by_uid_lang_day', ['user_id', 'lang', 'day']);
        }
      };
      req.onsuccess = () => { _db = req.result; resolve(_db); };
      req.onerror = () => reject(req.error || new Error('打开离线库失败'));
    });
  }

  function tx(store, mode) {
    return open().then((db) => db.transaction(store, mode || 'readonly').objectStore(store));
  }

  function wrap(request) {
    return new Promise((resolve, reject) => {
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  }

  function doneTransaction(store) {
    return new Promise((resolve, reject) => {
      store.transaction.oncomplete = () => resolve();
      store.transaction.onerror = () => reject(store.transaction.error);
    });
  }

  function kvGet(key) {
    return tx('kv').then((s) => wrap(s.get(key)));
  }

  function kvSet(key, value) {
    return tx('kv', 'readwrite').then((s) => wrap(s.put(value, key)));
  }

  function kvDel(key) {
    return tx('kv', 'readwrite').then((s) => wrap(s.delete(key)));
  }

  /* ---------- Outbox (待回传队列, 全账户共用; 每条 data 自带身份) ---------- */

  function outboxAdd(op) {
    return tx('outbox', 'readwrite').then((s) => wrap(s.add(Object.assign({ at: Date.now() }, op))));
  }

  function outboxAll(userId) {
    return tx('outbox').then((s) => wrap(s.getAll())).then((rows) => {
      const list = rows || [];
      if (!userId) return list;
      return list.filter((op) => {
        if (op && op.user_id) return op.user_id === userId;
        return false;
      });
    });
  }

  function outboxCount(userId) {
    if (userId) {
      return outboxAll(userId).then((rows) => rows.length).catch(() => 0);
    }
    return tx('outbox').then((s) => wrap(s.count())).catch(() => 0);
  }

  function outboxRemove(ids) {
    const list = ids || [];
    if (!list.length) return Promise.resolve();
    return tx('outbox', 'readwrite').then((s) => {
      list.forEach((id) => s.delete(id));
      return new Promise((resolve, reject) => {
        s.transaction.oncomplete = () => resolve();
        s.transaction.onerror = () => reject(s.transaction.error);
      });
    });
  }

  /* ---------- 学习数据镜像 (断网可背词/看笔记) ---------- */

  function mirrorKey(userId, kind) {
    return 'mirror:' + userId + ':' + kind;
  }

  function saveMirror(userId, kind, rows) {
    return kvSet(mirrorKey(userId, kind), { rows: rows || [], at: Date.now() });
  }

  function loadMirror(userId, kind) {
    return kvGet(mirrorKey(userId, kind)).then((v) => (v && v.rows) || []);
  }

  /* ---------- 词事件镜像 (v3: word_events_mirror) ---------- */

  /**
   * 事件按 `event_id` 覆盖写 —— 拉取重放/同一页重拉天生幂等, 不会长出第二份。
   * 返回写入条数, 供调用方决定是否需要更新统计。
   */
  function wordEventsPut(rows) {
    const list = (rows || []).filter((r) => r && r.event_id);
    if (!list.length) return Promise.resolve(0);
    return tx('word_events_mirror', 'readwrite').then((s) => {
      list.forEach((r) => s.put(r));
      return doneTransaction(s).then(() => list.length);
    });
  }

  /**
   * 当前账户的事件 (按复合索引 [user_id, lang, day] 前缀扫)。
   * 上界用 `[uid, []]`: IndexedDB 的键序里"数组 > 字符串", 所以它大于任何
   * `[uid, 'en', 20261201]`, 又小于任何 uid 更大的键 —— 不用给语种/日期列兜底值。
   */
  function wordEventsAll(userId) {
    return tx('word_events_mirror')
      .then((s) => {
        const range = IDBKeyRange.bound([userId], [userId, []]);
        return wrap(s.index('by_uid_lang_day').getAll(range));
      })
      .then((rows) => rows || [])
      .catch(() => []);
  }

  /* ---------- 离线书包 (按 uid 命名空间) ---------- */

  function bookKey(id) { return [uid(), 'book', id].join(SEP); }
  function chapterKey(id, idx) { return [uid(), 'ch', id, idx].join(SEP); }
  function mediaKey(id, rel) { return [uid(), 'media', id, rel].join(SEP); }
  function packKey(id) { return 'bookpack:' + uid() + ':' + id; }
  function manifestKey(id) { return [uid(), 'manifest', id].join(SEP); }

  async function bookList() {
    const rows = await tx('books').then((s) => wrap(s.getAll())).then((r) => r || []);
    const me = uid();
    return rows.filter((b) => b.user_id === me);
  }

  function bookGet(id) {
    return tx('books').then((s) => wrap(s.get(bookKey(id))));
  }

  function chapterGet(id, idx) {
    return tx('chapters').then((s) => wrap(s.get(chapterKey(id, idx))));
  }

  function mediaGet(id, rel) {
    return tx('media').then((s) => wrap(s.get(mediaKey(id, rel))));
  }

  function manifestGet(id) {
    return tx('manifest').then((s) => wrap(s.get(manifestKey(id))));
  }

  function manifestPut(record) {
    return tx('manifest', 'readwrite').then((s) => {
      s.put(Object.assign({ updated_at: Date.now() }, record));
      return doneTransaction(s);
    });
  }

  async function bookRemove(id) {
    await tx('books', 'readwrite').then((s) => {
      s.delete(bookKey(id));
      return doneTransaction(s);
    });
    await kvDel(packKey(id)).catch(() => {});
    await tx('manifest', 'readwrite').then((s) => {
      s.delete(manifestKey(id));
      return doneTransaction(s);
    });
    // 章节/媒体按 `uid|ch|id|` / `uid|media|id|` 前缀删 (IndexedDB 没有前缀删除)
    const prefixes = {
      chapters: [uid(), 'ch', id].join(SEP) + SEP,
      media: [uid(), 'media', id].join(SEP) + SEP,
    };
    for (const store of Object.keys(prefixes)) {
      const keys = await tx(store).then((s) => wrap(s.getAllKeys()));
      const mine = (keys || []).filter((k) => String(k).indexOf(prefixes[store]) === 0);
      if (!mine.length) continue;
      await tx(store, 'readwrite').then((s) => {
        mine.forEach((k) => s.delete(k));
        return doneTransaction(s);
      });
    }
  }

  function authHeaders() {
    const t = global.AiduAuth && AiduAuth.token && AiduAuth.token();
    return t ? { Authorization: 'Bearer ' + t } : {};
  }

  /**
   * 下载整本书: `GET /api/v1/books/:id/bundle` → 章节/媒体/书头落库 +
   * manifest 状态。单文件失败不再"看起来成功": status=partial/incomplete,
   * 失败文件列进 manifest.failed, 详情抽屉据此提示。
   * 返回 {id, bytes, files, status, failed}。
   */
  /**
   * 下载前的空间闸门。阈值与文案在 core/storage_quota.js (有单测);
   * 这里只负责读 navigator.storage.estimate()。`force:true` 跳过 (给"我知道我在干什么")。
   */
  async function assertStorageRoom(force) {
    if (force) return;
    const nav = typeof navigator !== 'undefined' ? navigator : null;
    if (!nav || !nav.storage || typeof nav.storage.estimate !== 'function') return;
    let est = null;
    try {
      est = await nav.storage.estimate();
    } catch (_) {
      return; // 拿不到就不拦, 交给写入时的 QuotaExceeded 兜底
    }
    if (!global.AiduStorageQuota) return;
    const verdict = global.AiduStorageQuota.check(est && est.quota, est && est.usage);
    if (!verdict.ok) throw new Error(verdict.message);
  }

  async function downloadBook(id, opts, onProgress) {
    const me = uid();
    const options = opts || {};
    const q = options.audio ? '?audio=' + options.audio : '';
    const headers = authHeaders();
    // docs/04 §3.2 / CR-25: 下载前先看配额, 可用空间 < 200MB 直接拦下。
    // 不拦的结果是下到一半 IndexedDB 抛 QuotaExceeded, 留下 partial 包 + 用户以为"下好了"。
    await assertStorageRoom(options.force);
    await manifestPut({
      key: manifestKey(id), user_id: me, book_id: id,
      status: 'downloading', expected: 0, failed: [], bytes: 0,
      audio_variant: options.audio || 'opus', hash: '',
    });
    try {
      const res = await fetch('/api/v1/books/' + encodeURIComponent(id) + '/bundle' + q, { headers });
      if (res.status === 401) {
        if (global.AiduAuth && AiduAuth.clear) AiduAuth.clear();
        throw new Error('登录已过期，请重新登录');
      }
      if (!res.ok) throw new Error('下载离线包失败 (' + res.status + ')');
      const payload = await res.json();
      if (!payload || !payload.ok) throw new Error((payload && payload.error && payload.error.message) || '离线包格式不对');
      const bundle = payload.data || {};
      const bookpack = bundle.bookpack || {};
      const chapters = bookpack.chapters || [];

      for (let i = 0; i < chapters.length; i += 1) {
        await tx('chapters', 'readwrite').then((s) => wrap(s.put(chapters[i], chapterKey(id, i))));
      }
      // 书头 (不含 chapters) 供书架/阅读器离线打开
      const head = Object.assign({}, bookpack);
      delete head.chapters;
      await kvSet(packKey(id), { head: head, chapter_count: chapters.length });

      const files = bundle.files || [];
      let done = 0;
      let bytes = 0;
      const failed = [];
      for (const f of files) {
        try {
          const fr = await fetch(f.url, { headers });
          if (!fr.ok) { failed.push(f.path); done += 1; continue; }
          const blob = await fr.blob();
          await tx('media', 'readwrite').then((s) => wrap(s.put({ blob: blob, type: blob.type || '' }, mediaKey(id, f.path))));
          bytes += blob.size;
        } catch (_) {
          failed.push(f.path);
        }
        done += 1;
        if (onProgress) onProgress(done, files.length, bytes);
      }
      const status = failed.length === 0 ? 'ready' : (failed.length >= files.length ? 'incomplete' : 'partial');
      // P2-5a: 下载完整后裁掉上一版留下的旧媒体/多余章节 (换了译本路径/章节数变少时),
      // 避免旧文件永久占空间。只在 ready 时做 —— 部分失败时保留旧文件仍是可用的。
      if (status === 'ready') {
        await pruneUnlisted(id, files.map((f) => f.path), chapters.length);
      }
      if (failed.length < files.length) {
        await tx('books', 'readwrite').then((s) => {
          s.put({
            key: bookKey(id),
            user_id: me,
            id: id,
            title: bookpack.title || id,
            author: bookpack.author || '',
            source_language: bundle.source_language || 'en',
            tags: bundle.tags || [],
            content_sha256: bundle.content_sha256 || '',
            audio_variant: bundle.audio_variant || 'opus',
            total_bytes: bundle.total_bytes || 0,
            saved_at: Date.now(),
            chapters: chapters.length,
            downloaded_bytes: bytes,
            status: status,
          });
          return doneTransaction(s);
        });
      }
      await manifestPut({
        key: manifestKey(id), user_id: me, book_id: id, status: status,
        expected: files.length, failed: failed, bytes: bytes,
        audio_variant: bundle.audio_variant || 'opus',
        hash: bundle.content_sha256 || '',
      });
      return { id: id, bytes: bytes, files: files.length, status: status, failed: failed };
    } catch (e) {
      await manifestPut({
        key: manifestKey(id), user_id: me, book_id: id, status: 'incomplete',
        expected: 0, failed: [], bytes: 0,
        audio_variant: options.audio || 'opus', hash: '', error: String(e && e.message || e),
      }).catch(() => {});
      throw e;
    }
  }

  /** P2-5a: ready 后清理不再属于本书的媒体键与超出章节数的章节键。 */
  async function pruneUnlisted(id, keepFiles, chapterCount) {
    const keep = new Set(keepFiles || []);
    const mediaPrefix = [uid(), 'media', id].join(SEP) + SEP;
    const mediaKeys = await tx('media').then((s) => wrap(s.getAllKeys())).catch(() => []);
    const staleMedia = (mediaKeys || []).filter((k) => {
      const key = String(k);
      if (key.indexOf(mediaPrefix) !== 0) return false;
      return !keep.has(key.slice(mediaPrefix.length));
    });
    if (staleMedia.length) {
      await tx('media', 'readwrite').then((s) => {
        staleMedia.forEach((k) => s.delete(k));
        return doneTransaction(s);
      });
    }
    const chapterPrefix = [uid(), 'ch', id].join(SEP) + SEP;
    const chKeys = await tx('chapters').then((s) => wrap(s.getAllKeys())).catch(() => []);
    const staleCh = (chKeys || []).filter((k) => {
      const key = String(k);
      if (key.indexOf(chapterPrefix) !== 0) return false;
      const idx = Number(key.slice(chapterPrefix.length));
      return Number.isFinite(idx) && idx >= chapterCount;
    });
    if (staleCh.length) {
      await tx('chapters', 'readwrite').then((s) => {
        staleCh.forEach((k) => s.delete(k));
        return doneTransaction(s);
      });
    }
  }

  /** 离线打开用: 书头 + 章节序号 */
  async function bookpack(id) {
    const head = await kvGet(packKey(id));
    if (!head) return null;
    const meta = await bookGet(id);
    return { head: head.head, chapter_count: head.chapter_count, meta: meta };
  }

  /** P2-5: 离线打开需要和在线同形的 bookpack.chapters (标题/audioFile 决定能否播缓存音频)。
   *  章节元数据本来就在 chapters store 里, 按序号重组即可, 不额外占空间。 */
  async function bookpackWithChapters(id) {
    const head = await kvGet(packKey(id));
    if (!head) return null;
    const total = Number(head.chapter_count) || 0;
    const chapters = [];
    for (let i = 0; i < total; i += 1) {
      const ch = await chapterGet(id, i);
      chapters.push({
        title: (ch && ch.title) || ('第 ' + (i + 1) + ' 章'),
        audioFile: (ch && (ch.audioFile || ch.audio_file)) || '',
      });
    }
    const pack = Object.assign({}, head.head, { chapters });
    return { bookpack: pack, chapter_count: total, meta: await bookGet(id) };
  }

  async function chapterJson(id, idx) {
    return chapterGet(id, idx);
  }

  /** 音频离线播放: ArrayBuffer → blob URL (调用方负责 revoke) */
  async function audioUrl(id, rel) {
    const item = await mediaGet(id, rel);
    if (!item || !item.blob) return null;
    return URL.createObjectURL(item.blob);
  }

  /** P1-3: 是否已缓存这个媒体文件 (不改状态, 供播放器决定走缓存还是网络) */
  async function hasMedia(id, rel) {
    if (!id || !rel) return false;
    const item = await mediaGet(id, rel);
    return !!(item && item.blob);
  }

  /** P1-3: 预取下一章音频。已缓存/离线/失败都只是返回 false, 不抛错,
   *  不阻断当前播放 —— 预取是增强, 不是前置条件。 */
  async function prefetchMedia(id, rel, url) {
    if (!available() || !id || !rel || !url) return false;
    if (await hasMedia(id, rel)) return true;
    try {
      const res = await fetch(url, { headers: authHeaders() });
      if (!res.ok) return false;
      const blob = await res.blob();
      await tx('media', 'readwrite').then((s) => wrap(s.put({ blob: blob, type: blob.type || '' }, mediaKey(id, rel))));
      return true;
    } catch (_) {
      return false;
    }
  }

  async function mediaObjectUrl(id, rel) {
    return audioUrl(id, rel);
  }

  /** 当前账户已缓存书单 (含 manifest 状态; 旧记录无 manifest 时按 ready 兼容)。 */
  async function stats() {
    const books = await bookList();
    const out = [];
    for (const b of books) {
      const m = await manifestGet(b.id).catch(() => null);
      const hash = (m && m.hash) || b.content_sha256 || '';
      const status = (m && m.status) || b.status || 'ready';
      out.push({
        id: b.id,
        title: b.title,
        bytes: b.downloaded_bytes || (m && m.bytes) || 0,
        saved_at: b.saved_at,
        content_sha256: hash,
        audio_variant: b.audio_variant || 'opus',
        status: status,
        failed: (m && m.failed) || [],
        expected: (m && m.expected) || 0,
      });
    }
    return out;
  }

  async function offlineStatus(id) {
    const m = await manifestGet(id).catch(() => null);
    return m ? m.status : 'none';
  }

  global.AiduOffline = {
    available,
    uid,
    kvGet,
    kvSet,
    kvDel,
    outboxAdd,
    outboxAll,
    outboxCount,
    outboxRemove,
    saveMirror,
    loadMirror,
    wordEventsPut,
    wordEventsAll,
    downloadBook,
    bookList,
    bookGet,
    bookRemove,
    bookpack,
    bookpackWithChapters,
    chapterJson,
    audioUrl,
    mediaObjectUrl,
    hasMedia,
    prefetchMedia,
    stats,
    offlineStatus,
  };
})(window);
