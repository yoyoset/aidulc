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
  服务端镜像仍是单二进制单端口，docker-compose 改成 `/data` + `/books` 双卷。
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

## 还没做

见 `docs/V2_EXECUTION_LOG.md` 的"明确未完成"：Colab 推书对齐、旧 CF 同步退役、桌面
生词本视图清理、设备延迟持久化、离线包窄屏走查。
