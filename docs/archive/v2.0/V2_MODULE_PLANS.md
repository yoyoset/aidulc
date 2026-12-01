# Aidulc 2.0 模块实施计划：P0–P3 全量细化（WBS）

> 细化日期：2026-11-30。状态：**已实施（2026-12-01）**，当前状态见下表；本文保留 WP 定义与回滚口径。
>
> 文档分工不变：[ARCH_V2_JELLYFIN.md](ARCH_V2_JELLYFIN.md) 是冻结蓝图，
> [V2_EXECUTION_LOG.md](V2_EXECUTION_LOG.md) 只追加真实实施结果，
> [V2_EVOLUTION_PLAN.md](V2_EVOLUTION_PLAN.md) 是活跃总览与勾选清单，本文件是模块级实施卡与 work package 清单。
>
> 本版是**静态代码/文档审查后的规划细化**，没有实施、没有跑浏览器或真机。
> 下文“现状”均指代码事实，不冒充运行时验收；每个模块的 DoD 必须在上线前实测。
>
> **2026-12-01 更新**：本文件保留为实施卡（work package 定义）；当前落地状态以下表为准，
> 详细证据见 [V2_EXECUTION_LOG.md](V2_EXECUTION_LOG.md)。下文各模块里的「现状（静态）」
> 是 **2026-11-30 审计时点快照**，不是当前状态——读它前先看本表。

## 实施状态总表（2026-12-01）

| 模块 | 状态 | 关键证据 |
|---|---|---|
| P0-0 契约基线/F29/golden | ✅ | `contracts:parse`、schema verify、F29 注册表校验 |
| P0-1 `.aidu-data` 隔离与合并 | 🟡 | 导出/导入/目标账户/LWW 完成；13 临时环境迁移演练未做 |
| P0-2 同步全链路 | ✅ | 逐项 `results`/entity cursor；vocab/SRS/摘录/阅读走 Outbox+镜像；5000+ 行旧同步已删 |
| P0-3 连接状态面板 | ✅ | 服务端连接面板 + `sync:last` 持久化 + 顶栏真实状态 |
| P0-4 旧同步/六位配对退役 | ✅ | legacy Rust/前端/CF 凭据/配对全部删除，push token 改名 |
| P0-5 云代码归档/部署收口 | ✅ | `docs/archive/cloud`、CDP helper、13 已部署新版（`DEPLOY_13.md`） |
| P0-6 外部 CF/VPS 资源退役 | ✅ | 13 审计无 CF/Worker/KV |
| P1-1 连续播放 | ✅ | `continuous_playback` + 章末自动接章（vitest） |
| P1-2 睡眠定时/锁屏 | ✅ | 分钟/本章末定时、MediaSession 章边界；真机锁屏待 iPhone |
| P1-3 离线音频/偏好 | ✅ | Opus/AAC 缓存优先 + 预取；设备偏好 localStorage |
| P2-1 可见性/媒体/上传 | ✅ | catalog/list/open/chapter/media/bundle 统一策略；隐藏 404；上传 admin |
| P2-2 Catalog DTO/物化/详情 | ✅ | v42 物化列 + `GET /books/:id` + `admin/books/:id`；无 N+1 |
| P2-3 入库元数据统一 | ✅ | `book_ingest_service` 两条路径共用；失败清理半成品 |
| P2-4 书架搜索/筛选/排序 | ✅ | `library_query` + 深链接 + 请求代数守卫 |
| P2-5 详情/离线可靠性 | ✅ | 详情抽屉、离线 v2 命名空间/manifest、bundle 清单、stale prune |
| P2-6 管理台批量标签 | ✅ | repo 事务 + admin 端点 + 多选 UI + 影响提示 |
| P2-7 存储/导出/删除 | ✅ | `admin/storage`、流式导出、删除补清 `reading_sessions` |
| P3-1 390×844 CDP 基线 | ✅ | `p3_mobile_acceptance.mjs` + 报告/截图 |
| P3-2 触控/模态/浮层 | ✅ | 翻卡、模态输入、浮层清理、手机工具条 |
| P3-3 响应式 + `me` | ✅ | reader 有「我的」；登录/书架/学习/我的/管理台 0 溢出/0 小目标 |
| P3-4 阅读器布局/APK/真机 | ✅（Android） | Pixel 6 安装并打开 13 新 UI；iPhone Safari/PWA 按用户决定暂缓 |


## 一、审查结论与本版修正

### 1.1 结论

- 模块方向成立：一台主库 + 薄客户端、P0 数据安全、P1 听书、P2 专业书库、P3 移动端，边界清楚。
- 原文档是“模块卡”，不是可逐项施工的 WBS；本版保留 20 个业务模块，新增 **P0-0 契约基线**，共 **21 个模块、57 个 work package**。
- 原文档有 6 个阻断级事实/范围问题，本版已修正；其中 P0-2 的同步游标和阅读时长重复记账必须在任何业务代码之前处理。
- 模块连接从“依赖表”升级为 **Contract-first 模块化单体**：外部 `/api/v1` 契约，内部 Rust application service，前端 service facade，事件走 SSE；内部模块之间不互相发 HTTP。
- 每个 work package 必须能单独合并、单独回滚，并带一条可执行的验收命令；不能独立合并的，不算 WP。

### 1.2 本版修正清单

| # | 位置 | 原文档问题 | 本版修正 |
|---|---|---|---|
| 1 | P0-1 | 写“阅读位置/书签按现有字段级规则合并”，实际导入是 `repo.upsert`，没有 LWW | 新增 1b：阅读走 `merge_client_state`；导出补 `position_updated_at/last_opened_at`；旧包不猜归属 |
| 2 | P0-1 | 摘录导入保留原 `user_id`，导出用 `list_all()` | 导出只取当前会话用户；导入把所有摘录改写为目标账户；双账户测试 |
| 3 | P0-2 | 把 `reader/core/reading_session.js` 写成已有文件 | 标为**新增**；客户端生成稳定 `session_id` 和本地已记账游标 |
| 4 | P0-2 | `PULL_LIMIT=2000` 但 `server_time=now`，客户端直接推进 cursor | 新增 `next_since/has_more`；未拉完不得推进 cursor；补 2001 条变更测试 |
| 5 | P0-2 | `reading_save` 仍走 `save_with_daily`，再接 `reading_sessions` 会双计 | 明确唯一记账路径：Web 阅读时长只走 `reading_sessions`；`reading_save` 不再写日累计 |
| 6 | P0-2 | `vocab_delete`/`highlight_delete` 与 wire 字段 `vocab_deletes`/`highlight_deletes` 混用 | 明确 outbox kind 与请求体字段两套命名；响应保留 `applied/rejected` 并新增逐项 `results` |
| 7 | P0-4 | 只列旧 CF 同步，漏了新服务端六位配对码 | 新增 4c：`api_pairing_create`、`auth_http` 第②步、`devices_section`、`bridge.promptWebLogin`、server tests 全部纳入 |
| 8 | P0-4 | 未列 `reader/tests/sync_credential.test.js`、`misc_service.ensureWebLogin` 等残留 | 纳入 4a；删除/改测试与前端调用 |
| 9 | P0-5 | 脚本名写成 `ux4/ux5_screenshots.mjs` | 改为实际 `scripts/ux4_screenshots.mjs`、`scripts/ux5_screenshots.mjs`，并点名其余 legacy 脚本 |
| 10 | P0-5 | 没有把契约同步、F29、基线纳入收口 | 新增 5d；`sync_schema -Verify`、F29 path、file/fn size、clippy 基线只降不升 |
| 11 | P2-1 | 只说新增 `can_view_book`，没复用已有 `book_visible` | 把 `book_visible` 提升为唯一策略；补 admin bypass；所有读路径调用 |
| 12 | P2-1 | 漏 `read_audio_range`、`reader_renderer`、`review_view`、`library/cover`、`ipc/bridge` | 纳入 1b/1c/1d；统一 edition ID，移除 `basePath` 信任 |
| 13 | P2-2 | 漏 `dispatch_read::edition_list_json`，旧投影仍会保留 | 纳入 2a；catalog/list 共用显式 DTO；移除全量 `Edition` 序列化 |
| 14 | P2-2 | `aac_status` 契约枚举不一致；无阅读记录时 `last_opened_at` 缺失 | 统一六态；无记录返回 0/null；更新 `api_v1` 与 `api_v2_sync` |
| 15 | P2-5 | 只给 `books` 加 `user_id`，但 `books` keyPath 仍是 `id` | 明确 v2 全键按 `user_id` 命名空间；不做引用计数；释放删全键 |
| 16 | P2-5 | 下载先写 ready，单文件失败被跳过；`offlineFallback` 形状不一致 | staging + manifest + 全文件校验后才 ready；统一 `{bookpack,basePath,bookId,offline}` |
| 17 | P2-6 | 把 `apply_tag_operation` 写成已有函数 | 标为**新增**；现有 `set_tags` 只是单次 UPDATE；批量必须事务、幂等、发事件 |
| 18 | P2-7 | 写 `book_export` 不存在 | 事实是桌面存在、Web 不在 dispatch；Web 改调已有 `/api/v1/admin/books/:id/export` |
| 19 | P2-7 | 删除未清 `reading_sessions`；导出整包 `Vec` 缓冲 | 删除事务补 `reading_sessions`；导出改流式；失败不报成功 |
| 20 | P3-3 | 只写“新增 me 页面”，没改模块声明 | 同时改 `runtime_profile`、`runtime_modules.MODULES`、`ALIASES`、路由守卫和测试 |
| 21 | P2-4/P2-5 | 写 `reader/views/bookshelf/`，实际目录不存在 | 统一为 `reader/views/bookshelf_view.js` + `reader/views/library/` |
| 22 | P2-2/P2-7 | 路径与调用方漏项 | 补 `reader/services/library_service.js`、`reader/views/library/import_export.js`、`reader/views/library_view.js` |

### 1.3 关键静态证据

| 问题 | 代码证据 |
|---|---|
| `.aidu-data` 导出全库摘录、导入保留原用户 | `application/transfer_service.rs:65-77,181-199` |
| `.aidu-data` 阅读导入覆盖、无 LWW | `application/transfer_service.rs:220-262`；`store/reading_repo.rs:60-86` |
| 同步只在 HTTP 200 后整批清除 | `reader/services/sync_engine.js:97-128` |
| pull 有 2000 上限但 `server_time=now` | `application/sync_v2_service.rs:23,32-52`；`reader/services/sync_engine.js:146-164` |
| reading 仍直连 `reading_save`，没有 session_id | `reader/services/reading_service.js:13-16`；`reader/ipc/bridge.js:300-309` |
| 新服务端仍有六位配对码 | `server/auth.rs:488`；`server/auth_http.rs:185-197`；`reader/views/admin/devices_section.js:62-81`；`reader/ipc/bridge.js:45-85` |
| 书库实际仍走 `library_list` | `reader/services/library_service.js:14-18`；`server/dispatch_read.rs:68-127` |
| catalog 全量序列化 `Edition` 且每本读 bookpack | `server/v1_catalog.rs:70-105,117-123` |
| 离线缓存全局键、部分下载仍 ready | `reader/services/offline_store.js:16-17,36-41,174-227` |
| 离线 bookpack 返回形状不一致 | `reader/ipc/bridge.js:170-179` |
| `book_export` 桌面存在、Web 不在 dispatch | `main.rs:433`；`ipc/registry.rs:123`；`server/v1_admin.rs:364-443` |
| 删除 edition 未清 `reading_sessions` | `application/library_asset_service.rs:128-162` |
| `AiduModal.confirm` 只返回 `close`，编辑输入未挂载 | `reader/components/modal.js:95`；`reader/views/review_view.js:516-537` |
| reader 角色没有 `me` 模块 | `domain/runtime_profile.rs:128-131`；`reader/core/runtime_modules.js:15` |
| `apply_tag_operation` 不存在，现有 `set_tags` 非事务 | `store/editions_repo.rs:221-229`；`server/v1_admin.rs:315-359` |
| `read_audio_range/read_image` 信任 `basePath` | `server/dispatch_read.rs:248-300`；`reader/components/reader_renderer.js:245`；`reader/views/review_view.js:268` |

## 二、拆分与交付规则

### 2.1 三级结构

```text
Phase（P0–P3）
  └── Module（21 个：一个数据域 / 一组 API / 一个可验收能力）
        └── Work Package（57 个：一次 PR 一个可观察行为）
              └── Commit（可选：同一 WP 内按逻辑拆）
```

- **Module 是所有权边界**：拥有哪些表、哪些 API、哪些事件、哪些测试。
- **WP 是交付边界**：能单独合并、单独回滚、单独验收；不能独立合并的，继续拆。
- **Commit 是审查边界**：一个 WP 内可以拆多个 commit，但每个 commit 不能自相矛盾。

### 2.2 Module 卡模板

每个模块必须写清：

