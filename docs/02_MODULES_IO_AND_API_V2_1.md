<!-- 由 aidulc-v2.1.4-docs 设计包 (docx) 原样转换, 是 2.1 的权威规范。
     改动规则见 docs/05_IMPLEMENTATION_WBS_V2_1.md; 视觉稿在 design/mockups/。 -->

# Aidulc 2.1 全模块进口、出口与 API 详尽契约规范
版本：v2.1.4（2026-12-01 · 终版定稿） 定位：全系统 12 个高内聚模块（服务端 6 个、前端 4 个、制片端 2 个）的唯一工程接口规格书。所有请求体、响应体、状态码、幂等键与数据所有权均写死，小模型无需猜测即可直接照抄编码。
## 一、全局 API 协议公约（所有 /api/v1/* 统一遵守）
### 1.1 通用响应信封
成功：{ "ok": true, "data": { ... } }
失败：{ "ok": false, "error": { "code": "<ERROR_CODE>", "message": "<中文可读文案>", "detail": {} } }
### 1.2 标准错误码与 HTTP 状态映射

| HTTP 状态 | error.code | 触发条件 | 客户端确定性处理 |
|---|---|---|---|
| 400 | BAD_REQUEST | 必填参数缺失、枚举值非法、超长度上限 | 显示 error.message，禁止重试 |
| 401 | AUTH_REQUIRED | 未登录、Session 失效或被吊销 | 清空本地 token，跳转 #/login |
| 403 | SETUP_REQUIRED | 首次启动尚未建管理员 | 强制跳转 #/setup |
| 403 | FORBIDDEN | 角色越权（如 user 调 /admin/*） | 提示无权限并回退 |
| 404 | NOT_FOUND | 资源不存在或当前账户不可见 | 统一提示“未找到”，不暴露存在性 |
| 409 | CONFLICT | 唯一键冲突（如用户名已存在） | 提示冲突并保留输入 |
| 413 | PAYLOAD_TOO_LARGE | 单次同步批次 > 500 条或上传包超限 | 分片重试或提示体积超限 |
| 500 | INTERNAL | 数据库/IO 内部异常 | 同步项标记 retry，退避重试 |

### 1.3 鉴权与身份铁律
传输方式：Authorization: Bearer <token> 或 Cookie: aidulc_session=<token>。
角色枚举：public、user、admin、ingest。
铁律：所有 user 接口的 user_id 仅来自 Session，任何请求体/Query 中的 userId 一律丢弃。
## 二、服务端六大核心模块（src-tauri/src/）
### M1 · 认证与账户域（Auth & Identity）
代码映射：server/auth.rs、server/auth_http.rs、store/users_repo.rs、store/sessions_repo.rs、domain/auth_hash.rs
负责内容：首次建管、登录/登出、PBKDF2-HMAC-SHA256 口令校验、个人资料与偏好、管理员成员 CRUD。
进口：/api/v1/bootstrap、/api/v1/auth/*、/api/v1/me、/api/v1/admin/users*；CLI aidulc-server reset-admin <pwd>。
出口：写入 users、sessions；向所有请求注入 Principal { user_id, role, languages, target_lang, allowed_tags }；改密/删人时吊销该用户全部 sessions。

| Method & Path | 权限 | 请求参数 / Body | 响应 data |
|---|---|---|---|
| GET /api/v1/bootstrap | public | 无 | { initialized: bool, server_version: "2.1.4", schema_version: 43, users: [{ id, username, name, role, pin_less }] } |
| POST /api/v1/auth/setup | public（仅未初始化） | { username, name, password } | { token, user: UserDTO }（已初始化返回 403） |
| POST /api/v1/auth/login | public | { username, password } | { token, expires_at, user: UserDTO, capabilities: { modules: ["books","words","reader","me", ...] } } |
| POST /api/v1/auth/logout | user | 无 | { logged_out: true } |
| GET /api/v1/me | user | 无 | { id, username, name, role, languages, target_lang, allowed_tags, reader_prefs } |
| PATCH /api/v1/me | user | { name?, password?, current_password?, target_lang?, reader_prefs? } | 更新后的 UserDTO |
| GET /api/v1/admin/users | admin | 无 | { users: [UserAdminDTO] } |
| POST /api/v1/admin/users | admin | { username, name, password, role, languages, target_lang, allowed_tags, pin_less } | { user: UserAdminDTO } |
| PATCH /api/v1/admin/users/:id | admin | { name?, role?, languages?, target_lang?, allowed_tags?, pin_less?, reset_password? } | { user: UserAdminDTO } |
| DELETE /api/v1/admin/users/:id | admin | 无 | { deleted: true }（禁止删最后一个 admin，返回 400） |

### M2 · 书库资产与目录域（Book Catalog & Media）
代码映射：application/catalog_service.rs、application/library_asset_service.rs、server/v1_catalog.rs、server/v1_books.rs、server/v1_admin_books.rs、server/media.rs、store/editions_repo.rs
负责内容：按账户权限过滤书单、单书详情 DTO、离线下载清单、流式媒体读取、管理员批量标签、流式导出、安全删书。
进口：/api/v1/catalog、/api/v1/books/:id*、/api/books/:id/media/*、/api/v1/admin/books*、/api/v1/admin/book-tags。
出口：写入 editions；删书仅清 reading_state / reading_daily / reading_sessions / timing_offsets（严禁删 vocab / word_events / highlights）；发 SSE library-changed { reason, book_ids }。

| Method & Path | 权限 | 请求参数 / Body | 响应 data |
|---|---|---|---|
| GET /api/v1/catalog | user | 无 | { books: [CatalogBookDTO] }（含 id, book_key, title, author, source_language, target_language, tags, cover_url, chapter_count, sentence_count, audio_seconds, pack_size_bytes, content_sha256, aac_status, progress: { chapter, sentence_index, percent, last_opened_at }；禁含 pack_dir） |
| GET /api/v1/books/:id | user | 无 | BookDetailDTO（含章节目录摘要；不可见返 404） |
| GET /api/v1/books/:id/bundle | user | ?audio=opus|aac | { book_id, content_sha256, has_bundled_aac, files: [{ rel_path, url, size_bytes, required, kind }] } |
| GET /api/books/:id/media/*rel | user | Range Header | 二进制流（206 + ETag；先检 can_view_book） |
| GET /api/v1/admin/book-tags | admin | 无 | { tags: [{ name, book_count }] } |
| POST /api/v1/admin/books/batch-tags | admin | { operation_id, book_ids, mode: "add"|"remove"|"replace", tags } | { updated_count, affected_book_ids, visibility_warnings } |
| GET /api/v1/admin/books/:id/export | admin | 无 | application/zip 流式下载（1MB 分块） |
| DELETE /api/v1/admin/books/:id | admin | 无 | { deleted: true, files_removed: bool, cleanup_errors: [] } |

### M3 · 纯词库与点击排序统计域（Word Library & Click-Driven Queue · 2.1 核心）
代码映射：application/word_library_service.rs（新增）、application/word_stats_service.rs（新增）、server/v1_words.rs（新增）、store/vocab_repo.rs、store/word_events_repo.rs（新增）、domain/srs.rs
负责内容：纯词库 CRUD（无歌单）、记录阅读与复习点击事件、按「当前在读书 + 点击频次/近因」计算背词排序队列、输出多维点击频次统计、SRS 评分与 Anki CSV 导出。
不负责：不建歌单、不调外部 LLM（交由 M5）。
进口：/api/v1/words*、/api/v1/word-events、/api/v1/word-stats/overview；M4 同步回传离线 word_events。
出口：写入 vocab（vocab_repo）、word_events（word_events_repo）、sync_tombstones（删词时）。
#### M3 详尽 API 清单

| Method & Path | 权限 | 请求参数 / Body | 响应 data |
|---|---|---|---|
| GET /api/v1/words | user | ?lang=en&sort=reading_priority|click_desc|added_desc|due_asc&filter=all|current_book|today|stubborn&book_key=&day=&q=&offset=0&limit=50 | { current_book_key, current_book_title, total, items: [WordItemDTO] } |
| POST /api/v1/words | user | { lang, lemma, source_book_key?, source_book_title?, example_sentence?, brief_def?, phonetic? } | { word: WordItemDTO, created: bool }（自动回填该词在 word_events 中的历史点击次数并记一条 manual_add） |
| PATCH /api/v1/words/:lang/:lemma | user | { brief_def?, note?, srs_stage? } | { word: WordItemDTO } |
| DELETE /api/v1/words/:lang/:lemma | user | 无 | { deleted: true, tombstone_at } |
| POST /api/v1/word-events | user | { events: [{ event_id, lang, lemma, event_type, book_key, chapter, day, created_at }] }（单批上限 200 条） | { results: [{ event_id, status: "accepted"|"duplicate"|"rejected" }], nudge_promote: [{ lemma, recent_clicks_14d }] } |
| GET /api/v1/word-stats/overview | user | ?lang=en&range=7d|30d|all | { current_book_key, current_book_title, total_words, added_today, clicks_today, due_count, mastered_count, daily_series: [{ day, added, clicks, plays, reviews }], top_clicked: [WordItemDTO], stubborn_words: [WordItemDTO], by_book: [{ book_key, book_title, word_count, click_count }] } |
| GET /api/v1/words/export.csv | user | ?lang=en&filter=all | text/csv; charset=utf-8（Anki 兼容列：lemma,phonetic,brief_def,example_sentence,book_title,click_count） |

WordItemDTO 精确字段定义：
{
"lemma": "serendipity",
"lang": "en",
"phonetic": "/ˌserənˈdɪpəti/",
"brief_def": "n. 意外发现珍奇事物的运气",
"example_sentence": "Finding this book was pure serendipity.",
"source_book_key": "bk_winn_dixie",
"source_book_title": "Because of Winn-Dixie",
"added_day": 20261130,
"created_at": 1764550000000,
"click_count": 7,
"recent_clicks_7d": 4,
"play_count": 3,
"last_clicked_at": 1764553600000,
"in_current_book": true,
"priority_score": 1470,
"srs_stage": "learning",
"next_review": 1764636400000,
"ease_factor": 2.3
}

### M4 · 阅读与多端同步引擎域（Reading & Sync Engine）
代码映射：application/sync_v2_service.rs、domain/sync_merge.rs、server/v1_sync.rs、store/reading_repo.rs、store/reading_sessions_repo.rs、store/highlights_repo.rs、store/sync_tombstones_repo.rs
进口：GET /api/v1/sync、POST /api/v1/sync。
出口：按表调用各自唯一 Repo 写入，返回逐项 results[] 与 entity_cursors。
GET /api/v1/sync（user）
Query：reading_since=0&vocab_since=0&events_since=0&highlights_since=0&tombstones_since=0&limit=500
冷启动防爆窗口（B2）：word_events 仅同步最近 30 天（created_at >= now - 30 * 86400 * 1000），足够前端本地计算 recent_clicks_7d 与 30 天曲线；超 30 天历史事件仅存服务端按需供 /occurrences 与 range=all 查询。
Response data：{ server_time, has_more, entity_cursors: { reading, vocab, events, highlights, tombstones }, reading: [], vocab: [], word_events: [], highlights: [], tombstones: [] }
POST /api/v1/sync（user）
Body：{ reading: [], reading_sessions: [], vocab: [], word_events: [], highlights: [], vocab_deletes: [], highlight_deletes: [] }（每项必带 client_id；word_events 必带 event_id；reading_sessions 必带 session_id）
Response data：{ results: [{ client_id, status: "accepted"|"rejected"|"retry", code, message }], server_time }
### M5 · 在线 AI 与多语种词典域（Dictionary & AI Assist）
代码映射：server/v1_study.rs、infrastructure/online_client.rs、store/dict_repo.rs
进口：POST /api/v1/dict/lookup、POST /api/v1/study/analyze、/api/v1/admin/ai-config。
出口：写入 dictionary、/data/secrets.json（0600）；返回带 source: "personal"|"base_dict"|"server_ai" 的释义 DTO。

| Method & Path | 权限 | 请求 Body | 响应 data |
|---|---|---|---|
| POST /api/v1/dict/lookup | user | { word, source_lang, target_lang, context_sentence?, force_ai?: false } | { lemma, phonetic, pos, brief_def, detailed_defs, examples, source, audio_tts_lang } |
| POST /api/v1/study/analyze | user | { selected_text, context_sentence, source_lang, target_lang, mode: "idiom"|"grammar"|"native_usage" } | { explanation_md, key_patterns, similar_expressions, source: "server_ai" } |
| GET /api/v1/admin/ai-config | admin | 无 | { endpoint, model, has_api_key: bool, dict_sources } |
| PATCH /api/v1/admin/ai-config | admin | { endpoint?, model?, api_key? } | { updated: true, has_api_key: bool } |

### M6 · 备料接入与运维管理域（Prep Hub, Ingest & Ops）
代码映射：application/book_ingest_service.rs、application/library_storage_service.rs、server/v1_books.rs、server/v1_admin.rs、server/v1_prep_hub.rs（新增）、store/prep_ops_repo.rs（新增）
进口：制片端 manifest / push / heartbeat；管理台 prep/overview / import-zip / ingest-keys / storage / backup。
出口：写入 prep_nodes、ingest_logs、editions（经 book_ingest_service）、sessions；发 SSE prep-node-changed、library-changed。

| Method & Path | 权限 | 请求参数 / Body | 响应 data |
|---|---|---|---|
| GET /api/v1/books/manifest | ingest / admin | 无 | { books: [{ origin_id, title, source_language, target_language, tags, content_sha256, updated_at }] } |
| PUT /api/v1/books/:origin_id | ingest / admin | application/zip + Headers X-Source-Language, X-Target-Language, X-Book-Tags, X-Prep-Node-Id | { book_id, origin_id, action: "created"|"updated", merged_tags, pack_size_bytes } |
| POST /api/v1/prep/heartbeat | ingest / admin | { node_id, name, platform, host_hint, status, current_job_title?, current_stage?, progress_pct? } | { ack: true, server_time }（>60s 无心跳自动判 offline） |
| GET /api/v1/admin/prep/overview | admin | 无 | { nodes: [PrepNodeDTO], recent_logs: [IngestLogDTO], launch_uri_template, colab_url, active_ingest_keys_count } |
| POST /api/v1/admin/books/import-zip | admin | multipart/form-data（file） | { book_id, title, pack_size_bytes } |
| GET / POST / DELETE /api/v1/admin/ingest-keys | admin | POST: { label } | 创建仅返回一次明文 token；列表仅返回元数据 |
| GET /api/v1/admin/storage | admin | ?refresh=false | { disk_total_bytes, disk_free_bytes, disk_free_known, packs_total_bytes, db_bytes, shared_pack_dirs, books } |
| GET /api/v1/admin/backup/sqlite | admin | 无 | application/octet-stream（VACUUM INTO 热备） |

## 三、前端四大模块与制片端两大模块 I/O 边界

| 模块 | 代码目录 | 进口（Inputs） | 出口（Outputs / Side Effects） |
|---|---|---|---|
| F1 壳层与防错层 | reader/main.js, views/shell_view.js, core/overlay_manager.js, core/viewport_guard.js, services/* | Hash 路由、登录态、SSE、网络事件、visualViewport | 路由分发、全局浮层互斥与清场、IndexedDB v3 读写、aidulc:sync-state |
| F2 书库与播放器 | views/bookshelf_view.js, views/library/*, views/reader_view.js, views/reader/* | M2 catalog/bundle/media、M4 进度、用户手势与 MediaSession | Outbox 写 reading / reading_session / highlight / word_events(lookup, audio_play, shadow_read)；本地存设备延迟 |
| F3 纯词库与背词台 | views/words/*（words_hub_view, word_stats_bar, word_runner_view, notes_panel）, core/word_sort_core.js | M3 words / word-stats、IndexedDB 离线词库镜像 | Outbox 写 word_events(audio_play, review_*) 与 vocab SRS 状态；驱动 TTS 连续听词与翻卡 |
| F4 管理中枢与备料中心 | views/dashboard/*（含 prep_hub_mgr.js） | 仅 admin；消费 /api/v1/admin/* 与 SSE prep-node-changed | 唤起 aidulc-prep://、跳转 Colab、上传 zip、管理书库/成员/AI/热备 |
| P1 本地 Prep Studio | src-tauri/src/main.rs, reader/views/prep/*, prep/ | 双击或 aidulc-prep://open?server=... 唤起、拖入原书、调 manifest 查重 | 每 20s 发 heartbeat、完成调 PUT /books/:origin_id；零个人学习数据 |
| P2 Colab 制片器 | colab/aidulc_prep_colab.ipynb | 粘贴来自 Web 备料中心的 SERVER_URL / INGEST_KEY / TAGS + 原书 | 查重 → 跑 prep/ → PUT /books/:origin_id |

## 四、v2.1.2 补盲增量 API 契约（多语境回溯与随手精读短文）

| 所属模块 | Method & Path | 权限 | 请求参数 / Body | 响应 data |
|---|---|---|---|---|
| M3 词库域 | GET /api/v1/words/:lang/:lemma/occurrences | user | ?limit=5 | { lemma, occurrences: [{ event_id, surface_form, context_sentence, book_key, book_title, chapter, day, created_at }] }（按 created_at DESC 去重返回最近 N 处不同原句，支撑熟词僻义对照与一键跳回原书） |
| M6 备料接入域 | POST /api/v1/admin/articles/quick-import | admin | { title, source_language: "en", target_language: "zh-CN", raw_text, tags?: ["短文"], auto_translate?: true } | { book_id, origin_id, sentence_count, tags }（按标准单章 bookpack 落盘，自动切句、可选调服务端 AI 逐句生成译文，直接进入书库供精读/跟读/TTS 听读） |
| M4 同步域 | POST /api/v1/sync（reading_sessions 项） | user | 新增可选字段 mode: "read" | "shadow" | "listen"（旧客户端缺省为 "read"） | 响应不变；GET /api/v1/word-stats/overview 同步返回 study_time_today_ms: { read, shadow, listen } 与 streak_days（连续学习天数） |

## 五、全 12 模块内部执行流水线、核心数据结构与必测用例矩阵（小模型零猜测实施细则）
本节将前文接口契约进一步下沉到模块内部实现层。小级别模型实施任意模块时，直接对照下表的「内部步骤 → 数据结构 → 边界降级 → 必测用例」逐行编码即可。
### 5.1 服务端六大模块（M1～M6）内部实施细则

| 模块 | 内部执行流水线（进口 → 落库 → 出口） | 核心数据结构（Rust Struct 约束） | 边界异常与必测用例（Mandatory Tests） |
|---|---|---|---|
| M1 · Auth & Identity | ① 解析 Bearer/Cookie → ② 查 sessions_repo::find_valid(token_hash, now) → ③ 查 users_repo::get(user_id) → ④ 构造 Principal 注入 Request Extension → ⑤ 若改密/删人则调 sessions_repo::revoke_by_user(user_id) | struct Principal { user_id: String, role: Role, languages: Vec<String>, target_lang: String, allowed_tags: Vec<String> } | 边界：空库时除 /bootstrap、/auth/setup 外全返 403 SETUP_REQUIRED；删最后一个 admin 返 400。必测：未登录 401、普通用户调 admin 403、改密后旧 token 立即 401。 |
| M2 · Book Catalog & Media | ① 从 Extension 取 Principal → ② editions_repo::list_all() → ③ 逐条过 catalog_service::can_view_book(viewer, &ed) → ④ 批量 reading_repo::map_by_user(uid) 拼 CatalogBookDTO（过滤 pack_dir）→ ⑤ 媒体接口先校验 rel_path 无 .. 且书可见再流式返回 206 | struct CatalogBookDTO { id, book_key, title, author, source_language, target_language, tags, cover_url, chapter_count, sentence_count, audio_seconds, pack_size_bytes, content_sha256, aac_status, progress } | 边界：隐藏书在 detail / bundle / media 全部返回 404（禁返 403 防枚举）；删书事务严禁碰 vocab / word_events / highlights。必测：越权读隐藏书 404、路径穿越 ../../ 400、删书后词库与笔记 100% 存活。 |
| M3 · Word Library & Stats | ① 归一化 lemma = raw.trim().to_lowercase() → ② 写入事件：word_events_repo::insert_ignore(&ev) → ③ 若 rows_affected == 1 且词在 vocab 中，同事务调用 vocab_repo::bump_counters(uid, lang, lemma, ev_type, ts) → ④ 若未入库且 14 天内 lookup >= 3，加入 nudge_promote → ⑤ 列表查询：查 current_book_key → 纯整数算 priority_score → 4 级 Tie-Breaker 排序 | struct WordEvent { event_id, user_id, lang, lemma, event_type, surface_form, context_sentence, book_key, chapter, day, created_at } | 边界：同 event_id 重放不双计；单批 events > 200 返 413。必测：当前在读书点击词稳居第 1、跨账户隔离、同 event_id 重放 click_count 不变、3 次查词触发 nudge_promote、/occurrences 返回跨书 5 句。 |
| M4 · Reading & Sync Engine | ① 按 Principal.user_id 强制覆写所有入参 user_id → ② 逐项处理 reading（按 position_updated_at 取最新）、reading_sessions（session_id 幂等累加 + 记录 mode）、vocab（updated_at LWW + 墓碑拒绝）、word_events（event_id 幂等）、highlights（LWW + 墓碑）→ ③ 返回每项 results[{client_id, status, code}] → ④ Pull 时按实体独立 LIMIT 500，任一截断设 has_more=true 且不推进截断实体的 cursor | struct SyncItemResult { client_id: String, status: "accepted"|"rejected"|"retry", code: String, message: String } | 边界：迟于删除墓碑的旧离线写入必须 rejected(TOMBSTONED)；501 条变更必须分两页拉齐。必测：墓碑不复活、2001 条分页不漏、部分失败不误清其余 Outbox、双设备离线时长相加。 |
| M5 · Dict & AI Assist | ① 查 dict_repo::get(uid, source_lang, lemma) → ② 未命中且 source_lang == "en" 查 ECDICT 基底（非英语强制跳过）→ ③ 仍未命中或 force_ai=true 时读 /data/secrets.json 调上游 LLM → ④ 写回 dict_repo 并返回明确 source 标 | struct DictLookupResp { lemma, phonetic, pos, brief_def, detailed_defs, examples, source, audio_tts_lang } | 边界：AI Key 未配置时返回明确错误码而不伪造释义；任何接口永不回显明文 Key。必测：法语/西语查词不串英文 ECDICT、未配 Key 返回结构化错误。 |
| M6 · Prep Hub & Ops | ① 心跳：校验 ingest/admin → prep_ops_repo::upsert_node(&node, now) → 广播 SSE prep-node-changed → ② 推书/上传/随手短文：book_ingest_service 解析并校验 → 原子落盘与 editions_repo 写入 → 无论成败均写入 ingest_logs → 广播 SSE library-changed | struct PrepNodeDTO { node_id, name, platform, host_hint, status, current_job_title, current_stage, progress_pct, last_heartbeat_at } | 边界：超过 60s 未心跳查询时实时计算 status = "offline"；上传失败必删临时解压目录。必测：普通 user 调 overview 返 403、61s 超时判离线、短文导入生成标准单章 bookpack。 |

### 5.2 前端四大模块与制片端（F1～F4, P1～P2）内部实施细则

| 模块 | 内部状态与核心执行流 | 边界防呆与必测用例（Vitest / CDP） |
|---|---|---|
| F1 · App Shell & Overlay | theme_store.js 读取 localStorage 应用 data-theme(light|dark)、data-accent(clay|sage|ocean|rose|slate)、data-kid(0|1)、--rd-grain-opacity；OverlayManager 维护单一栈并在 Hash 变化前 closeAll()；viewport_guard.js 监听 visualViewport.resize 实时写 --kb-inset | 必测：五色系与深色切换无闪烁、同层抽屉互斥、切路由后 #overlay-root.children.length === 0、全库除 tokens.css 外零裸 z-index。 |
| F2 · Books & 3-Mode Reader | 阅读器维护显式状态 mode: 'read' | 'shadow' | 'listen'；read 挂载 vocab_highlighter.js（本地 IndexedDB O(1) 虚线轻标）与三档译文开关；shadow 挂载 4 预设胶囊（听懂/跟读/复述/孩子）与纯前端 MediaRecorder 对比；listen 切 .mode-night-listen + 80% 预载下一章 Blob + 三事件检查 sleepDeadlineMs | 必测：三模式切换保留当前句位不跳回开头；sleepDeadlineMs 在 timeupdate/ended/visibilitychange 任一事件到点立即停播；.blk 内零 backdrop-filter。 |
| F3 · Pure Word Library | 离线/在线共用 word_sort_core.js 纯整数 priority_score；点击查词经 word_event_tracker.js 10s 防抖入 Outbox；背词执行器直接接收当前筛选排序后的数组（零歌单）；语料切页支持 4 分类 + 遮盖回译自测 | 必测：Rust 与 JS word_sort_core 对同一测试集排序结果 100% 一致；10s 内连点 5 次只出 1 条事件；断网下翻卡与 TTS 连播正常并入 Outbox。 |
| F4 · Admin & Prep Hub | prep_hub_mgr.js 监听 SSE prep-node-changed 实时刷新节点绿/蓝/灰灯；点击本地启动触发 aidulc-prep://open?server=<origin>（禁带密钥）+ 3s 未响应展开指引；支持拖拽 .bookpack.zip 与随手粘贴英文短文入库 | 必测：非 admin 路由守卫强制重定向；aidulc-prep:// URL 断言不含 token/key 子串；4 档视口零溢出。 |
| P1 & P2 · Prep Studio / Colab | 协议启动解析 server 参数 → 读取本机安全凭据匹配 Ingest Key → 调 manifest 查重 → 每 20s 发 heartbeat 汇报 9 阶段进度 → 完工 PUT /api/v1/books/:origin_id 带语种/标签头 | 必测：Windows aidulc-prep:// 拉起自动填 server；断网重试不丢本地 checkpoint；零个人生词本入口。 |

### 5.3 关键边界补齐（v2.1.4 生产就绪硬规则）
B1 · 无音频短文自动降级 TTS：当书包 audio_seconds == 0（如随手精读导入的短文）时，阅读器在精读/跟读/听书三种模式下均自动降级使用浏览器本地 Web Speech TTS（按 source_language 选语音），顶栏显示轻量灰标「短文 · 系统 TTS 朗读」，绝不静音或抛错。短文导入接口在 v2.1.4 保持 admin-only（防普通成员滥用服务端 AI 额度）。
B2 · 30 天事件同步窗口：GET /api/v1/sync 拉取 word_events 时强制附加 AND created_at >= (now_ms - 30 * 86400 * 1000)，防止新设备首次登录拉取数万条历史事件卡死 IndexedDB。
B4 · 离线词形（Lemma）归一化对齐：离线查词优先查本地个人词典缓存映射规范 lemma，未命中时暂以 surface_form.toLowerCase() 入队；服务端 sync_v2_service 落库 word_events 前统一过一次词形归一化映射表（running -> run），确保同一词元的点击频次绝不分裂。
