# aidulc 项目记忆 —— 2.0 分体架构（Jellyfin 模式）

按全局 CLAUDE.md 框架记录这一轮"账户/多语种/多端同步"改造的现状、权衡、坑。
权威设计目标见 `docs/ARCH_V2_JELLYFIN.md`；实际执行到哪见 `docs/V2_EXECUTION_LOG.md`。

## 系统构成

- **配置管理**：服务端账户配置在 `users`（languages/target_lang/allowed_tags/role），
  不再有"顶栏切成员"这种前端自选身份；语种在 `/api/v1/*` 里由会话 + 请求 `lang`
  （必须在账户 languages 内）决定。
- **外部系统集成**：在线 AI 仍是 reqwest 直连，但提示词按 `(source_lang, target_lang)`
  动态生成（`online_client::lang_name` + `lookup_word` / `analyze_usage`）。
- **依赖与交付**：没有新增 crate；PBKDF2-HMAC-SHA256 自己实现（`domain/auth_hash.rs`）。
  服务端镜像仍是单二进制单端口；仓库 compose 与 13 实机统一为 `/data` + `/data/books`
  （`/mnt/14t/aidulc/books:/data/books`），部署/回滚见 `docs/DEPLOY_13.md`。
- **状态管理**：Client 的真相源分成三层 —— 服务器主库、IndexedDB 镜像+Outbox、
  界面内存。回传合并规则集中在 `application/sync_v2_service.rs`，纯前端规则在
  `reader/core/sync_outbox_core.js`（vitest 覆盖）。
- **错误与反馈**：`/api/v1/*` 用 `{ok:false,error:{code,message}}`；invoke 面保持
  200 + `ok:false` 兼容旧前端。未初始化返回 `SETUP_REQUIRED`，未登录 401，
  权限不足 403，AI 未配置 503（带 `AI_NOT_CONFIGURED`）。

## 关键决策与权衡

1. **词汇主键保留 profile 段**：计划写 `{user}:{lang}:{lemma}`，实际为
   `{user}:{profile}:{lang}:{lemma}`。理由：存量 `me:kid:*` 分区直接丢 profile 会撞主键；
   应用层已固定 `VOCAB_PROFILE_ID=default`，等价于计划形态。
2. **`sessions` 取代 `api_tokens`**：迁移时只搬 SHA-256 哈希，老设备不掉线；设备会话的
   权限永远由 `users.role` 重算，不信任库里的旧 scope（防止降级后的旧令牌越权）。
3. **未建管默认拒绝**：服务器一启动就要求真实账户；没有管理员时只有 bootstrap/setup
   公开，避免"内网信任模式"这种默认裸奔。
4. **删书不删笔记（G12）**：`highlights` 带 `book_title/selected_text/translation` 快照，
   `delete_edition` 只删进度与时长，测试锁定。
5. **离线不用 SW/Cache**：Tailscale 是 `http://100.x`，浏览器视为不安全上下文，SW 与
   Cache Storage 不可用；离线书包与音频一律 IndexedDB（`services/offline_store.js`）。
6. **预览仍走 invoke**：Client 现有界面大量调用 `/api/invoke/*`；2.0 只把"身份"换成会话，
   路由面暂不整体迁移到 `/api/v1/*`（迁移成本大于收益，且 invoke 面有 ACL 默认拒绝）。

## 坑（实测）

- **迁移必须幂等**：`store_mod` 的迁移测试会回退 `schema_migrations` 重跑全链；v41 的
  `ALTER TABLE`/`UPDATE`/`DROP TABLE api_tokens` 都要先查存在性。
- **`changed_since` 用 payload 里的 `updatedAt`**：生词表的 `updated_at` 列写的是服务器
  接收时间，拿它做游标会让"离线攒的词"永远重复拉取；已改为 `json_extract(payload,'$.updatedAt')`。
- **阅读位置时间戳不能默认 now**：`reading_repo::upsert` 若把 0 补成 now，只读不翻页也会
  被当成"最新位置"；只有 `save_with_daily`（位置真的变了）与 `merge_client_state` 才写。
- **F29 门禁扫前端 invoke 名**：新增 `AiduBridge.highlights.all()` 后必须在
  `ipc/registry.rs` 登记桌面命令（`ipc::commands::highlights_all`），并保持参数键一致。
- **文件行数门禁只扫 .js/.rs**：CSS 不受 600 行限制，但新 JS 文件要注意；本轮因此把
  `server/auth.rs` 拆成 `auth.rs`（身份/中间件）+ `auth_http.rs`（HTTP 表面）。

## 现状（2026-12-01）

- 21 个模块/57 WP 代码侧已落地并勾选；`scripts/check.ps1` 22 项全 PASS
  （desktop 397/1 ignored、server 36、vitest 269）。
- schema 已到 **v42**：v41 账户化 + v42 catalog 物化列（cover/句数/时长/aac/meta_updated_at）。
- 13 已部署：备份 `/opt/aidulc/data.bak-<时间>`，旧镜像 tag `aidulc:pre-v2`，
  `/api/health` 返回 schema 42；Pixel 6 真机确认书架筛选/详情/我的/阅读器与进度保留。
- 范围决定：iPhone Safari/PWA 矩阵暂缓，不影响已交付功能。

## 还没做 / 已知边界

- **P0-1c 13 临时环境迁移演练**：需要管理员口令或临时账号，且会对生产库写入，未擅自执行。
- iPhone/iPad Safari/PWA 与软键盘矩阵（用户决定暂缓）。
- `github_release_asset_url`（首次运行自动下载模型）与在线核对句子仍标 `TODO(未接线)`，
  不在 2.0 主链路；见 `CLAUDE.md`。

## 本轮踩过的坑（部署/2.0 收尾）

- **v42 物化不能物化 AAC**：`aac_status` 随转码进度变化，只能每次 stat；cover/句数/时长可以物化。
- **索引/详情不能整行序列化 Edition**：`pack_dir/source_id/profile_id/origin_id` 会泄漏；
  统一 `catalog_dto` 后，前端封面改走 `/api/books/:id/media/:rel`。
- **媒体端点必须自己查可见性**：auth middleware 只证明"有会话"，不证明"能看这本书"；
  ingest key 也要显式拒绝（当前 403）。
- **离线缓存必须按账户命名空间**：v1 的共享键无法判断归属，升级 v2 时一次性清空；
  单文件失败要落 `partial/incomplete`，不能写 ready。
- **本机没有 rsync**：部署用 `tar over ssh`，且远端解包必须 `--no-same-owner`，
  否则 Windows uid 触发 ownership 报错导致解包失败。
- **13 上没有 sqlite3**：备份采用"停容器 + 复制 data 目录（db+wal+shm）"；不要只拷 data.db。