1. **目标**：用户/系统得到什么。
2. **数据所有权**：只允许哪个 repo 写哪些表。
3. **Provider / Consumer**：对外提供什么契约，依赖谁的契约。
4. **非目标**：这次明确不做什么。
5. **现状**：静态代码事实，带路径/函数。
6. **不变量**：任何实现都不能破坏的规则。
7. **Work Packages**：行为、文件、契约、测试、回滚。
8. **DoD**：一条可执行的验收。
9. **发布顺序**：先上什么，什么必须后置。

### 2.3 Work Package 模板

每个 WP 必须有：

- **用户可观察行为**：完成后能看到/得到什么。
- **文件/函数**：精确到不存在要标“新增”。
- **契约/数据 diff**：请求/响应/事件/schema/迁移。
- **测试命令**：能直接跑的过滤条件或脚本。
- **开关/回滚**：feature flag、默认关、代码/数据回滚。
- **依赖**：前置 WP 或模块。

### 2.4 独立交付规则

- **默认关**：听书、新筛选、新详情、新移动 toolbar 先显式开启；失败回到旧路径。
- **先服务端后客户端**：加法 API 先部署服务端并跑契约测试，再启用新 UI。
- **删除旧接口前调用方归零**：P0-4 删除 legacy 命令前，`F29`、`_smoke_views`、`_smoke_no_silent`、server ACL 必须全部改完。
- **不调高基线**：clippy、文件行数、函数行数只能降；删除代码后按实测值下调。
- **不拆数据回滚**：代码/镜像可回退；schema 与 IndexedDB 迁移必须向后兼容或带恢复脚本。

### 2.5 数据所有权

沿用 [CLAUDE.md](../CLAUDE.md) 的单写者表。新增模块不得绕过：

- `catalog_service` 只读 `editions/users/reading_state`，不写表。
- `book_ingest_service` 只通过 `editions_repo` 写 `editions`。
- `library_storage_service` 只读文件系统与 `editions`，不写业务表。
- `sync_v2_service` 是跨表编排，但每张表仍由自己的 repo 写。
- `library_asset_service` 的跨表级联删除仍是唯一例外，改动前先补 repo 级 bulk 方法或保持单事务。

## 三、模块连接标准：Contract-first 模块化单体

### 3.1 边界

| 边界 | 机制 | 禁止 |
|---|---|---|
| Client ↔ Server | `/api/v1` REST + `contracts/*.schema.json` | 新功能继续走 `/api/invoke/*` 的宽松投影 |
| Server 模块 ↔ 模块 | `application/*_service` + 纯策略函数 + repo | 模块之间发 HTTP、跨 repo 写同一张表 |
| 前端 View ↔ Service | `Aidu*Service` facade + `AiduBridge` | View 直接 `AiduBridge.invoke`、View 调 View |
| Server → Client 事件 | SSE `library-changed`、前端 `aidulc:sync-state` | 无 payload 的关键事件 + 靠轮询补 |
| 持久化 | 每表唯一 repo 写者 | service 里绕过 repo 发 SQL（现有级联删除例外除外） |

### 3.2 Provider / Consumer 契约模板

```text
Provider:
Consumers:
Version:
Auth:
Data owner:
Request:
Response:
Errors:
Idempotency:
Pagination:
Events:
Contract tests:
```

规则：

- **Version**：`/api/v1` 只增不破坏；破坏性变更开 `/api/v2`。
- **Auth**：身份只来自会话；请求体里的 `user_id` 一律忽略。
- **Errors**：顶层 `{ok:false,error:{code,message,detail}}`；逐项结果用 `results`。
- **Idempotency**：`client_id`、`session_id`、批量 `operation_id`；重复重放不产生第二次副作用。
- **Pagination**：`limit` + `next_since`/`has_more`；没有拉完不得推进 cursor。
- **Events**：至少一次投递；消费者必须幂等；payload 只增不改。
- **Contract tests**：JSON Schema + golden fixtures + 服务端/客户端双向验证。

### 3.3 API 约定

- 成功：`{ok:true,data:...}`；失败：`{ok:false,error:{code,message,detail}}`。
- 错误码至少覆盖：`AUTH_REQUIRED`、`FORBIDDEN`、`NOT_FOUND`、`CONFLICT`、`PAYLOAD_TOO_LARGE`、`RATE_LIMITED`、`INTERNAL`。
- 逐项同步结果：`data.results:[{client_id,status,code,message}]`；`status` 为 `accepted/rejected/retry`。
- 兼容：保留现有 `data.applied` / `data.rejected` 计数；新客户端优先读 `results`。
- 分页：`data.next_since`、`data.has_more`，多实体同步可用 `data.entity_cursors`；只有该实体页完整时才推进该实体 cursor，任一实体截断都不得推进全局 cursor。
- 幂等：同一 `client_id` 重放返回同一结果；`session_id` 重复只记一次时长。
- 权限：隐藏资源统一 404，不用 403 暴露存在性；管理员 bypass 必须显式传 `admin` 策略。

### 3.4 事件约定

| 事件 | 生产者 | 消费者 | Payload | 语义 |
|---|---|---|---|---|
| `library-changed` | 推书/上传/删除/改标签 | 书架、管理台、Prep Studio | `{reason, book_ids}`；旧客户端可忽略字段 | 至少一次；客户端全量或按 ID 刷新 |
| `aidulc:sync-state` | `AiduSyncEngine` | 顶栏、连接面板、我的 | `{pending,online,lastSync,lastError}` | 前端事件；不得用轮询替代 |
| `job-progress` / `job-list-changed` | 备料任务 | 书库/处理中页 | 既有 | 不改语义 |

### 3.5 契约矩阵

| Provider | 契约 | Consumers | 兼容策略 |
|---|---|---|---|
| P0-1 | `.aidu-data` v3 导出/导入 | P0-6、P3-3 | 文件版本不变；新增键可选；旧混合包显式确认 |
| P0-2 | `POST/GET /api/v1/sync` | P1-1、P2-4、P3-3 | 加法 `client_id/results/next_since`；旧字段保留 |
| P0-3 | `aidulc:sync-state` + 连接面板 | P3-3 | 前端事件；字段只增 |
| P0-5 | `scripts/cdp_client.mjs` | P3-1 | 纯测试工具；不发布 |
| P1-1 | `ContinuousPlayback` 状态机 + 章末事件 | P1-2、P3-4 | 纯前端；事件名稳定 |
| P1-3 | `PlaybackPrefs` + 缓存键 | P2-5、P3-4 | 设备本地；键命名稳定 |
| P2-1 | `can_view_book` 纯策略 | P2-2/3/6/7 | 单一策略；管理员 bypass 显式 |
| P2-2 | catalog / detail DTO | P2-4/5/6/7 | 显式字段；内部字段不返回 |
| P2-3 | `BookIngestService` | P2-2/7 | 两条入库路径同一结果 |
| P2-5 | bundle manifest + IndexedDB v2 | P3-4 | 增量字段；旧客户端忽略 |
| P2-6 | `GET /admin/book-tags`、`POST /admin/books/batch-tags` | P2-4 | 新端点；仅 admin；幂等 |
| P2-7 | `GET /admin/storage`、export、delete | P3-3 | 新端点；export 保持 admin-only |
| P3-3 | `runtime_capabilities.modules` 增加 `me` | P3-4 | 加法；前后端同发布 |

### 3.6 反模式

- 不把 21 个模块拆成 21 个服务；数据和事务都在一个 SQLite 主库，内部 HTTP 只会增加失败面。
- 不让每个模块自己定义 DTO；catalog/detail/sync/admin 的 DTO 必须从 `contracts/` 派生。
- 不让前端每个 View 自己调 `AiduBridge`；新模块必须走 service facade。
- 不用 HTTP 200 表示“全部成功”；逐项结果必须可判定。
- 不用 `server_time=now` 当 cursor；只有完整拉取后才推进。
- 不在删除/导出/标签路径上“先报成功、后补错误”。

### 3.7 强制检查

- `.\scripts\sync_schema.ps1 -Verify`：契约拷贝一致。
- `.\scripts\check.ps1`：Rust fmt/clippy/build、desktop/server 测试、vitest、DOM 渲染、CSS/对比度、文件/函数规模。
- `F29`：`ipc/registry.rs` 的 `path` 必须指向真实函数；移动文件必须同步改。
- 每个新 API 至少一组负例：未登录、越权、隐藏资源、重复重放、部分失败。
- 每个 WP 至少一条可执行验收命令；没有命令的 WP 不算完成。

## 四、审计后的建议默认值

| 议题 | 建议默认 | 理由 |
|---|---|---|
| 六位配对码 | **全部移除**（旧 CF 与新服设备配对）；保留账户口令/PIN、既有会话、设备吊销、Ingest Key | 官方 2.0 登录页从未接通新配对码；收敛成唯一“地址 + 账户”心智模型 |
| `AIDULC_AUTH_TOKEN` | **保留**，只作为应急引导/容器内恢复手段 | 它与 `ROOT_SECRET` 不是同一机制；首启建管和 `reset-admin` 仍需要兜底 |
| 睡眠定时“到本章末” | **保留为第四档**：15 / 30 / 60 分钟 / 本章末 | 复用 P1 章末事件，增量小，符合听书场景 |
| 淡出 | 只做前台短淡出增强，**不作为 DoD** | 后台 JS 定时器会被浏览器节流，不能承诺熄屏淡出 |
| 书详情操作 | 普通用户只读；导出、删除、改标签、存储管理留在 `#/dashboard`；**不做重跑备料/转码入口** | 守住“一主多薄”边界，避免薄客户端变成第二个管理台 |
| 进度筛选 | `unread / started / last-chapter`，**不新增“已完成”语义** | 现有数据只有章节位置；不能把“最后一章”擅自等同于“读完” |
| 13 书包路径 | 统一为嵌套挂载 `/mnt/14t/aidulc/books:/data/books`，`AIDULC_OUT=/data/books` | 与已部署 DB 中 `pack_dir=/data/books/*` 一致，零数据迁移 |
| P3 E2E | 零依赖 CDP，**不引入 Playwright** | 与现有 ADR D6 一致；P0-5 先提取通用 helper，P3-1 复用 |
| P3 横屏 | 浏览器 844×390 必须可操作；PWA 暂保持 `portrait-primary` | 避免“宽度 >768 就退回桌面小控件”，同时不扩大本轮范围 |
| IndexedDB v2 | **全键按 `user_id` 命名空间**，不做内容引用计数 | 先保证不串账户、释放不误删；内容去重留到后续版本 |
| 同步游标 | `next_since` + `has_more`；未拉完不推进 | 修复 `PULL_LIMIT` 截断导致的数据丢失 |

## 五、依赖与推荐顺序

### 5.1 依赖表

| 模块 | 硬依赖 | 说明 |
|---|---|---|
| P0-0 | 无 | 契约、F29、schema gate、golden fixtures 的基线 |
| P0-1 | P0-0 | `.aidu-data` 文件契约与 golden 数据先冻结 |
| P0-2 | P0-0 | 同步契约先冻结，再逐域接线 |
| P0-3 | P0-2 | 状态面板要显示真实 Outbox 状态 |
| P0-4 | P0-0、P0-3 | 先移除 UI 调用，再原子删旧运行时与六位配对 |
| P0-5 | P0-4 | 先删活跃引用，再移动 cloud/脚本 |
| P0-6 | P0-1、P0-2 | 13 主库迁移核对；本次实测无旧 CF/Worker 资源，已关闭 |
| P1-1 | P0-2 | 续播位置/时长必须走新 Outbox |
| P1-2 | P1-1 | “本章末”复用章末事件；锁屏切章语义在本模块收口 |
| P1-3 | P1-1 | 预取下一章依赖队列；与 P2-5 协调 IndexedDB |
| P2-1 | P0-0 | 所有书库读路径的安全前置 |
| P2-2 | P0-0、P2-1、P2-3 | 统一可见性与入库元数据后再开放查询/详情 |
| P2-3 | P0-0、P2-1 | 上传/推书先有角色边界 |
| P2-4 | P2-2 | 书架消费 v1 catalog |
| P2-5 | P2-2、P1-3 | 详情 API 前置；先完成 P1-3 的缓存键/设备偏好，再升级 IndexedDB v2 |
| P2-6 | P0-0、P2-1、P2-2 | 标签影响可见性，必须基于统一策略 |
| P2-7 | P0-0、P2-1、P2-2、P2-3 | 管理操作依赖权限、元数据与入库收口 |
| P3-1 | P0-5 | P0-5 先提取 CDP helper；fixture 与断言设计可并行准备 |
| P3-2 | P3-1 | 用真实触控/布局基线锁定阻断项 |
| P3-3 | P3-1、P3-2、P0-3 | 复用连接面板；最终签字还需 P2-5～P2-7 的新 UI 稳定 |
| P3-4 | P3-1、P3-2、P1-2、P1-3 | 阅读器最终签字依赖听书/定时 UI 与离线缓存状态 |

### 5.2 依赖图

