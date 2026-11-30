/**
 * services/offline_store.js —— 设备本地存储 (IndexedDB + 媒体 Blob) · Aidulc 2.0
 *
 * 为什么不用 Cache Storage / Service Worker: 全节点跑在 Tailscale 的 **http://** 内网,
 * 浏览器把非 localhost 的 http 当不安全上下文 —— SW 与 Cache API 都不可用 (实测按
 * 规范直接抛错)。所以离线书包一律用 IndexedDB 存, 音频存 ArrayBuffer, 播放时转
 * blob URL 交给 <audio>。
 *
 * 分级策略 (G11):
 *  - 学习数据 (生词/笔记/进度): 体积只有 MB 级, 登录后即全量镜像到 `kv`, 断网可背词;
 *  - 书包 (~45MB/本): 书架里显式「离线下载」才拉, 可单独「释放本机缓存」。
 */
(function (global) {
  'use strict';

  const DB_NAME = 'aidulc_offline_v1';
  const DB_VERSION = 1;
  let _db = null;

  function available() {
    try {
      return typeof indexedDB !== 'undefined' && !!indexedDB;
    } catch (_) {
      return false;
    }
  }

  function open() {
    if (!available()) return Promise.reject(new Error('当前浏览器不支持离线存储'));
    if (_db) return Promise.resolve(_db);
    return new Promise((resolve, reject) => {
      const req = indexedDB.open(DB_NAME, DB_VERSION);
      req.onupgradeneeded = () => {
        const db = req.result;
        if (!db.objectStoreNames.contains('kv')) db.createObjectStore('kv');
        if (!db.objectStoreNames.contains('books')) db.createObjectStore('books', { keyPath: 'id' });
        if (!db.objectStoreNames.contains('chapters')) db.createObjectStore('chapters');
        if (!db.objectStoreNames.contains('media')) db.createObjectStore('media');
        if (!db.objectStoreNames.contains('outbox')) {
          db.createObjectStore('outbox', { keyPath: 'id', autoIncrement: true });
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

  function kvGet(key) {
    return tx('kv').then((s) => wrap(s.get(key)));
  }

  function kvSet(key, value) {
    return tx('kv', 'readwrite').then((s) => wrap(s.put(value, key)));
  }

  function kvDel(key) {
    return tx('kv', 'readwrite').then((s) => wrap(s.delete(key)));
  }

  /* ---------- Outbox (待回传队列) ---------- */

  function outboxAdd(op) {
    return tx('outbox', 'readwrite').then((s) => wrap(s.add(Object.assign({ at: Date.now() }, op))));
  }

  function outboxAll() {
    return tx('outbox').then((s) => wrap(s.getAll())).then((rows) => rows || []);
  }

  function outboxCount() {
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

  /* ---------- 离线书包 ---------- */

  function bookList() {
    return tx('books').then((s) => wrap(s.getAll())).then((rows) => rows || []);
  }

  function bookGet(id) {
    return tx('books').then((s) => wrap(s.get(id)));
  }

  function chapterKey(id, idx) { return id + ':' + idx; }
  function mediaKey(id, rel) { return id + ':' + rel; }

  function chapterGet(id, idx) {
    return tx('chapters').then((s) => wrap(s.get(chapterKey(id, idx))));
  }

  function mediaGet(id, rel) {
    return tx('media').then((s) => wrap(s.get(mediaKey(id, rel))));
  }

  async function bookRemove(id) {
    const db = await open();
    await tx('books', 'readwrite').then((s) => wrap(s.delete(id)));
    // P2-5: 释放必须清掉 bookpack:<id>, 否则下次 bookpack() 仍命中、书“删了还在”。
    await kvDel('bookpack:' + id).catch(() => {});
    // 章节/媒体按前缀删 (IndexedDB 没有前缀删除, 遍历一次)
    for (const store of ['chapters', 'media']) {
      const keys = await tx(store).then((s) => wrap(s.getAllKeys()));
      const mine = (keys || []).filter((k) => String(k).indexOf(id + ':') === 0);
      if (!mine.length) continue;
      await tx(store, 'readwrite').then((s) => {
        mine.forEach((k) => s.delete(k));
        return new Promise((resolve, reject) => {
          s.transaction.oncomplete = () => resolve();
          s.transaction.onerror = () => reject(s.transaction.error);
        });
      });
    }
    void db;
  }

  function authHeaders() {
    const t = global.AiduAuth && AiduAuth.token && AiduAuth.token();
    return t ? { Authorization: 'Bearer ' + t } : {};
  }

  /**
   * 下载整本书: `GET /api/v1/books/:id/bundle` (bookpack + 文件清单) →
   * 章节拆进 chapters, 音频/封面存 media, 书本元数据存 books。
   * `opts.audio`: 'aac' | 'opus' (iOS 15/16 选 aac)。
   * 返回 {id, bytes}。
   */
  async function downloadBook(id, opts, onProgress) {
    const options = opts || {};
    const q = options.audio ? '?audio=' + options.audio : '';
    const headers = authHeaders();
    const res = await fetch('/api/v1/books/' + encodeURIComponent(id) + '/bundle' + q, { headers });
    if (!res.ok) throw new Error('下载离线包失败 (' + res.status + ')');
    const payload = await res.json();
    if (!payload || !payload.ok) throw new Error((payload && payload.error && payload.error.message) || '离线包格式不对');
    const bundle = payload.data || {};
    const bookpack = bundle.bookpack || {};
    const chapters = bookpack.chapters || [];

    await tx('books', 'readwrite').then((s) =>
      wrap(s.put({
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
      }))
    );

    for (let i = 0; i < chapters.length; i += 1) {
      await tx('chapters', 'readwrite').then((s) => wrap(s.put(chapters[i], chapterKey(id, i))));
    }
    // 书头 (不含 chapters) 供书架/阅读器离线打开
    const head = Object.assign({}, bookpack);
    delete head.chapters;
    await kvSet('bookpack:' + id, { head: head, chapter_count: chapters.length });

    const files = bundle.files || [];
    let done = 0;
    let bytes = 0;
    for (const f of files) {
      try {
        const fr = await fetch(f.url, { headers });
        if (!fr.ok) continue;
        const blob = await fr.blob();
        await tx('media', 'readwrite').then((s) =>
          wrap(s.put({ blob: blob, type: blob.type || '' }, mediaKey(id, f.path)))
        );
        bytes += blob.size;
      } catch (_) {
        // 单个文件失败不阻断整本: 阅读器会按需再拉
      }
      done += 1;
      if (onProgress) onProgress(done, files.length, bytes);
    }
    await tx('books', 'readwrite').then((s) => wrap(s.put({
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
    })));
    return { id: id, bytes: bytes, files: files.length };
  }

  /** 离线打开用: 书头 + 章节序号 */
  async function bookpack(id) {
    const head = await kvGet('bookpack:' + id);
    if (!head) return null;
    const meta = await bookGet(id);
    return { head: head.head, chapter_count: head.chapter_count, meta: meta };
  }

  /** P2-5: 离线打开需要和在线同形的 bookpack.chapters (标题/audioFile 决定能否播缓存音频)。
   *  章节元数据本来就在 chapters store 里, 按序号重组即可, 不额外占空间。 */
  async function bookpackWithChapters(id) {
    const head = await kvGet('bookpack:' + id);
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
      await tx('media', 'readwrite').then((s) =>
        wrap(s.put({ blob: blob, type: blob.type || '' }, mediaKey(id, rel)))
      );
      return true;
    } catch (_) {
      return false;
    }
  }

  async function mediaObjectUrl(id, rel) {
    return audioUrl(id, rel);
  }

  async function stats() {
    const books = await bookList();
    return books.map((b) => ({
      id: b.id,
      title: b.title,
      bytes: b.downloaded_bytes || 0,
      saved_at: b.saved_at,
      content_sha256: b.content_sha256 || '',
      audio_variant: b.audio_variant || 'opus',
    }));
  }

  global.AiduOffline = {
    available,
    kvGet,
    kvSet,
    kvDel,
    outboxAdd,
    outboxAll,
    outboxCount,
    outboxRemove,
    saveMirror,
    loadMirror,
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
  };
})(window);