```mermaid
flowchart LR
  P0Z[P0-0 契约基线] --> P0A[P0-1 .aidu-data]
  P0Z --> P0B[P0-2 同步接线]
  P0Z --> P2A[P2-1 可见性/媒体]
  P0Z --> P2C[P2-3 入库元数据]
  P0Z --> P2F[P2-6 批量标签]
  P0Z --> P2G[P2-7 存储/导出/删除]

  P0A --> P0F[P0-6 外部退役]
  P0B --> P0C[P0-3 连接面板]
  P0B --> P0F
  P0C --> P0D[P0-4 旧运行时/配对删除]
  P0D --> P0E[P0-5 归档/门禁/部署]
  P0E --> P3A[P3-1 移动基线]

  P0B --> P1A[P1-1 连续播放]
  P1A --> P1B[P1-2 睡眠/锁屏]
  P1A --> P1C[P1-3 音频缓存/偏好]

  P2A --> P2B[P2-2 Catalog/详情]
  P2A --> P2C
  P2C --> P2B
  P2B --> P2D[P2-4 书架查询]
  P2B --> P2E[P2-5 离线/详情]
  P1C --> P2E
  P2A --> P2F
  P2B --> P2F
  P2A --> P2G
  P2B --> P2G
  P2C --> P2G

  P3A --> P3B[P3-2 触控/浮层]
  P3A --> P3C[P3-3 Client 页面]
  P3A --> P3D[P3-4 阅读器]
  P3B --> P3C
  P3B --> P3D
  P0C --> P3C
  P2E -.-> P3C
  P2F -.-> P3C
  P2G -.-> P3C
  P1B --> P3D
  P1C --> P3D
```

> 实线表示硬依赖；虚线表示最终验收依赖（可并行开发，但签字前必须稳定）。

### 5.3 推荐执行顺序

1. **P0-0 契约基线**：schema、错误/幂等/分页、F29、golden fixtures、门禁。
2. **P0-1a/1b + P0-2a**：先修迁移安全与同步契约；P0-2b/2c/2d 逐域接线。
3. **P0-3 → P0-4 → P0-5**：先上替代面板，再原子删旧运行时/配对，最后归档与部署收口。
4. **P1-1 → P1-2**：连续播放和定时；**P1-3 完成后做 P2-5**。
5. **P2-1 → P2-2/P2-3 → P2-4～P2-7**：先授权和契约，再 UI。
6. **P3-1 的 fixture/断言可与 P0-5 并行准备**；P3-2～P3-4 在对应新 UI 稳定后收口。
7. **P0-6 已审计关闭**（2026-11-30）：13 即主库，无旧 CF/Worker/KV 资源；若未来发现旧入口，再按 6a→6b→6c 重开。

---

# 六、P0：契约基线 + 退役香港/CF 同步概念

<a id="p0-0"></a>
## P0-0 · 契约基线、F29 与 golden fixtures

- **目标**：在任何业务改动前，冻结模块边界、API 约定、错误/幂等/分页规则、契约校验和 F29 路径，避免后续模块各自造协议。
- **数据所有权**：不写业务表；只维护 `contracts/`、`scripts/`、`ipc/registry.rs` 的元数据。
- **Provider**：契约注册表、错误/幂等/分页规则、golden fixtures。
- **Consumer**：所有模块，尤其 P0-1、P0-2、P2-2、P2-6、P2-7。
- **非目标**：不新增产品 API；不升 v42；不实现 P0-1/P0-2 的业务逻辑。
- **现状（静态）**：`contracts/api_v1.schema.json`、`api_v2_sync.schema.json` 已存在；`scripts/sync_schema.ps1` 有同步/校验；`F29` 会按 `ipc/registry.rs` 的 `path` 反查函数；没有统一的逐项结果/分页模板和 golden fixtures。
- **不变量**：
  1. 外部契约只能加法演进；破坏性变更开 `/api/v2`。
  2. 任何新 API 必须同时有成功、错误、越权、重复重放测试。
  3. `ipc/registry.rs` 的 `path` 必须指向真实函数；移动文件必须同步改。
  4. 门禁基线只能降，不能升。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P0-0a** | 契约注册表与统一约定 | `contracts/README.md`；`contracts/api_v1.schema.json`、`contracts/api_v2_sync.schema.json`、新增 `contracts/api_v2_library.schema.json`；`docs/V2_MODULE_PLANS.md` | 固定成功/错误/逐项结果/分页/幂等模板；`api_v2_sync` 加 `syncItemResult/entityCursors`；`api_v2_library` 放 `batchTagRequest/batchTagResponse/storageResponse/deleteResponse` | `node scripts\check_contracts.mjs`；`sync_schema.ps1 -Verify` | 纯文档/schema；可单独回退 |
| **P0-0b** | F29、schema gate、规模基线收口 | `scripts/check.ps1`、`scripts/sync_schema.ps1`、新增 `scripts/check_contracts.mjs`、`scripts/file_size_baseline.json`、`ipc/registry.rs` | 侧车 schema（bookpack/job/progress）必须进 `sync_schema`；所有 `contracts/*.schema.json` 必须可解析；F29 路径检查；clippy/file/fn 基线只降 | `node scripts\check_contracts.mjs`；`.\scripts\check.ps1`；`cargo test --release -p aidulc -- --test-threads=1` | 门禁改动可回退；不调高基线 |
| **P0-0c** | golden fixtures 与双向契约测试 | `contracts/fixtures/v2_sync_partial.json`、`v2_library_batch_tags.json`、`v2_library_storage.json`、`scripts/check_contracts.mjs`、`src-tauri/src/server/tests/`、`reader/tests/` | 同步部分失败、分页、墓碑拒绝、隐藏资源 404、批量标签幂等各一组 fixture | `node scripts\check_contracts.mjs`；server 契约测试；vitest | 测试夹具可单独回退 |

- **风险/回滚**：schema 骨架过早固化会限制 P2；只固化错误/分页/幂等，不固化业务字段。回滚只删新增文件/测试，不影响运行时代码。
- **DoD**：每个模块卡都有 Provider/Consumer；所有对外 API/事件都能在契约矩阵里查到；`check.ps1` 的 schema/F29/规模项可跑；每个新 API 有 golden fixture。
- **发布顺序**：先 0a/0b，再 0c；P0-1/P0-2 开工前 0a/0b 必须完成。

<a id="p0-1"></a>
## P0-1 · `.aidu-data` 账户隔离与导入合并修复

- **目标**：保留人工搬运能力，但消除跨账户摘录泄漏、导入错账户和旧备份回滚新进度。
- **数据所有权**：`highlights` 由 `highlights_repo` 写；`vocab` 由 `vocab_repo` 写；`dictionary` 由 `dict_repo` 写；`reading_state/reading_daily` 由 `reading_repo` 写。`transfer_service` 只编排。
- **Provider**：`.aidu-data` v3 导出/导入语义；目标账户确认。
- **Consumer**：P0-6 迁移、P3-3 数据导出。
- **非目标**：不改文件版本；不把旧 Worker payload 直接当 `.aidu-data` 导入；不做跨用户自动分派。
- **现状（静态）**：
  - 导出 `highlights` 用 `HighlightsRepo::list_all()`，没有按会话用户过滤（`transfer_service.rs:65-77`）。
  - 导入 `highlights` 直接 `hrepo.upsert(&h)`，保留原 `h.user_id`（`transfer_service.rs:181-199`）。
  - 导入 `reading_state` 直接 `repo.upsert(&state)`，`position_updated_at/last_opened_at` 置 0（`transfer_service.rs:220-262`）。
  - 导出 `reading_state` 没有带 `position_updated_at/last_opened_at`，无法做 LWW。
- **不变量**：
  1. 导出只包含当前会话用户的数据。
  2. 导入目标账户只来自服务端会话/显式管理员确认，不来自请求体 `userId`。
  3. 旧备份不得覆盖更新的阅读位置/书签；旧摘录不得覆盖新摘录。
  4. 旧包缺少时间键时，默认只补空/不覆盖已有非空状态；管理员显式选择“恢复覆盖”才允许覆盖。
  5. 历史混合包无法推断归属时，明确“全部导入所选账户”，不静默分派。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P0-1a** | 导出按当前用户隔离 | `application/transfer_service.rs::export_aidu_data`、`export_aidu_data_scoped`；复用 `store/highlights_repo.rs::list_by_user` | 只导出 `user_id` 匹配的 highlights；`reading_state` 增加 `position_updated_at/last_opened_at` 可选键；文件版本仍为 3 | 双账户导出：A 包无 B 摘录；`reading_state` 含时间字段 | 纯导出逻辑；可回退；旧包仍可读 |
| **P0-1b** | 导入目标账户与 LWW | `application/transfer_service.rs::import_aidu_data`（内联摘录导入）；`store/highlights_repo.rs::get_any`；`store/reading_repo.rs::merge_client_state`；`server/dispatch_system.rs::handle_transfer_import`；`server/media.rs::import_transfer`；`ipc::commands::transfer_import` | 所有 highlights 改写为目标 `user_id`；同 id 跨账户冲突跳过；阅读用 `merge_client_state`；摘录按 `updated_at` LWW；旧包无时间键默认不覆盖；忽略请求体 `userId`；服务端缺省落到当前登录账户 | 双账户导入闭环；旧备份不回滚；旧包缺时间键；摘录抽样字段一致；invoke/HTTP 行为一致 | 默认只允许 admin；可回退代码；原包先备份 |
| **P0-1c** | 旧混合包演练与 UI 确认 | `reader/views/admin/data_section.js`、`reader/ipc/bridge.js`、`docs/SMOKE_NEW_USER.md` | UI 明确目标账户、覆盖范围、保留项；旧混合包二次确认 | 迁移演练：备份→导入→计数/抽样→恢复；UI 文案检查 | 功能默认关；失败保留原包 |

- **风险/回滚**：历史混合包内容不可逆；先备份原包与 DB。语义修复不改 schema，可单独回退代码。
- **DoD**：两个账户的导出/导入闭环通过；服务端忽略客户端伪造身份；旧备份不会覆盖更新状态；导入结果返回 imported/failed 计数。
- **发布顺序**：1a → 1b → 1c；1c 完成前不得用 `.aidu-data` 作为 P0-6 的唯一迁移保证。

<a id="p0-2"></a>
## P0-2 · 新同步全链路接线与部分失败确认

- **目标**：让 `/api/v1/sync + IndexedDB Outbox` 真正承载 reading / reading_sessions / vocab / deletes / highlights，并杜绝 HTTP 200 部分失败丢项、游标截断和重复计时。
- **数据所有权**：`reading_state/reading_daily` 由 `reading_repo`；`reading_sessions` 由 `reading_sessions_repo`；`vocab` 由 `vocab_repo`；`highlights` 由 `highlights_repo`；`sync_tombstones` 由 `sync_tombstones_repo`。`sync_v2_service` 只编排。
- **Provider**：`POST/GET /api/v1/sync`；逐项结果、分页、幂等。
- **Consumer**：P1-1、P2-4、P3-3。
- **非目标**：不改字段级 LWW/墓碑规则；不引入第二套同步协议；桌面单机路径可保留 invoke。
- **现状（静态）**：
  - 只有 highlights 调用 `AiduSyncEngine.enqueue`（`reader/views/reader/highlights.js`、`reader/views/study/notes_panel.js`）；reading/vocab/SRS 仍直连 `/api/invoke/*`。
  - `sync_engine.flush` 在 HTTP 200 后删除整批，不区分 accepted/rejected（`sync_engine.js:97-128`）。
  - `pull` 每实体最多 2000 条，但 `server_time=now`；客户端无条件推进 cursor（`sync_v2_service.rs:23,32-52`；`sync_engine.js:146-164`）。
  - 客户端没有 `reader/core/reading_session.js`；`reading_save` 仍走 `save_with_daily`（`reading_repo.rs:60-86`）。
- **不变量**：
  1. 所有纳入 `/api/v1/sync` 的个人学习写入都必须有 Outbox 去向；同一实体不在 Outbox 外再直写。
  2. 同一段阅读时长只记一次；重放/重连不重复。
  3. 部分失败不得清整批；只有 accepted 或明确 rejected 的项才能移除。
  4. 游标只能在前一页完整拉取后推进；不能因 `PULL_LIMIT` 丢数据。
  5. 单实体截断不得推进全局 cursor；按实体 cursor 或服务端循环到齐。
  6. 墓碑优先；旧写入不能复活已删词/笔记。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P0-2a** | 同步契约、逐项结果、分页 | `contracts/api_v2_sync.schema.json`；`application/sync_v2_service.rs::push/pull_page`；`server/v1_sync.rs`；`reader/services/sync_engine.js`；`reader/core/sync_outbox_core.js` | 请求加 `client_id`；响应加 `results[]`、`next_since`、`has_more`、`entity_cursors`；保留 `applied/rejected`；任一实体截断时 `has_more=true`，该实体 cursor 不推进 | 2001 条变更分页；单实体截断；部分失败；重复重放；墓碑拒绝；旧服务端无 `results` 时保守不清批 | 契约加法；默认关新 UI；可回退客户端 |
| **P0-2b** | reading + reading_sessions 接线 | 新增 `reader/core/reading_session.js`；`reader/services/reading_service.js`；`reader/views/reader_view.js`；`reader/ipc/bridge.js`；`store/reading_repo.rs`；`application/sync_v2_service.rs`；`server/dispatch_read.rs` | Web 端阅读位置入 Outbox；稳定 `session_id`；`delta_ms` 按本地游标；Web `reading_save` 不再写日累计（桌面单机保留 `save_with_daily`）；`reading_sessions` 幂等 | 离线跨章/暂停/重开；重连不丢不重；两设备时长相加；旧 `reading_save` 不再双计 | 默认关；旧同步兜底保留到 2c/2d 完成 |
| **P0-2c** | vocab/SRS 接线 | `reader/services/dictionary_service.js`；`reader/views/vocab_view.js`；`reader/views/study/vocab_panel.js`；`reader/components/dictionary_panel.js`；`reader/views/review_view.js` | 加词/恢复/评分/单词删除/批量删除规范为 `vocab` / `vocab_delete`；wire 字段 `vocab_deletes`；删除带 `lang+lemma+deleted_at` | 离线加词/评分/删除/批量删除后重连；墓碑拒绝；重复重放 | 逐域开关；可回退到直连 |
| **P0-2d** | highlights 接线与错误展示 | `reader/views/reader/highlights.js`；`reader/views/study/notes_panel.js`；`reader/core/sync_outbox_core.js` | 现有 `highlight` / `highlight_delete` 改逐项确认；wire 字段 `highlight_deletes`；失败项保留重试 | 成功+失败混合；整批网络失败；重复重放；用户可见错误 | 默认关；可回退到旧整批清除 |

- **风险/回滚**：契约加法兼容；先保证“部分失败不清整批”，再逐域接线。每个域可单独提交，但全部完成前不得撤旧同步兜底。
- **DoD**：所有纳入 `/api/v1/sync` 的个人学习写入都有 Outbox 去向；断网操作重连后不丢不重；任何部分失败都有逐项结果与用户可见状态；2001 条变更不漏。
- **发布顺序**：2a → 2b → 2c → 2d；每切一个域都跑离线重连测试，未全部完成前保留旧同步兜底。

<a id="p0-3"></a>
## P0-3 · 连接状态面板替换旧同步 UI

- **目标**：新用户只用“打开服务器地址 + 账户登录”即可理解连接状态。
- **数据所有权**：不写业务表；只读 `AiduSyncEngine` 状态、Outbox 计数、cursor 元数据。
- **Provider**：`aidulc:sync-state` 事件 + 共享连接面板。
- **Consumer**：P3-3“我的”、顶栏、管理台。
- **非目标**：不做多服务器漫游；不复用 Prep Studio 的 `remote_server_url`；不删除热备/`.aidu-data`。
- **现状（静态）**：`AiduSyncEngine` 已有 `pending/online/lastSync/lastError` 和 `aidulc:sync-state` 事件；`lastSync` 只在内存；顶栏/旧设置页仍依赖 `AiduSyncService.status()`；旧同步 UI 仍在 `reader/views/settings/sync_tab.js`、`sync_connect.js`。
- **不变量**：
  1. 地址只显示 `window.location.origin`，不可编辑。
  2. 状态来自真实 Outbox/cursor，不用轮询 `AiduSyncService.status()`。
  3. 旧 Worker URL、`ROOT_SECRET`、多后端、拉取合并控件不再出现在活跃 UI。
  4. 连接面板在 admin/reader 两种角色都可达。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P0-3a** | 连接状态核心与共享面板 | 新增 `reader/core/connection_status.js`、`reader/components/connection_panel.js`；`reader/services/sync_engine.js` | 持久化 last success/cursor；事件字段 `pending/online/lastSync/lastError`；面板显示账户、地址、待推、上次成功、最后错误 | 断网/401/部分失败状态区分；pending 计数；last success 恢复 | 纯前端；可单独回退 |
| **P0-3b** | 替换顶栏/设置/管理台旧控件 | `reader/views/shell_view.js`、`reader/views/admin_view.js`、`reader/views/settings_view.js`、`reader/index.html`；`reader/views/admin/data_section.js` | Prep Studio 删除“同步与数据”tab，保留“服务器推送”；服务端 `sync` pane 改名“连接与备份”但保留深链接 | 活跃 UI 无 Worker/ROOT_SECRET/多后端；admin/reader 都可打开；深链接 `#/dashboard?pane=sync` 可用 | 旧控件先隐藏不删；P0-4 再删 |

- **风险/回滚**：纯前端替换可先于旧后端删除；旧代码暂留但不再被调用。
- **DoD**：新用户从地址登录后能看到真实状态并完成备份/导入；活跃 UI 不再表达旧同步模型。
- **发布顺序**：3a → 3b；观察 pending/last success/error 真实后再隐藏旧控件；旧后端保留到 P0-4。

<a id="p0-4"></a>
## P0-4 · 原子删除旧同步运行时、六位配对与命令

- **目标**：旧 CF/HK 同步与新服六位配对码不再可被调用，同时不误删新同步、账户会话或人工搬运。
- **数据所有权**：不写业务表；删除命令/服务/凭据；保留 `sessions`、`sessions_repo`、`sync_v2_service`、`reading_sessions`、`sync_tombstones`。
- **Provider**：无新能力；收敛为唯一“地址 + 账户”入口。
- **Consumer**：P0-5、P0-6。
- **非目标**：不 drop 物理 `sync_state` 表或历史迁移；不批量吊销既有设备会话；不删除在线 AI/推书凭据。
- **现状（静态）**：
  - 旧 CF 同步仍在：`commands/sync_backend.rs`、`server/dispatch_sync.rs`、`application/sync_service.rs`、`infrastructure/sync_v1_client.rs`、`domain/sync.rs`、`store/sync_state_repo.rs`。
  - 新服六位配对仍在：`server/auth.rs::api_pairing_create`、`auth_http.rs` 登录第②步、`server/mod.rs` dispatch、`reader/views/admin/devices_section.js`、`reader/ipc/bridge.js::promptWebLogin`、`server/tests` helper（已在 P0-4 删除，push token 改名为 `api_ingest_key_create`）。
  - 前端旧同步 UI：`reader/views/settings/sync_tab.js`、`sync_connect.js`、`reader/services/sync_service.js`、`reader/core/sync_credential.js`。
- **不变量**：
  1. 活跃代码无 legacy 同步符号；旧命令不可用且不静默成功。
  2. 六位配对码的 create/redeem/UI/test 全部移除；`AIDULC_AUTH_TOKEN` 应急引导保留。
  3. 既有会话、设备吊销、Ingest Key、`remote_server_url`、热备/`.aidu-data` 不受影响。
  4. 物理 `sync_state` 表和历史迁移暂不 drop；从 `users_service::DATA_TABLES` 移除。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P0-4a** | 删除前端旧同步 UI/服务 | `reader/views/settings/sync_tab.js`、`sync_connect.js`、`reader/services/sync_service.js`、`reader/core/sync_credential.js`、`reader/index.html`、`reader/services/misc_service.js`、`reader/ipc/bridge.js`、`reader/tests/sync_credential.test.js`、`_smoke_views.mjs`、`_smoke_no_silent.mjs` | 移除 Worker URL/ROOT_SECRET/六位邀请码/多后端入口；`promptWebLogin` 删除六位码文案；保留 `remote_push_tab` | 前端 vitest；`node tests\_smoke_views.mjs`；grep 活跃路径无旧术语 | 先隐藏后删；可回退旧 UI |
| **P0-4b** | 删除 Rust 旧同步运行时 | `commands/sync_backend.rs`、`server/dispatch_sync.rs`、`application/sync_service.rs`、`infrastructure/sync_v1_client.rs`、`domain/sync.rs`、`store/sync_state_repo.rs`；`main.rs`、`ipc/registry.rs`、`lib.rs`、`server/mod.rs`、`server/acl.rs`、`app_state.rs`、`services/config.rs`、`services/credentials.rs`、`Cargo.toml` 的 `qrcode` | 删 legacy invoke 命令/服务/CF 凭据函数；`config.toml` 未知字段 serde 忽略；`remote_server_url` 保留 | desktop/server 双 feature 编译；F29；旧命令 404/明确不可用；新同步回归 | 无 schema 迁移；回滚镜像即可 |
| **P0-4c** | 删除新服六位配对 | `server/auth.rs`、`auth_http.rs`、`server/mod.rs`、`server/acl.rs`、`server/tests/`、`reader/views/admin/devices_section.js`、`reader/ipc/bridge.js` | 删 `PairingStore`、登录第②步；push token 入口改名 `api_ingest_key_create`；`devices_section` 只保留 push；测试 helper 改为直接 `reader_login` | 配对码不可创建/不可登录；push token 仍可用；既有会话不掉线；server tests 全绿 | 先停止生成，再删后端；可回退镜像 |
| **P0-4d** | F29/基线/测试收口 | `ipc/registry.rs`、`scripts/file_size_baseline.json`、`scripts/check.ps1`、`server/tests`、`reader/tests` | 删除命令后同步 `path`；重新测量文件/函数/clippy；只降不升 | `.\scripts\check.ps1`；`cargo test --release -p aidulc -- --test-threads=1`；server feature | 基线按实测下调；不调高 |

- **风险/回滚**：无 schema 迁移，回滚镜像即可恢复代码；旧凭据清理前必须完成备份与迁移核对。六位配对删除会影响手机登录路径，必须确认所有用户已用账户口令/PIN。
- **DoD**：活跃代码无 legacy 命令/服务符号；六位配对码不可创建/不可登录；`/api/v1/sync` 与 `.aidu-data` 回归通过；基线只降不升。
- **发布顺序**：4a → 4b → 4c → 4d；同一提交删注册、dispatch、实现与测试，避免半注册；先临时数据目录跑 desktop/server 双 feature，再替换 13 应用镜像。

<a id="p0-5"></a>
## P0-5 · 云代码归档、门禁与部署/当前文档收口

- **目标**：仓库不再把旧 CF/mobile 当活跃交付物，部署路径与 13 实机一致，并提取 P3 需要的 CDP helper。
- **数据所有权**：不写业务表；只改脚本、目录、部署文件、文档。
- **Provider**：`scripts/cdp_client.mjs`；统一 compose/路径。
- **Consumer**：P3-1、P0-6、运维。
- **非目标**：不改冻结蓝图 `ARCH_V2_JELLYFIN.md`，不改写 `V2_EXECUTION_LOG.md` 历史；不移动现有书库文件。
- **现状（静态）**：`cloud/worker`、`cloud/mobile` 已归档到 `docs/archive/cloud/`；legacy 脚本已移到 `docs/archive/scripts/`；compose 已统一 `/data/books`。剩余：`scripts/cdp_client.mjs` 尚未提取，活跃 grep 门禁尚未单独脚本化。
- **不变量**：
  1. 活跃路径零旧 CF/Worker/六位登录术语；archive/历史/说明性注释走 allowlist。
  2. `scripts/check.ps1` 不再扫描已归档 cloud；`sync_schema.ps1 -Verify` 仍生效。
  3. 13 上 `pack_dir` 全部落在 `/data/books` 配置根内且存在。
  4. 归档不含 `node_modules`、`.wrangler`、密钥、KV 数据。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P0-5a** | 归档 cloud/legacy 脚本与 grep 门禁 | `cloud/worker`、`cloud/mobile`、`scripts/deploy_mobile.ps1`、`verify_cf_free_tier.mjs`、`verify_sync_local.mjs`、`ux4_screenshots.mjs`、`ux5_screenshots.mjs`、`ux4_m0_mobile_e2e.mjs`、`docs/SELFHOST_CF.md`、`docs/SELFHOST_VPS.md`、`.gitignore`、`.dockerignore`、`scripts/check.ps1` | 活跃路径零命中；archive/测试夹具 allowlist；`/api/v1/sync` 不算违规 | `check.ps1` 的 grep 项；临时目录构建无 cloud；archive 无秘密 | 目录移动可回退；先改引用再移动 |
| **P0-5b** | compose/路径与部署收口 | `docker-compose.yml`、`Dockerfile`、`src-tauri/src/services/config.rs`、`src-tauri/src/bin/aidulc_server.rs` | `/mnt/14t/aidulc/books:/data/books`；`AIDULC_OUT=/data/books`；校验 DB `pack_dir` 全部存在 | compose 静态检查（本机无 docker）；临时端口二进制；迁移备份恢复抽测 | 只换应用/配置；不移动书库 |
| **P0-5c** | 提取零依赖 CDP helper | 新增 `scripts/cdp_client.mjs`；从 `scripts/ux4_screenshots.mjs`、`ux5_screenshots.mjs` 提取 | 连接/导航/截图/取 rect/执行 JS 的最小 API；不引入 Playwright | 用旧脚本场景跑通；Chrome 缺失明确失败 | 纯脚本；可回退旧脚本 |
| **P0-5d** | 文档/CI/基线收口 | `README.md`、`CLAUDE.md`、`docs/ARCHITECTURE.md`、`docs/DESIGN_CONFORMANCE.md`、`docs/ROADMAP.md`、`memory/`、`scripts/check.ps1` | 当前文档不再教 CF 同步/六位登录；`sync_schema -Verify`、F29、file/fn size 全在门禁 | `.\scripts\check.ps1`；文档链接校验；`git diff --check` | 文档可回退；门禁只降不升 |

- **风险/回滚**：目录移动影响脚本/忽略规则；先更新引用再移动。部署只换应用/配置，不移动现有书库文件。本机 `docker` 不可用，compose 只能静态检查，需在 13 上补实测。
- **DoD（2026-12-01 已达成）**：门禁、构建、部署文档一致；README 不再教用户 CF 同步；archive 不含本机秘密；`scripts/cdp_client.mjs` 已被 P3-1 复用；13 上 compose/部署实测通过。
- **发布顺序**：5a → 5b → 5c → 5d；先改 check/ignore/文档引用，再移动 cloud 与脚本；最后更新 13 compose 并校验 `pack_dir`。

<a id="p0-6"></a>
## P0-6 · 外部 CF/VPS 资源退役（运维模块）

- **目标**：确认 13 就是唯一主库，旧 CF/VPS 入口不再存在；没有外部数据源可写。
- **数据所有权**：不写本地业务表；只读/核对 13 与旧目录。
- **Provider**：无。
- **Consumer**：无。
- **非目标**：不碰 13 上的 `sing-box`、`threadfin` 等无关服务；不在本仓库保存任何密钥。
- **现状（静态）**：2026-11-30 实测 13（`10.1.1.13`）可 SSH；`aidulc` 容器健康，挂载
  `/opt/aidulc/data => /data`、`/mnt/14t/aidulc/books => /data/books`；`/srv/aidulc/kv`、
  `/srv/aidulc/cloud-worker`、`/opt/aidulc/cloud-worker` 均不存在；系统服务无
  `cloudflared`/旧 worker；compose 只有 `aidulc`。CF 不再承载同步，13 即主库。
- **不变量**：
  1. 13 是唯一主库；旧 CF/VPS 地址不再被活跃客户端使用。
  2. 旧 KV/Worker 若不存在，不为“退役”制造新的删除动作。
  3. 13 主库健康、书库路径与 DB 一致。
  4. 无关服务健康。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P0-6a** | 13 主库/旧目录盘点 | `rsh 13`；`docs/V2_EXECUTION_LOG.md` 记录 | `docker ps`、compose 挂载、`/opt/aidulc`、`/opt/aidulc-app`、`/srv/aidulc/*`、旧 service 清单 | 只读；记录命令与输出摘要 | 只读；无回滚 |
| **P0-6b** | 确认旧入口不承载数据 | 13；旧 CF/VPS 账户（如有） | 无 `cloudflared`/cloud-worker/KV 目录；客户端只用 13 | 旧地址无活跃写入；13 登录/catalog/sync 正常 | 若发现旧资源，转回 6a 备份 |
| **P0-6c** | 记录与关闭模块 | `docs/V2_EXECUTION_LOG.md`、`docs/V2_EVOLUTION_PLAN.md` | 审计结论、命令输出、日期；无外部删除动作 | 记录可复查 | 纯文档；可回退 |

- **风险/回滚**：本次未发现旧 CF/VPS 资源；若未来发现，先只读备份、逐用户计数核对，再删除。
- **DoD**：13 主库健康；旧 CF/VPS 地址不再承载数据；审计记录含命令与日期。
- **发布顺序**：6a → 6b → 6c；本次已在 2026-11-30 完成。

---

# 七、P1：听书模式（连播 + 睡眠定时）

<a id="p1-1"></a>
## P1-1 · 连续播放队列与跨章切换

- **目标**：新增显式“听书”模式，从当前句开始连续播放，跨章、断点、失败与竞态都有确定行为。
- **数据所有权**：不新增表；阅读位置/时长走 P0-2 的 sync 契约。
- **Provider**：`ContinuousPlayback` 纯状态机 + 章末事件。
- **Consumer**：P1-2、P3-4。
- **非目标**：不做原生后台音频服务、播客/RSS、自动跳过坏章节；不改变默认精读/逐句跟读行为。
- **现状（静态）**：`player.js::loadChapter` 的 `ended` 只尝试回调句末，没有章末事件；`ReaderView._jumpChapter` 只手动切章；`stepSentence` 在章内边界直接 return；`_loadChapter` 未 await 音频就绪；无下一章预载。
- **不变量**：
  1. 听书模式强制 `pace=flow`，清除 one-shot/跟读目标；关闭听书不悄悄改用户精读偏好。
  2. 章末先保存旧章最终位置，再加载下一章；旧 `ended`/加载结果按 generation 丢弃。
  3. 连续无音频/加载失败必须停止并给重试，不能无限跳。
  4. 进度写入复用 P0-2，不在切章时重复累计时长。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P1-1a** | 纯状态机 | 新增 `reader/core/continuous_playback.js` | 输入 START/CHAPTER_ENDED/CHAPTER_LOADED/LOAD_FAILED/PAUSE/RESUME/STOP/MANUAL_JUMP/BOOK_END；输出加载/播放/保存/停止/报错动作 | vitest 全转移；重复 ended；旧 generation；书末 | 纯逻辑；默认关 |
| **P1-1b** | Reader 接入 | `reader/views/reader/player.js`、`reader/views/reader_view.js`、新增 `reader/views/reader/listening_mode.js` | 听书开关；`pace=flow`；切章 await `audioReady`；旧事件丢弃 | fake Audio 的 ended/error/play；快速手动切章；暂停恢复 | 默认关；可回退精读 |
| **P1-1c** | 下一章预取与失败策略 | `reader/views/reader/chapter_loader.js`、`reader/views/reader/player.js` | 独立 prefetch 缓存；不占 `_loadingChapter`；音频预取 hook 留给 P1-3 | 无音频章；连续失败；预取竞态；书末停止 | 默认关；可回退按需加载 |

- **风险/回滚**：状态机错误会重复/跳章；功能默认关闭，可独立回退。真实后台能力不能由单测证明。
- **DoD**：目标设备上跨至少两章连续播放，失败可见可重试，次日同书同位置续播；单句/影子模式回归不变。
- **发布顺序**：1a → 1b → 1c；桌面/Android 稳定后再开 iPhone 真机验证。

<a id="p1-2"></a>
## P1-2 · 睡眠定时与锁屏元数据

- **目标**：提供 15 / 30 / 60 分钟 / 本章末定时，并补齐锁屏书名、章节、封面和进度。
- **数据所有权**：不写服务端表；定时状态在设备内存。
- **Provider**：`SleepTimer`、MediaSession 元数据/动作。
- **Consumer**：P3-4。
- **非目标**：不承诺后台 JS 精确淡出；淡出仅前台增强，不是验收条件。
- **现状（静态）**：无定时器；MediaSession 只有 title/artist/album 和 play/pause/prev/next，未设置 artwork 或 position state（`reader/views/reader/media_session.js`）。
- **不变量**：
  1. 定时用绝对 deadline；后台延迟时在首次可执行事件暂停，并明确提示。
  2. “本章末”在加载下一章前停止；与手动暂停/切章/退出竞态可取消。
  3. 用户暂停时倒计时继续，除非显式取消。
  4. 所有 Media Session 能力判断失败静默降级。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P1-2a** | 睡眠定时核心/UI | 新增 `reader/core/sleep_timer.js`、`reader/views/reader/sleep_timer.js`；`reader/views/reader/listening_mode.js`、`player.js`、相关 CSS | 15/30/60/本章末；deadline；剩余时间/取消；到点暂停 | deadline 边界；取消；暂停/恢复；本章末不加载下一章；重复事件 | 默认关；可回退无定时 |
| **P1-2b** | MediaSession 元数据/动作 | `reader/views/reader/media_session.js`、`reader/views/reader_view.js`、`player.js` | 书名/章节/封面；`setPositionState`；听书 next/prev 切章，精读切句 | 缺失/部分动作不支持；听书/精读语义；封面缺失 | 能力判断；可回退基础 metadata |

- **风险/回滚**：iOS/Safari 后台定时器可能冻结；必须真机记录实际停止延迟，不能写“精确到点”。
- **DoD**：四档定时行为可测；锁屏显示正确章节/封面且听书 next/prev 切章；支持设备熄屏连续播放 30 分钟；iOS 限制与实测结果写入报告。
- **发布顺序**：2a → 2b；先前台定时与 MediaMetadata，再开“本章末”；后台延迟策略与真机报告同步发布。

<a id="p1-3"></a>
## P1-3 · 离线音频预取与设备播放偏好

- **目标**：已下载书在线时也优先用新鲜缓存，下一章提前准备；倍速和耳机延迟按设备记忆。
- **数据所有权**：设备本地 IndexedDB/localStorage；不写服务端全局时间轴。
- **Provider**：缓存键、`PlaybackPrefs`。
- **Consumer**：P2-5、P3-4。
- **非目标**：不自动下整本 45MB 书包；只预取下一章；不把设备延迟写回全局书包时间轴。
- **现状（静态）**：`_offlineAudioUrl` 仅在 `navigator.onLine === false` 时读取 IndexedDB；速度存在用户级 `reader_settings`；`TimingController` 调服务端 `timing_offset_set/reset`；`DB_VERSION=1`。
- **不变量**：
  1. 缓存键含 `book_id + content_sha256 + audio_variant + path`。
  2. 在线先验 SHA，新鲜则用 blob URL，过期回源并提示更新。
  3. 预取限制并发与体积；失败不影响当前章。
  4. 设备偏好不同步；全局时间轴仍仅管理员可改。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P1-3a** | 音频缓存键与预取 | `reader/services/offline_store.js`、`reader/core/audio_format.js`、`reader/views/reader/player.js`、`chapter_loader.js` | 新缓存键命名空间；在线缓存优先；下一章预取；AAC/Opus 选择 | 在线/离线同源；stale SHA；AAC/Opus；预取取消；配额失败 | 不升 DB_VERSION；旧键只读兼容 |
| **P1-3b** | 设备播放偏好 | 新增 `reader/core/playback_prefs.js`；`reader/views/reader/timing_controller.js`、`reader/views/reader_view.js`、`player.js` | speed + 按书/章本地 timing offset；用户设置作默认值 | 两设备速度/延迟隔离；重置；清理缓存 | 设备本地；可清除重来 |

- **风险/回滚**：本模块不升 DB_VERSION；新缓存写入 `sha + variant` 键命名空间，旧键只读兼容；P2-5 再统一升级 v2 manifest，避免两次迁移打架。
- **DoD**：飞行模式跨章播放已缓存音频；两台设备可保留不同倍速/延迟；不产生全局时间轴污染。
- **发布顺序**：3a → 3b；先加设备偏好与新缓存键（不升 DB_VERSION），双写验证后再开在线缓存优先/下一章预取；P2-5 的 IndexedDB v2 必须在本模块之后。

---

# 八、P2：专业书库控制台

<a id="p2-1"></a>
## P2-1 · 统一书目可见性、媒体与上传权限

- **目标**：所有读路径执行同一账户可见性策略，媒体/上传不再只靠前端隐藏。
- **数据所有权**：只读 `editions/users/reading_state`；不写业务表。
- **Provider**：`can_view_book` 纯策略（复用/提升现有 `book_visible`）。
- **Consumer**：P2-2、P2-3、P2-6、P2-7。
- **非目标**：不新增多租户或公网防护；不在这卡做筛选 UI。
- **现状（静态）**：
  - `v1_catalog::book_visible` 已存在，只按 languages/allowed_tags 过滤，没有 admin bypass，也没有被 `dispatch_read/media` 复用。
  - `library_list/library_open/load_bookpack/load_bookpack_chapter` 只按 ID 找 pack；`read_audio/read_audio_range/read_image` 信任客户端 `basePath`。
  - `get_bundle` 对隐藏书返回 403，不是 404。
  - 前端 `reader/components/reader_renderer.js`、`reader/views/review_view.js`、`reader/views/library/cover.js`、`reader/views/reader/player.js` 仍传 `basePath`。
- **不变量**：
  1. 同一账户在所有入口看到同一书单。
  2. 知道 ID 也读不到隐藏书；隐藏资源统一 404。
  3. 管理员管理接口可显式 bypass，但不能复用 reader 策略绕过。
  4. 网页上传/删除/改标签/导出要求 admin；ingest key 只按既有 manifest/push 权限工作。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P2-1a** | 统一可见性策略 | 新增/提升 `application/catalog_service.rs::can_view_book`；`server/v1_catalog.rs::book_visible` 改为调用它；`store/users_repo.rs` 只读 | languages + allowed_tags；admin bypass 显式；空 tags 语义保持 | 单语种/标签受限账户；admin/reader 矩阵；空 tags | 纯策略；可回退旧 `book_visible` |
| **P2-1b** | 收口 list/open/chapter/bundle/media | `server/v1_catalog.rs`、`server/v1_books.rs`、`server/dispatch_read.rs`、`server/media.rs` | 所有入口调用 `can_view_book`；隐藏 404；`get_bundle` 403→404；`basePath` 改 edition ID + 服务端根 | 知道 ID 读隐藏书 404；媒体/章节/封面拒绝；管理员仍可管理 | 逐入口收紧；可回退单入口 |
| **P2-1c** | 媒体/上传角色 | `server/media.rs`、`server/v1_books.rs`、`server/dispatch_read.rs`、`server/acl.rs` | `import-zip`、删除/改标签/导出 admin；`read_image/read_audio/read_audio_range` 只接受 edition ID + 相对路径 | reader/ingest 上传拒绝；任意 `basePath` 拒绝；admin 通过 | 默认先拒绝；可回退白名单 |
| **P2-1d** | 前端调用方统一 edition ID | `reader/services/library_service.js`、`reader/ipc/bridge.js`、`reader/components/reader_renderer.js`、`reader/views/review_view.js`、`reader/views/library/cover.js`、`reader/views/reader/player.js` | 移除 `basePath` 传参；统一 `editionId + relPath`；`write_cover_thumb` 也走 edition | DOM 冒烟；阅读器封面/音频/复习音频；桌面/服务端双形态 | 双写 edition ID + basePath，稳定后删 basePath |

- **风险/回滚**：会收紧现有 invoke 行为，可能暴露旧前端依赖；先让所有活跃调用方带 edition ID，再删 basePath 信任。
- **DoD**：同账户在所有入口看到同一书单；知道 ID 也读不到隐藏书；上传/删除/导出角色矩阵全绿。
- **发布顺序**：1a → 1b/1c → 1d；每收紧一个入口先确认活跃前端已带 edition ID，避免误伤现有阅读。

<a id="p2-2"></a>
## P2-2 · Catalog DTO、详情 API 与元数据物化

- **目标**：提供稳定、精简的 catalog/detail 契约，并消除列表全量解析 bookpack 与 N+1。
- **数据所有权**：只读 `editions/reading_state`；v42 迁移由 `store_mod` 执行；`editions` 仍由 `editions_repo` 写。
- **Provider**：`GET /api/v1/catalog`、`GET /api/v1/books/:id`、`GET /api/v1/admin/books/:id`。
- **Consumer**：P2-4、P2-5、P2-6、P2-7。
- **非目标**：P2 不新增服务端分页或搜索查询协议；筛选/排序由 P2-4 的纯前端逻辑完成；不把桌面 `library_view.js` 改成服务端控制台。
- **现状（静态）**：
  - `catalog_entry` 先 `serde_json::to_value(e)` 再补字段，内部 `pack_dir/source_id/profile_id` 等全部泄漏（`v1_catalog.rs:70-105`）。
  - 每本书读 `bookpack.json` 取封面/句数/音频时长，列表 N+1（`v1_catalog.rs:77-85`）。
  - `dispatch_read::edition_list_json` 有第二套同样的全量投影（`dispatch_read.rs:78-127`）。
  - 无阅读记录时 `last_opened_at` 不返回，契约却写 0。
  - `aac_status` 在 `api_v2_sync` 只列 3 态，`api_v1` 列 4 态；计划需要 6 态。
- **不变量**：
  1. catalog/detail 不返回内部字段；只返回契约列出的字段。
  2. 稳态列表不读整本 bookpack；元数据来自 v42 物化列。
  3. 最近读只用 per-user `reading_state.last_opened_at`，禁止 legacy edition 时间串号。
  4. v42 迁移/回填幂等、可恢复；缺文件标 unknown，不伪造 0/成功。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P2-2a** | 显式 catalog DTO | `application/catalog_service.rs`、`server/v1_catalog.rs`、`server/v1_books.rs`、`server/dispatch_read.rs::edition_list_json`、`contracts/api_v2_sync.schema.json`、`contracts/api_v1.schema.json` | 明确字段；移除 `pack_dir/source_id/profile_id`；`last_opened_at` 无记录返回 0；`aac_status` 统一 `bundled/ready/pending/failed/unavailable/not_applicable` | 显式 DTO 无内部字段；无记录 0；六态；ACL；契约校验 | 双写 DTO + 旧投影；稳定后删旧 |
| **P2-2b** | v42 元数据物化 | `store/store_mod.rs` 新增 `migrate_v42_catalog`；`store/editions_repo.rs` 加列/回填 | sentence/audio/cover/metadata 时间字段；缺文件 unknown；迁移可重跑 | v42 重放；回填幂等；缺文件；旧库升级 | schema 变更；升级前热备；回滚脚本 |
| **P2-2c** | 详情 API 与 N+1 | `application/catalog_service.rs`、`server/v1_books.rs`、新增 `server/v1_admin_books.rs`、`server/mod.rs` | `GET /api/v1/books/:id`、`GET /api/v1/admin/books/:id`；不返回完整 bookpack；批量取进度 | 详情正反例；隐藏 404；无 N+1；长详情 | 新端点；旧列表保留到 P2-4 |

- **风险/回滚**：v42 是 schema 变更，升级前热备 + `.aidu-data`；回填大批书籍可能耗时，必须可恢复/可重跑。
- **DoD**：API 契约与实现一致；详情字段齐全；稳态无 N+1/整本解析；P2 不背额外分页协议。
- **发布顺序**：2a → 2b → 2c；先加 v42 列、向后兼容 DTO 与 detail，再回填元数据；确认 catalog/detail 稳定后才让 P2-4 切数据源。

<a id="p2-3"></a>
## P2-3 · 网页上传与 PUT 推书元数据收口

- **目标**：两种入库路径产出相同的语言、标签、作者、SHA 与体积，不再“成功但元数据半写”。
- **数据所有权**：`editions` 由 `editions_repo` 写；`book_ingest_service` 只编排。
- **Provider**：`BookIngestService`。
- **Consumer**：P2-2、P2-7。
- **非目标**：不改 prep 打包格式；不新增自定义转码参数。
- **现状（静态）**：`server/v1_books.rs::apply_new_push` 与 `server/media.rs::register_uploaded_zip` 各自处理元数据；`editions_repo::set_tags` 只做单次 UPDATE；`library-changed` 事件已存在。
- **不变量**：
  1. 网页上传与 PUT 推书产出相同元数据。
  2. 重推按 G7 保留管理员手工标签并合并声明标签。
  3. 任何一步失败返回结构化错误，不留下半成品。
  4. 旧书记录不全时显示 unknown，不猜。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P2-3a** | 共享 ingest service | 新增 `application/book_ingest_service.rs` | 解析 bookpack 声明 → 校验/规范化 language/tags/author → SHA/体积 → 原子更新 edition | 单测：缺字段、非英语、SHA、并发 tags | 纯服务；可回退各路径 |
| **P2-3b** | 上传/PUT 接线 | `server/media.rs::register_uploaded_zip`、`server/v1_books.rs::apply_new_push`、`server/mod.rs` | 两条路径共用 ingest；重推保留管理标签；发 `library-changed` | 上传 vs PUT 元数据一致；重推保留标签；失败不报成功 | 双写校验；稳定后切 |
| **P2-3c** | 旧书回填与契约 | `contracts/bookpack.schema.json`、`contracts/api_v1.schema.json`、`application/book_ingest_service.rs` | 旧书缺口标 unknown；push_result 字段不变 | 旧书回填；契约校验；缺文件 | 回填可重跑；失败只标 unknown |

- **风险/回滚**：历史上传书记录不全，需要 backfill 或明确显示 unknown，不能猜。
- **DoD**：新书两条路径元数据一致；旧书缺口可见；推书/上传失败不会留下半成品。
- **发布顺序**：3a → 3b → 3c；先让 PUT 与 Web 上传共用 ingest service 并双写校验，再切 `register_uploaded_zip`。

<a id="p2-4"></a>
## P2-4 · 书架搜索、筛选、排序与请求取消

- **目标**：书架真正消费 v1 catalog，具备专业找书体验。
- **数据所有权**：不写表；只读 catalog/reading_state。
- **Provider**：`LibraryQuery` 纯函数。
- **Consumer**：无（UI 内部）。
- **非目标**：不在书架放管理删除/批量标签；移动视觉收口归 P3。
- **现状（静态）**：`AiduLibraryService.list` 仍走 `AiduBridge.library.list` → `library_list`，不是 `/api/v1/catalog`；`bookshelf_view.js` 有搜索/最近读，但没有统一 filter/sort/URL 状态；无请求 generation/AbortController。
- **不变量**：
  1. 筛选/排序/搜索状态可 URL 恢复。
  2. 旧响应不得覆盖新请求。
  3. 所有按钮有反馈；未完成的筛选不显示。
  4. 进度角标用规范化 percent；最近读不读 legacy edition 时间。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P2-4a** | 纯查询逻辑 | 新增 `reader/core/library_query.js` | search title/author/tags；language/tag/progress/sort；URL 序列化/反序列化；facet | vitest 全组合；空态；URL round-trip | 纯逻辑；默认关 |
| **P2-4b** | 书架 UI 与请求取消 | `reader/views/bookshelf_view.js`、新增 `reader/views/library/filters.js`、`reader/services/library_service.js` | 切 v1 catalog；debounce；AbortController/generation；空/错/重置；进度角标 | DOM 冒烟；并发搜索旧响应不覆盖；深链接恢复；无结果 | feature flag；可回退旧书架 |

- **风险/回滚**：v1 catalog 未上线前必须 feature flag/隐藏新控件，不能出现点了没反应的 UI。
- **DoD**：找书路径完整；筛选排序可深链接恢复；旧请求不串状态；所有按钮有反馈。
- **发布顺序**：4a → 4b；先切 v1 catalog 与纯 query，再逐个开搜索/标签/进度/排序；未完成的筛选不显示。

<a id="p2-5"></a>
## P2-5 · 书详情抽屉与离线书包可靠性

- **目标**：详情信息完整，离线状态真实，飞行模式能重建书架并打开书。
- **数据所有权**：设备 IndexedDB；服务端只读 bundle/editions。
- **Provider**：离线 manifest v2、详情抽屉。
- **Consumer**：P3-4。
- **非目标**：普通用户详情不做导出/删除/重跑/转码；只显示只读信息与离线操作。
- **现状（静态）**：
  - `DB_VERSION=1`；`books` keyPath=`id`；`chapters`=`id:idx`；`media`=`id:rel`；`bookpack:<id>` 在 `kv`；没有 `user_id` 命名空间。
  - `downloadBook` 先写 books 记录，再逐个下载；单文件失败 `continue`，最后仍可读；没有 manifest/status。
  - `bookRemove` 不删 `bookpack:<id>`，不返回 freed/errors。
  - `offlineFallback` 返回 `{...bp.head, pack_dir:'', offline:true}`，不是 `{bookpack,basePath,bookId,offline}`。
  - `get_bundle` 只枚举 `images/covers/assets/audio`，不含根封面/`audio_aac`；没有 hash/required/manifest。
- **不变量**：
  1. 任何 partial/stale/corrupt 不得显示 ready。
  2. 换账号不串缓存；A 释放不影响 B。
  3. 离线书架/阅读器形状与在线一致。
  4. 释放清理 books/chapters/media/bookpack 全键；失败可重试。
  5. 不把逻辑下载字节、IndexedDB 估算、origin quota 混为精确物理占用。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P2-5a** | 离线键模型/manifest/staging | `reader/services/offline_store.js`、新增 `reader/core/offline_download_core.js`、`reader/ipc/bridge.js::offlineFallback`、`server/v1_catalog.rs::get_bundle` | v2 全键按 `user_id` 命名空间；状态 `none/downloading/ready/stale/incomplete/corrupt/released`；manifest expected/missing/failed/hash；staging 后 ready；bundle 增 hash/required/真实变体/根封面/audio_aac | 中断/404/配额不足不 ready；换账号不串；AAC-only 可播；stale prune；释放失败可重试；离线形状 | DB v2 兼容迁移；旧包只读；失败保留旧包 |
| **P2-5b** | 详情抽屉与离线书架快照 | 新增 `reader/views/library/book_detail_drawer.js`、`offline_controls.js`；`reader/views/bookshelf_view.js`、`reader/services/offline_store.js` | 封面/作者/语种/标签/章节/句数/时长/服务器占用/离线估算/SHA/AAC/health/进度/客户端状态；catalog 快照 | 长详情/缺封面；离线书架；详情只读；管理动作不出现 | 默认关；可回退旧卡片 |

- **风险/回滚**：IndexedDB 版本升级要兼容旧库；失败必须保留可用旧包，不能先删后下。多账户缓存会占更多空间，需在 UI 显示估算并提供释放。
- **DoD**：飞行模式可找书、开书、听已缓存音频；任何 partial/stale/corrupt 状态如实可见；释放不留下不可见孤儿。
- **发布顺序**：5a → 5b；先加 v2 兼容迁移与 manifest 校验，再开详情抽屉/离线状态；旧包保持只读，确认新下载完整后才切 ready 判定。

<a id="p2-6"></a>
## P2-6 · 管理台批量标签

- **目标**：管理员可安全地批量改书库标签，并理解可见性影响。
- **数据所有权**：`editions` 由 `editions_repo` 写；标签不是独立表，仍是 `editions.tags`。
- **Provider**：`GET /api/v1/admin/book-tags`、`POST /api/v1/admin/books/batch-tags`。
- **Consumer**：P2-4（标签 facet）。
- **非目标**：不做全局标签重命名/删除域；不复用 highlight tags。
- **现状（静态）**：`editions_repo::set_tags` 只做单次 UPDATE；`server/v1_admin.rs::update_book` 只处理 tags/author，不发 `library-changed`；`apply_tag_operation` 不存在；没有标签词表端点。
- **不变量**：
  1. 批量操作先校验全部 ID，再事务应用 add/remove/replace。
  2. 未知 ID 全失败，不部分写。
  3. trim、大小写不敏感去重、数量/长度上限；幂等。
  4. 移除标签前提示可能对受限账户隐藏该书；发 `library-changed`。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P2-6a** | Repo 事务/API/权限 | `store/editions_repo.rs` 新增 `apply_tag_operation`；新增 `server/v1_admin_books.rs`；`server/mod.rs`；`contracts/api_v2_library.schema.json` | 批量 add/remove/replace；`operation_id` 幂等；admin only；返回 updated/visible_impact；`book-tags` 从 `editions.tags` 聚合，不新增表 | admin/reader 权限；未知 ID 全失败；重复幂等；字段不误改 | 新端点；默认仅 admin；可回退 PATCH |
| **P2-6b** | 管理台 UI | `reader/views/admin/books_section.js`、新增 `reader/views/admin/book_tags_panel.js` | 选择/标签面板/影响预览/确认；更新数量；可见性提醒 | DOM 冒烟；批量选择；影响提示；失败回滚 | 默认关；可回退单本 PATCH |

- **风险/回滚**：标签直接控制 allowed_tags 可见性，误删影响面大；确认文案必须列出影响。
- **DoD**：批量操作原子、可撤销（重新 apply）；UI 显示更新数量与可见性提醒；单本 PATCH 也走同一校验/事件。
- **发布顺序**：6a → 6b；先上 repo 事务/API/权限测试，再开管理台选择与标签面板。

<a id="p2-7"></a>
## P2-7 · 存储用量、Web 导出与删除语义

- **目标**：管理台能看到真实存储，导出不爆内存，删除不误报成功也不误删学习数据。
- **数据所有权**：`library_storage_service` 只读文件系统/editions；删除仍由 `library_asset_service` 单事务；`editions` 由 repo 写。
- **Provider**：`GET /api/v1/admin/storage`、`GET /api/v1/admin/books/:id/export`、删除结果。
- **Consumer**：P3-3 管理台。
- **非目标**：不在薄客户端书详情暴露全局删除；不做自定义转码。
- **现状（静态）**：
  - 无 storage 端点；`disk_free_bytes` 在 Linux 恒返 0。
  - `GET /api/v1/admin/books/:id/export` 已存在，但把整个 zip `tokio::fs::read` 成 `Vec` 再 `Body::from`。
  - `LibraryService.exportBook` 仍调 `book_export` invoke；Web 端 `/api/invoke/book_export` 不在 dispatch。
  - `delete_edition` 清 `reading_state/reading_daily/timing_offsets/jobs/editions`，未清 `reading_sessions`；不删 highlights/vocab。
- **不变量**：
  1. 总/每书用量可解释；共享 `pack_dir` 只计一次。
  2. 缺文件/权限/损坏 JSON 显示 unknown/error，不伪装 0。
  3. 导出流式，内存有界；admin-only。
  4. 删除提示与实际一致；文件清理失败不静默成功。
  5. 删除保留 highlights/vocab；清进度/书签/日累计/reading_sessions/文件。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P2-7a** | 存储扫描 | 新增 `application/library_storage_service.rs`；`server/v1_admin.rs`；新增 `reader/views/admin/storage_panel.js`；`contracts/api_v2_library.schema.json` | `GET /api/v1/admin/storage?refresh=false`；total/free/used、capacity_known/scan_errors；pack/transcode/temp/database/orphan/每书；shared 去重；spawn_blocking + TTL | shared 不重复；双卷容量；缺文件/权限；扫描不阻塞 runtime | 只读；可回退隐藏面板 |
| **P2-7b** | Web 流式导出 | `server/v1_admin.rs::export_book`、`application/book_transfer_service.rs`、`reader/services/library_service.js`、`reader/views/library/import_export.js`、`reader/views/library_view.js` | Web 调 `/api/v1/admin/books/:id/export`；桌面保留 `book_export`；流式响应 + Content-Disposition | Content-Disposition；大包内存有界；admin-only；桌面导出不变 | 双路径；可回退旧 invoke |
| **P2-7c** | 删除语义 | `application/library_asset_service.rs`、`server/v1_books.rs`、`reader/views/admin/books_section.js` | 删除事务补 `reading_sessions`；返回文件清理失败；发 `library-changed`；客户端清离线副本 | 保留笔记/词汇；文件失败不报完成；迟到会话拒绝；离线状态更新 | 先扩 6 个单测；可回退删除 UI |

- **风险/回滚**：删除是数据丢失敏感路径，先扩展现有 6 个单测再改；导出/扫描不得阻塞 axum runtime。
- **DoD**：总/每书用量可解释；导出可下载且内存有界；删除提示与实际一致；失败可见。
- **发布顺序**：7a → 7b → 7c；先上只读 storage/流式 export，再改删除结果与文案；删除语义单测/事务测试全绿后才启用新确认流程。

---

# 九、P3：390×844 移动端走查

<a id="p3-1"></a>
## P3-1 · 390×844 CDP 验收基线与截图报告

- **目标**：先建立可重复、可量化的 P3 基线，不靠“看起来没问题”。
- **数据所有权**：不写业务表；生成 `docs/measurements/` 报告与截图。
- **Provider**：`scripts/p3_mobile_acceptance.mjs`、CDP 报告。
- **Consumer**：P3-2、P3-3、P3-4。
- **非目标**：不引入 Playwright/Service Worker/前端构建链；本卡不改 UI。
- **现状（静态）**：有 `scripts/ux4_screenshots.mjs`、`ux5_screenshots.mjs`、`ux4_m0_mobile_e2e.mjs`；P0-5 提取 `scripts/cdp_client.mjs`；没有 390×844 的统一断言/JSON 报告。
- **不变量**：
  1. 390×844 / DPR3 / mobile+touch；加 375×812、844×390、768×1024 coarse-pointer 与 760/767.98/768/800 边界。
  2. 断言根页面无横向溢出、可见交互目标 ≥44×44、末尾控件不被底栏挡、安全区、浮层退出、模态可滚动/焦点。
  3. 允许显式横向滚动容器，不允许 document 溢出。
  4. Chrome 缺失必须明确失败，不得静默跳过。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P3-1a** | CDP 验收脚本/报告 | 新增 `scripts/p3_mobile_acceptance.mjs`；复用 `scripts/cdp_client.mjs`；新增 `docs/measurements/v2-mobile-390/` | 视口矩阵；root overflow；target size；底栏/safe-area；浮层；JSON + 截图 | 脚本在 fixture 上稳定产出报告；旧 420×860 证据不计入 | 非阻断运行；P3 收尾接 check.ps1 |
| **P3-1b** | 真实 fixture 与断言 | `src-tauri` 临时 server fixture；`reader/tests`；`docs/measurements/v2-mobile-390/` | admin/reader、多语种、长标题、ready/partial/no-audio、due vocab、notes/bookmarks、persisted bench | 角色×页面×状态；长文本；无音频；失败原因可复现 | 临时目录/端口；不写生产库 |

- **风险/回滚**：headless 的 safe-area 为零，不能代替真机；报告必须区分 headless 与 device。
- **DoD**：每个失败有复现步骤并映射到 P3-2/P3-3/P3-4；截图包可复查；Chrome 缺失明确失败。
- **发布顺序**：1a → 1b；先以非阻断脚本产出 baseline，修复期间持续重跑；P3 收尾后再接入 `check.ps1`。

<a id="p3-2"></a>
## P3-2 · 触控语义、模态与阅读器浮层生命周期

- **目标**：手机能完成核心交互，退出页面不残留遮挡。
- **数据所有权**：不写表；前端交互。
- **Provider**：统一 modal API、mobile toolbar。
- **Consumer**：P3-3、P3-4。
- **非目标**：本卡不做完整 CSS 视觉收口。
- **现状（静态）**：
  - 复习卡是 `div`，只有键盘翻面；无 tap/click。
  - `AiduModal.confirm` 只返回 `{close}`（`modal.js:95`），`review_view._edit` 却用 `m.box` 把 input 塞进 message（`review_view.js:516-537`），输入从未挂载。
  - `ReaderView.cleanup` 未统一关闭 dictionary/highlights/bookmarks/stats/command palette/chapter menu/silent card/onboard。
- **不变量**：
  1. 触控可完成翻卡、查词、模式切换、所有 more 操作。
  2. 模态返回稳定 `{close,box,overlay}` 或支持 `body`；输入可见且聚焦。
  3. 路由退出无 body 浮层泄漏。
  4. 所有自定义可点元素语义按钮 + 44×44 hit area。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P3-2a** | Modal API 与复习触控 | `reader/components/modal.js`、`reader/views/review_view.js`、`reader/views/vocab_view.js`、`reader/tests/_smoke_views.mjs` | `confirm` 返回 `{close,box,overlay}` 或 `body`；复习卡 role=button/tap；250ms 锁；输入聚焦 | 真实点击/touch 翻卡；编辑输入可见且聚焦；smoke stub 与生产 API 一致 | 默认开；可回退旧 modal |
| **P3-2b** | 浮层清理与移动 toolbar | `reader/views/reader_view.js::cleanup`、`settings_overlay.js`、`support_panel.js`、`command_palette.js`、新增 `reader/views/reader/mobile_toolbar.js` | 统一关闭/移除所有浮层；toolbar 提供模式/书签/笔记/搜索/统计/静默卡/校准；bench 可退出 | 每个浮层打开后返回书架/学习无残留；键盘输入不触发快捷键；触控退出 | 默认关 toolbar；可回退 |

- **风险/回滚**：modal API 影响面广，先加生产 DOM 测试再改调用方；不允许 stub 掩盖真实返回形状。
- **DoD**：触控可完成复习、查词、阅读模式切换与所有 more 操作；路由退出无 body 浮层泄漏。
- **发布顺序**：2a → 2b；先修 modal API 与复习触控，再集中清理浮层，最后加 mobile toolbar；每步都用真实 Chrome 触控回归。

<a id="p3-3"></a>
## P3-3 · 登录/书架/学习/管理页响应式收口与 `me`

- **目标**：Client 壳与各页面在 390×844 下可滚动、可点、可读，底栏不遮挡；reader 角色有可达“我的”。
- **数据所有权**：不写表；只改模块声明/路由/CSS。
- **Provider**：`runtime_capabilities.modules` 增加 `me`。
- **Consumer**：P3-4。
- **非目标**：不重做桌面视觉；不做完整屏幕阅读器认证；PWA 暂保持 `portrait-primary`。
- **现状（静态）**：
  - `runtime_profile::derive(ReaderServer)` 返回 `["bookshelf","study","reader","vocab","admin"]`，没有 `me`。
  - `reader/core/runtime_modules.js` 的 `MODULES` 没有 `me`，`ALIASES` 也没有。
  - `#app` 是 `height:100vh; overflow:hidden`；auth 模式滚动/安全区/底栏预留不完整；无全局 `.hidden` 规则。
  - `study → vocab → review` 激活态不一致；`admin/users_mgr` 仍用 `window.prompt`。
- **不变量**：
  1. reader 角色可到 `#/me`；admin 页面不可达；管理员两者都可达。
  2. 390×844 各页无意外横滚；最后控件可达；触控目标 44×44。
  3. 软键盘打开不挡提交；安全区完整；toast 在底栏之上。
  4. 深链接 tab 自动滚入可视区；学习/复习导航一致。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P3-3a** | `me` 模块/路由/守卫 | `domain/runtime_profile.rs`、`reader/core/runtime_modules.js`、`reader/main.js`、`reader/views/shell_view.js`、新增 `reader/views/me_view.js` | ReaderServer modules 加 `me`；`MODULES`/`ALIASES`/路由守卫同步；reader 不能进 admin；me 可进 | 角色测试：reader 访问 admin 被拒、me 可达；admin 两者可达；深链接 | 加法模块；前后端同发布；可回退 |
| **P3-3b** | 响应式壳/页面收口 | `reader/styles/app,mobile,library,settings,prep,tokens.css`、`reader/views/auth/login_view.js`、`study/study_view.js`、`vocab_view.js`、`admin_view.js`、admin sections | 100dvh + 100vh fallback；安全区；底栏/toast；全局 `.hidden`；44×44；16px 输入；长文本 wrap；modal 内部滚动；native prompt 改 modal；study/vocab/review 激活态 | CDP 各页 root overflow/target/底栏/键盘模拟；长文本 fixture；admin/reader 两角色；844×390 回归 | 移动 media/component 作用域；可回退单页 |

- **风险/回滚**：全局 CSS 容易误伤桌面，所有改动限定 mobile media/component 作用域并跑边界宽度；角色模块改动必须前后端同提交。
- **DoD**：390×844 各页无意外横滚，最后控件可达，触控目标达标，键盘打开不挡提交；reader 有可达“我的”，学习/复习导航一致。
- **发布顺序**：3a → 3b；先补 me 路由与角色测试，再修 auth/shell，再逐页收口；P2 新 UI 稳定后才做最终 admin/reader 截图签字。

<a id="p3-4"></a>
## P3-4 · 阅读器移动布局、触控入口、Android APK 与真机签字

- **目标**：阅读器核心操作单手可达，长文/浮层/播放控制在窄屏不重叠；同时交付可安装的 Android 薄客户端 APK。
- **数据所有权**：不写表；前端布局/交互 + Android WebView 外壳。
- **Provider**：阅读器移动布局/触控入口 + `android/` WebView APK。
- **Consumer**：无（最终验收）。
- **非目标**：不承诺所有浏览器熄屏后台音频；该限制在 P1 真机矩阵中明示。APK 不内置 SQLite/备料/模型，只加载主库 `reader/`。
- **现状（静态）**：移动端 `.reader-content` 双层水平 padding；句子工具/设置项/章节菜单/返回/设置按钮未统一 44×44；chapter ruler 在触屏仍占位；highlights/weekly panel 宽度固定；play 与 follow bar 可能重叠；selection capture toolbar 未钳制屏幕。
- **不变量**：
  1. 390×844 阅读器无意外横滚；核心控制 44px 且单手可达。
  2. 浮层不重叠；抽屉支持触摸关闭；文本选择完成后出现捕获工具条。
  3. 听书/睡眠定时控件不与播放/跟读条重叠。
  4. Android APK 能安装、启动、加载主库登录页；地址可改，明文内网 HTTP 可用。
  5. headless 通过不等于设备通过；真机报告归档。

| WP | 交付行为 | 文件/函数 | 契约/数据 | 测试 | 开关/回滚 |
|---|---|---|---|---|---|
| **P3-4a** | 几何/触控/浮层 | `reader/styles/reader,mobile,tokens.css`、`reader/components/atomic_block.js`、`reader/views/reader/highlights.js`、`bookmarks.js`、`settings_overlay.js`、`listening_mode.js`、`sleep_timer.js`、`reader_view.js` | 去双层 padding；长 token wrap；44×44；触屏 chapter ruler 弱化；抽屉触摸关闭；play/follow 错开；safe-area；autoscroll visible viewport | CDP touch 选择；三种阅读模式；bench 进出；dict/highlights/bookmarks/stats/settings/follow 全开合；长串/27px | 移动作用域；可回退单页 |
| **P3-4b** | Android APK 成品与真机签字 | 新增 `android/`（Gradle/AGP/WebView `MainActivity`、manifest、network config、README）；`dist/aidulc-android-2.0.0.apk`；`docs/measurements/v2-mobile-390/apk-login-390x844.png`；真机报告 | 默认主库 `http://10.1.1.13:8115`；首次启动可改地址；允许内网明文 HTTP；文件上传/下载接通 | `assembleRelease`；`aapt2 dump badging`；`apksigner verify`；Pixel 6 安装启动；390×844 截图；iPhone Safari/PWA + Android Chrome 真机矩阵 | 不内置主库数据；keystore 在仓库外；不提前宣称完成 |

- **风险/回滚**：iOS 选择手柄、软键盘、安全区只能在真机确认；headless 通过不等于设备通过。Android APK 只是 WebView 薄客户端，不做原生后台同步；换签名 key 后已安装用户必须卸载重装。
- **DoD**：390×844 阅读器无意外横滚，核心控制 44px 且单手可达，浮层不重叠；APK 可安装、启动并加载主库登录页；真机报告与截图归档。
- **发布顺序**：4a → 4b；先修几何/触控尺寸，再接 P1 听书/定时/缓存状态；APK 先产出可安装包，最后 iPhone/Android 真机签字。

---

# 十、API / 契约影响总表

| 模块 | 契约影响 | 兼容策略 |
|---|---|---|
| P0-0 | 无产品 API；契约注册表、错误/分页/幂等模板、golden fixtures | 纯基线；不改变运行时 |
| P0-1 | 无公共 HTTP API；`.aidu-data` v3 导入/导出语义修正 | 文件版本不变；新增时间键可选；旧混合包显式确认 |
| P0-2 | `/api/v1/sync` 请求加 `client_id`；响应加 `results/next_since/has_more` | 加法兼容；旧字段 `applied/rejected` 保留；旧服务端无 `results` 时保守不清批 |
| P0-3 | 无 HTTP API；`aidulc:sync-state` 前端事件 | 字段只增；旧 UI 可回退 |
| P0-4 | 删除 legacy `/api/invoke/sync_*` 与六位配对；push token 改为 `api_ingest_key_create` | 先移除 UI 调用；旧命令明确不可用，不静默成功 |
| P1-1～P1-3 | 无新增公共 HTTP API | 播放状态机、定时器、设备偏好均在前端；阅读数据仍走 P0-2 |
| P2-1 | 无新端点；list/open/chapter/media/upload 收紧权限 | 隐藏资源统一 404；先迁移活跃调用方，再移除 basePath 信任 |
| P2-2 | catalog 改显式 DTO；新增 reader/admin detail；v42 | 移除内部字段属于收紧；先让唯一活跃书架切到 v1，再删 invoke 宽松投影 |
| P2-3 | 无新端点；upload/PUT 元数据语义统一 | 老书缺口标 unknown；重推保留管理员标签 |
| P2-4 | 无公共 API 变化 | 纯前端查询/URL 状态 |
| P2-5 | bundle 增加 manifest/required/hash/真实变体字节；IndexedDB v2 | 增量字段；旧客户端忽略新字段；新客户端按 manifest 校验 |
| P2-6 | 新增 admin book-tags / batch-tags | 新端点，仅 admin；原子、幂等 |
| P2-7 | 新增 admin storage；导出流式；删除结果结构化 | 新端点；导出保持 admin-only 与现有 URL；删除失败不再报成功 |
| P3-1/P3-2/P3-4 | 无公共 API 变化 | 纯前端/测试工具；P3-4 额外交付 Android WebView APK |
| P3-3 | runtime modules 增加 reader 可达的 `me` | 加法兼容；后端声明与前端路由同发布 |

# 十一、发布与回滚通用流程

1. **先备份**：涉及 DB/IndexedDB/部署路径的模块，先热备 SQLite、导出 `.aidu-data`、记录书包与旧 KV 备份位置。
2. **先契约后代码**：schema、错误/分页/幂等、golden fixtures 先合；服务端加法 API 先部署并跑契约测试。
3. **先服务端后客户端**：新 UI 默认关；服务端稳定后再开客户端；失败一键回旧路径。
4. **临时环境实测**：先用临时数据目录/端口跑真实二进制与浏览器流程，禁止把 fixture 写进 13 生产库。
5. **小流量观察**：13 上先验证登录、catalog、sync、推书、离线与备份，再扩大使用；P0-6 停旧服务前额外观察。
6. **回滚不拆数据**：代码/镜像可回退；schema 与 IndexedDB 迁移必须向后兼容或带恢复脚本，不能靠删库回滚。
7. **每个 WP 一条验收命令**：没有命令的 WP 不算完成；命令结果写入 `V2_EXECUTION_LOG.md`。

# 十二、全局风险与回滚

| 风险 | 控制 |
|---|---|
| 撤旧同步后远端孤词丢失 | 先盘点所有 backend/用户/token，逐用户计数与抽样字段核对，KV 只读备份，观察期后才停服 |
| `.aidu-data` 修复改变旧包语义 | 不猜历史混合包归属；明确目标账户并二次确认；保留原包 |
| 同步游标截断导致漏拉 | `next_since/has_more`；2001 条变更测试；未拉完不推进 |
| Outbox 改契约带来兼容问题 | additive `client_id/results`；无逐项结果时保守不清批；重复重放必须幂等 |
| 阅读时长重复记账 | Web 只走 `reading_sessions`；`reading_save` 不再写日累计；两设备时长相加测试 |
| v42 元数据回填慢或失败 | 升级前热备；回填幂等可恢复；缺文件标记 unknown，不伪造 0/成功 |
| 连续播放与单句/影子模式打架 | 独立纯状态机 + 显式听书开关；generation 防旧 ended 事件；加载失败停止并给重试 |
| 浏览器后台定时器不可靠 | 播放不依赖 setTimeout；章末用 media ended + 预载；睡眠定时按 deadline 在可执行事件补停，真机记录限制 |
| 标签误删导致书从受限账户消失 | 批量前预览影响、确认文案、事务应用、`library-changed` 通知 |
| 存储扫描重复计共享目录/阻塞 runtime | shared dir 去重、pack/transcode 分列、`spawn_blocking`、缓存失效 |
| 离线缓存串账户/假 ready | v2 全键按 user 命名空间；staging + manifest + 全文件校验；释放删全键 |
| 移动 CSS 回归桌面 | 断点边界 + 桌面截图 + mobile 作用域；禁止裸色值和新增硬编码尺寸绕过 token |
| DOM stub 造成假通过 | 关键触控/模态/布局用真实 Chrome/CDP；smoke stub 必须复刻生产 API 形状 |

# 十三、每个模块的通用完成定义

- [ ] 代码、契约、测试、当前文档在同一模块内同步更新；按 WP 可拆提交，但每个提交不自相矛盾；没有未接线按钮或半套 API。
- [ ] `scripts\check.ps1` 全绿；Rust 测试保持 `--test-threads=1`；server feature 单独通过。
- [ ] 涉及 schema 先热备，迁移重放测试通过；`sync_schema.ps1 -Verify` 通过；不调高任何基线。
- [ ] 新增/修改 API 有权限、失败、幂等、分页、兼容测试，不只测 happy path。
- [ ] UI 模块有 loading/empty/error/offline 状态与真实交互证据。
- [ ] 涉及 13 的模块先在临时端口/临时数据目录实测，再保留数据换应用；不把测试数据写进生产库。
- [ ] 完成后更新 `V2_EVOLUTION_PLAN.md` 勾选，并向 `V2_EXECUTION_LOG.md` 追加真实结果、偏离和截图/报告路径。

# 附录 A：WP 索引

| 阶段 | 模块 | WP |
|---|---|---|
| P0 | P0-0 | 0a 契约注册表；0b F29/门禁；0c golden fixtures |
| P0 | P0-1 | 1a 导出隔离；1b 导入目标/LWW；1c 旧包演练 |
| P0 | P0-2 | 2a 同步契约/分页；2b reading/session；2c vocab/SRS；2d highlights |
| P0 | P0-3 | 3a 状态核心/面板；3b 替换旧 UI |
| P0 | P0-4 | 4a 前端旧 UI；4b Rust 旧运行时；4c 六位配对；4d F29/基线 |
| P0 | P0-5 | 5a 归档/grep；5b compose/路径；5c CDP helper；5d 文档/CI |
| P0 | P0-6 | 6a 盘点/备份；6b 冻结/吊销；6c 观察/签字 |
| P1 | P1-1 | 1a 状态机；1b Reader 接入；1c 预取/失败 |
| P1 | P1-2 | 2a 睡眠定时；2b MediaSession |
| P1 | P1-3 | 3a 缓存/预取；3b 设备偏好 |
| P2 | P2-1 | 1a 策略；1b 读路径；1c 媒体/上传；1d 前端调用方 |
| P2 | P2-2 | 2a DTO；2b v42；2c 详情/N+1 |
| P2 | P2-3 | 3a ingest service；3b 上传/PUT；3c 回填/契约 |
| P2 | P2-4 | 4a 查询逻辑；4b 书架 UI |
| P2 | P2-5 | 5a 离线键/manifest；5b 详情/快照 |
| P2 | P2-6 | 6a Repo/API；6b 管理台 UI |
| P2 | P2-7 | 7a 存储；7b 流式导出；7c 删除语义 |
| P3 | P3-1 | 1a CDP 脚本/报告；1b fixture/断言 |
| P3 | P3-2 | 2a Modal/触控；2b 浮层/toolbar |
| P3 | P3-3 | 3a me 模块；3b 响应式页面 |
| P3 | P3-4 | 4a 几何/触控；4b Android APK + 真机签字 |

# 附录 B：文档校验基线

- 模块数：21（P0-0 + P0-1～P0-6 + P1-1～P1-3 + P2-1～P2-7 + P3-1～P3-4）。
- Work Package 数：57。
- 每个模块必须有 `<a id="...">` 锚点；每个锚点在 `V2_EVOLUTION_PLAN.md` 有链接。
- 每个模块必须有 Provider/Consumer、数据所有权、非目标、现状、不变量、WP 表、DoD、发布顺序。
- 每个 WP 必须有行为、文件/函数、契约/数据、测试、开关/回滚。
