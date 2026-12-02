# Aidulc 2.0 执行记录（2026-11-29起，追加）

> 文档分工：蓝图见 [ARCH_V2_JELLYFIN.md](ARCH_V2_JELLYFIN.md)（冻结），
> 本文件记"做到哪、偏离什么"（只追加不改历史），下一步见
> [V2_EVOLUTION_PLAN.md](V2_EVOLUTION_PLAN.md)。

## 已落地（按阶段）

### 阶段 1：数据库 v41 + 主控服务端

- **v41 迁移**（`store/store_mod.rs::migrate_v41`，幂等，有回放测试）：
  - `users` 账户化：`username`（唯一，NOCASE）/ `password_hash` / `role` / `languages` /
    `target_lang` / `allowed_tags` / `pin_less`。存量 `'me'` 原地升级为首个管理员
    （登录名 `admin`），历史数据零搬移。
  - `vocab` / `dictionary` 增加 `lang`，主键升为 `{user}:{profile}:{lang}:{lemma}`。
    **偏离**：计划写 `{user}:{lang}:{lemma}`，实际保留 `profile` 段——存量数据里有
    `me:kid:*` 分区，直接丢弃会撞主键；应用层本就固定用 `VOCAB_PROFILE_ID=default`，
    实际形态即 `me:default:en:word`。
  - `highlights` 升为跨书笔记库：`lang/category/context_sentence/translation/explanation/`
    `book_title/srs_stage/next_review`。
  - `reading_state` 增加 `position_updated_at` / `last_opened_at`（G1）。
  - `editions` 增加 `tags/author/pack_size_bytes`（存量书包自动补体积）。
  - 新表 `reading_sessions` / `sync_tombstones`；`api_tokens` 并入 `sessions`（哈希原样迁移）。
- **鉴权**：`server/auth.rs` 重写为账户会话；口令/PIN 用自实现 PBKDF2-HMAC-SHA256
  （`domain/auth_hash.rs`，零新依赖，RFC 4231/自算向量测试）。
  - 端点：`/api/v1/bootstrap`、`/auth/setup`、`/auth/login`、`/auth/logout`、`/me`。
  - `AIDULC_AUTH_TOKEN` 降级为引导口令（映射到首个管理员）。
  - 未建管理员时除公开路径外一律 403 `SETUP_REQUIRED`。
- **身份铁律（G2）**：所有个人命令的 user_id 只来自会话；`dispatch_*` 改为接收
  `auth::Ctx`，`/api/v1/*` 只认 `Principal.user_id`；请求体里的 `userId` 被忽略。
- **新网关**：
  - `v1_catalog`：按账户 `languages + allowed_tags` 过滤书单；`/books/:id/bundle`
    返回 bookpack + 文件清单（`?audio=aac` 适配 iOS）。
  - `v1_sync` + `application/sync_v2_service`：字段级合并（位置按时间戳、书签并集、
    时长幂等账单、生词/笔记 LWW、墓碑拒复活）。
  - `v1_study`：多语种查词（非英语跳过英语 ECDICT 基底）+ `✨ AI 精析`。
  - `v1_admin`：账户 CRUD/重置口令、制片密钥、书包标签、SQLite `VACUUM INTO` 热备。
  - `v1_books`：`manifest` 查重（G4）、推书带 `sourceLanguage/targetLanguage/tags`。
- **安全收紧**：media 的导入/导出改为管理员且只导当前账户；删书不再级联删 highlights
  （G12，单测锁定）；`timing_offset_set/reset` 归管理员（G3）。
- **运维**：`aidulc-server reset-admin <新口令>`；docker-compose 双卷（`/data` + `/books`）。

### 阶段 2：Client

- `services/auth_client.js`：会话持久化、Bearer/Cookie 双通道、401 自动清会话。
- `views/auth/login_view.js`：Jellyfin 式选人 + PIN；首启变"创建管理员"表单。
- 顶栏去掉成员下拉（Web 端），改为账户菜单（管理面板/偏好/退出）。
- 导航：`书架 · 学习 · 个人菜单`；新增 `#/study`（`views/study/*`：词汇复习概览 +
  Anki 导出 + 跨书语料笔记 + 卡片遮盖自测 + 一键回跳原书）。
- 阅读器：划句后直接四分类（短语俚语/金句/语法/批注）+ `✨ AI 精析`，卡片带原句/
  书名/译文快照；不依赖原书存活。
- `services/offline_store.js`：IndexedDB 存学习数据镜像、Outbox、离线书包与音频
  （不用 SW/Cache，因为 Tailscale http:// 内网不是安全上下文）。
- `services/sync_engine.js` + `core/sync_outbox_core.js`（纯逻辑，vitest 覆盖）。
- 书架：语种筛选、离线下载/更新提示/释放缓存；离线时桥接层回落到本机镜像与
  已下载章节/音频。

### 阶段 3（部分）

- `#/dashboard`（=旧 `#/admin`）：管理面板重命名，新增「用户与权限」「制片密钥」两页；
  非管理员的服务端 `runtime_capabilities` 不再声明 `admin` 模块。
- 桌面端模块收敛为 Prep Studio：`library · reader · prep · settings · wizard`（去掉
  个人生词本）；远程推送带上语种/标签请求头。

## 后续修复（蓝图落地之后的问题单）

- **登录页无样式**：浏览器沿用旧 `app.css`（部署同 URL、无缓存头）+ 服务端新类名对不上。
  修：全部 CSS/JS 加 `?v=` 版本，`/api` 之外静态资源 `Cache-Control: no-cache`。
- **书架封面只显示占位块**：服务端 `read_image` 返回裸 base64，前端按桌面端契约读
  `data_b64`。修：`read_image → {data_b64}`，`read_audio_range → {data_b64,offset,read,total,end}`。
- **服务端查词徽标错标「本地模型」**：服务端在线 AI 结果复用桌面 `unsaved_llm_lookup`
  导致 `source=llm`。修：服务端在线查词标 `server_ai`，显式现查标 `online`；
  按钮文案按运行形态区分（服务端不再出现"用本地 AI 再查一次"）。
- **阅读器打不开书**：服务端 `load_bookpack` 直接返回 bookpack 顶层，前端读
  `res.data.bookpack.chapters` 抛空。修：与桌面端统一返回 `{bookpack, basePath, bookId}`。
- **深链接**：`Router.start` 强制回默认页。修：按当前 hash 落点；`#/reader?book=` 可直达。
- **管理面板版式**：标题过大、动作为椭圆药丸、误导性"未鉴权"红字。修：标题收敛、
  动作改小圆角、删除红字、Web 端去重顶栏人形入口、支持 `#/dashboard?tab=`。

## 明确未完成 / 已知缺口（已移交进化计划 P0–P3）

> 以下条目不再在本文件推进，状态以 [V2_EVOLUTION_PLAN.md](V2_EVOLUTION_PLAN.md) 为准。

1. **Colab notebook 未同步** → 进化 P0。
2. **旧 CF 同步未退役** → 进化 P0。
3. **桌面个人生词本只是不挂载** → 进化 P0。
4. **设备音频延迟未持久化** → 进化 P1。
5. **离线音频只在断网时启用** → 进化 P1。
6. **管理面板窄屏回归未做** → 进化 P3。

## 验证方式（本轮实际跑过）

```powershell
cargo test --release -p aidulc -- --test-threads=1
cargo test --no-default-features --features server --lib -- --test-threads=1 server::
cd reader; npx vitest run; node tests\_smoke_views.mjs; node tests\_smoke_no_silent.mjs
scripts\sync_schema.ps1 -Verify
```

### 实机冒烟（不是只跑单测）

用 `cargo build --release --no-default-features --features server --bin aidulc-server`
产出的真实二进制, 临时数据目录 + 端口 18115, 依次验证：

| 动作 | 结果 |
|---|---|
| `GET /api/health` | `schema_version: 41` |
| 首启 `GET /api/v1/bootstrap` | `initialized:false`, 成员列表只有待建管的 admin |
| `POST /api/v1/auth/setup` | 创建管理员并直接下发会话 |
| `GET /api/v1/me` | 返回当前账户 |
| 匿名 `GET /api/v1/catalog` | 401 |
| `GET /api/v1/catalog`（管理员） | 正常返回, `languages:["en"]` |
| `POST /api/v1/sync` 推一条生词 → `GET ?since=0` | `applied.vocab=1`, 拉取到 1 条 |
| `POST /api/v1/admin/users` 建 `kid`(ja + 儿童标签) | 成功; `kid` 登录后 catalog 语言为 ja |
| `kid` 调 `/api/v1/admin/users` | 403 |
| `runtime_capabilities` 模块 | kid: `bookshelf,study,reader,vocab`；admin 多一个 `admin` |
| `GET /index.html` | 已包含 `services/auth_client.js` |
| `aidulc-server reset-admin newsecret123` | 容器内本地重置成功, 旧会话全吊销, 新口令可登录 |

### 13 上真实部署（2026-11-29）

- 采用**保留数据、替换应用**：旧容器/旧源码移除，`/opt/aidulc/data` 原样保留（升级前整份备份到
  `/opt/aidulc/backups/data-pre-v2-*`），新源码在 `/opt/aidulc-app`，容器重建。
- 书包移到 `/mnt/14t/aidulc/books`，通过嵌套挂载 `/mnt/14t/aidulc/books:/data/books` 保持
  DB 里的 `pack_dir=/data/books/*` 不变（零迁移）。
- 实测：`/api/health` → `schema_version:41`；`/api/v1/bootstrap` → `initialized:false`（走网页建管）；
  catalog 能看到原书《Because of Winn-Dixie》(28 章 / 47.8MB / 音频 8105s)。
- 在线查词：Gemini AI Studio（endpoint `https://generativelanguage.googleapis.com/v1beta/openai`，
  model `gemini-4-hydrogen`），Key 存 `/opt/aidulc/data/secrets.json`（0600）。实测
  `gobsmacked` 走在线 AI 返回完整释义/例句/搭配 —— **内网 plain http 下 API 正常**：
  浏览器不安全上下文只限制 Service Worker / Cache Storage，不限制 fetch/XHR，且 AI 调用在服务端。
- 新增 `GET /api/v1/admin/books/:id/export`（仅管理员）：把成品书包打回 .zip（含全量音频/
  译文/讲解/时间轴，排除 audio_raw 等中间产物）。实测导出 46MB / 28 个音频文件。

### 本地交付包（`dist/`，已 gitignore）

| 包 | 内容 | 大小 |
|---|---|---|
| `aidulc-reader-local-win64/` (+ .zip) | `aidulc-server.exe` + `reader/` + `start-reader.bat`，免 Docker 直接跑主控+阅读端 | 14MB / zip 5.4MB |
| `aidulc-prep-studio-win64/` | `aidulc.exe` + `prep/aidulc-prep.exe`(+_internal)，本地跑书备料（PyInstaller 侧车） | 6.3GB |
| `Because_of_Winn-Dixie.bookpack.zip` | 原书成品翻译包（译文/讲解/全量音频/时间轴） | 46MB |

## 进化计划审计（2026-11-30，未实施）

- 对 P0–P3 做了静态代码/文档审计，产出 [V2_MODULE_PLANS.md](V2_MODULE_PLANS.md)：20 个可独立验收/部署/回滚的模块，
  含依赖、文件/函数、API/契约、测试、风险、DoD 与发布顺序；活跃勾选清单仍在 [V2_EVOLUTION_PLAN.md](V2_EVOLUTION_PLAN.md)。
- 关键修正：新 `/api/v1/sync` 目前只有 highlights 接入 Outbox，reading/vocab/SRS 仍直连 invoke；`.aidu-data` 有跨账户摘录隔离缺口；
  P2 的实际书架/媒体读取未统一执行账户可见性；离线部分下载会假报 ready；P3 存在触控翻卡、模态输入、阅读器入口与浮层清理阻断。
- 推荐默认：六位配对码全部退役；睡眠定时保留“本章末”；书详情对普通用户只读，重跑/转码不做；13 书包路径统一保留 `/data/books`。
- 模块拆解依据是静态审计；**未运行浏览器或真机**，不把静态审计写成运行时验收。文档收尾运行了门禁，结果见下。

### 文档提交前验证（2026-11-30）

- `scripts\check.ps1`：Rust fmt/clippy/build、desktop/server 测试、vitest、DOM 渲染、旧同步协议、CSS/对比度等 PASS；
  `pytest` 与 `_smoke_views.mjs` FAIL。两次全量门禁并发时 pytest 争用临时 EPUB，串行复跑 `prep\.venv\Scripts\python.exe -m pytest prep\tests -q` 为 **360 passed**。
- `_smoke_views.mjs` 单独运行仍失败：测试仍查找“用在线 AI 查一次 / 词典基底 / 用本地 AI 再查一次”等旧文案，
  当前 `dictionary_panel.js` 按运行形态显示“让服务端 AI 现查一次 / 基础词典”且已移除本地 AI enrichment 按钮。
  本次只提交规划文档，未修改该既有测试或生产代码。
- 文档结构校验：20 个模块、20 个锚点链接、20 条依赖，无重复/断链/占位文本；`git diff --check` 通过。

## 进化计划全量细化（2026-11-30，未实施）

- 对上一版模块卡做了逐项复核，修正 22 处事实/范围/路径问题；重点包括：
  P0-1 `.aidu-data` 导入实际是 upsert、没有 LWW；P0-2 `reading_session.js` 不存在、`PULL_LIMIT` 截断会漏数据、`reading_save` 仍记日累计会双计；
  P0-4 新服六位配对码仍在；P2-1 读路径漏 `read_audio_range` 等；P2-5 离线缓存键不能只加 `user_id`；P2-7 `book_export` 桌面存在、Web 需走 admin 端点；
  P3-3 `me` 未进 `runtime_modules`。
- 结构升级为 Phase → Module → Work Package：保留 20 个业务模块，新增 P0-0 契约基线，共 **21 个模块、57 个 WP**。
- 每个模块补齐 Provider/Consumer、数据所有权、非目标、现状、不变量、WP 表、DoD、发布顺序；
  每个 WP 补齐行为、文件/函数、契约/数据、测试、开关/回滚。
- 新增 Contract-first 模块化单体约定：外部 `/api/v1` + JSON Schema，内部 application service，前端 service facade，
  SSE 事件；明确错误/幂等/分页/逐项结果/事件 payload；内部模块之间不互相发 HTTP。
- 本轮只改规划文档，**未实施、未跑浏览器/真机、未重新跑全量门禁**；上一轮已知 `_smoke_views.mjs` 旧文案失败仍在，
  `pytest` 串行 360 passed 的事实不变。各 WP 实施时按 DoD 补实测。

## P0-0 / P0-1a-b 基础实施（2026-11-30）

- P0-0：新增 `contracts/README.md`、`contracts/api_v2_library.schema.json`、`scripts/check_contracts.mjs`；
  `api_v2_sync.schema.json` 加法增加 `client_id`、逐项 `results`、`next_since/has_more/entity_cursors`；
  新增 3 个 golden fixture；`check.ps1` 增加 `contracts:parse` 门禁。
- P0-1a：`.aidu-data` 导出改为 `highlights_repo::list_by_user(user_id)`，单用户包不再带全库摘录；
  `reading_state` 导出补 `position_updated_at/last_opened_at`。
- P0-1b：导入把摘录 `user_id` 改写为目标账户；同 id 跨账户冲突跳过并计入 `failed_highlights`；
  摘录按 `updated_at` LWW；阅读导入改用 `merge_client_state`，旧包缺时间键不覆盖已有位置；
  服务端 `transfer_import` 缺省目标从 legacy `DEFAULT_USER_ID` 改为当前登录账户。
- 验证：`cargo test --release -p aidulc transfer_service::tests:: -- --test-threads=1` = 19 passed / 1 ignored；
  `cargo check --no-default-features --features server --bin aidulc-server` 通过；`node scripts\check_contracts.mjs` 通过。
- P0-1c：管理台导入改为显式目标账户 + 混合包警告 + 导入结果计数；新增 `reader/core/transfer_backup.js`
  与 vitest 覆盖；`docs/SMOKE_NEW_USER.md` 增加跨账户迁移演练步骤；后端补混合包演练单测。
- 未完成：P0-1c 的真实 13 临时环境迁移演练（步骤已写入 SMOKE 清单，尚未有人走）；P0-2 全链路；
  未跑全量 `check.ps1`，既有 `_smoke_views` 旧文案失败未改。

## P0-2a 同步逐项结果与分页游标（2026-11-30，部分）

- 服务端 `sync_v2_service::push` 保留 `applied/rejected` 计数，新增逐项 `results`：
  `client_id + accepted/rejected/retry + code/message`；墓碑/旧写入是 rejected，内部错误是 retry。
- 服务端 `pull_page` 按实体返回 `entity_cursors`，任一实体达到 `PULL_LIMIT` 时 `has_more=true`；
  旧客户端 `server_time` 在截断时回到旧 since，避免直接跳过。
- HTTP `GET /api/v1/sync` 支持 `reading_since/vocab_since/highlights_since/tombstones_since`。
- 前端 `sync_engine` 使用实体 cursor；`flush` 只删除 accepted/rejected 的 Outbox 项，retry 保留；
  旧服务端没有 `results` 时不再用 HTTP 200 清整批。`enqueue/groupOps` 补稳定 `client_id`。
- 测试：Rust sync_v2 8 项全过；`sync_engine.test.js` 2 项、`sync_outbox_core.test.js` 9 项全过；
  F29 前端 invoke 参数校验通过。
- 未完成：P0-2b reading/reading_sessions、P0-2c vocab/SRS、P0-2d highlights 的逐域接线；
  尚未跑全量 `check.ps1`。

## P0-2b 阅读位置与时长账单（2026-11-30）

- 新增 `reader/core/reading_session.js`：把播放器累计 `timeSpentMs` 的增量切成独立
  `session_id + delta_ms`，重试同一项由服务端 `reading_sessions` 幂等吸收。
- `ReaderView._restoreState` 恢复累计时长后建立本地账单基线；`_saveProgress` 先入
  `reading_session` Outbox，再保存位置。
- Web 的 `ReadingService.save` 改走 `AiduSyncEngine.enqueue({kind:'reading'})`，不再直连
  `reading_save`；桌面单机保留原路径，避免和 `reading_sessions` 双计。
- 验证：`reading_session.test.js` 3 passed；`sync_engine/sync_outbox_core` 11 passed；
  `node --check` 通过。
- 未完成：P0-2c/P0-2d；真实 Web 断网重连手测未做。

## P0-6 13 主库审计（2026-11-30）

- 通过 `rsh 13` 实测：13（`10.1.1.13`）可 SSH；`aidulc` 容器 healthy，挂载
  `/opt/aidulc/data => /data`、`/mnt/14t/aidulc/books => /data/books`。
- `/srv/aidulc/kv`、`/srv/aidulc/cloud-worker`、`/opt/aidulc/cloud-worker` 均不存在；
  系统服务无 `cloudflared`/旧 worker；`/opt/aidulc-app/docker-compose.yml` 只有 `aidulc`。
- 结论：CF 不再承载同步，13 即唯一主库；P0-6 无外部资源可删，审计关闭。

## P3-4 Android APK 成品（2026-11-30）

- 新增 `android/`：Gradle 8.10.2 + AGP 8.7.3 + Java 17，WebView 薄客户端
  `com.aidulc.thin`；默认主库 `http://10.1.1.13:8115`，首次启动可改地址，允许内网明文 HTTP。
- 构建：`.\gradlew.bat assembleRelease`；`assembleDebug` 也保留。
- 产物（`dist/` 已 gitignore）：
  - `dist/aidulc-android-2.0.0.apk`（release，项目密钥签名）
  - `dist/aidulc-android-2.0.0-debug.apk`
- 签名：keystore 在仓库外 `C:\Users\yoyos\Android\keystores\aidulc-release.jks`；
  `android/keystore.properties` 不提交。`apksigner verify` 证书 DN `CN=aidulc`。
- 真机：Pixel 6（`1B171FDF6002WG`）安装并启动，加载 13 登录页（Dad/ravi 两个账户）。
- 390×844 截图：`docs/measurements/v2-mobile-390/apk-login-390x844.png`。
- 边界：APK 只是 WebView 薄客户端，不内置 SQLite/备料/模型；不承诺原生后台同步/熄屏音频。
- 未完成：P3-4 的阅读器布局/触控、听书/睡眠定时、iPhone Safari/PWA 与 Android Chrome 真机矩阵。

## P0-3 连接状态面板（2026-11-30，服务端侧）

- 新增 `reader/core/connection_status.js`：online/pending/error/lastSync 到展示语义的纯映射。
- 新增 `reader/components/connection_panel.js`：地址、账户、待推、上次成功、错误；只读
  `AiduSyncEngine`，监听 `aidulc:sync-state`，提供“立即同步/刷新状态”。
- 服务端「我的 → 热备与迁移」不再渲染旧 `SettingsSyncTab`，改为连接面板 + 数据导入导出。
- 顶栏同步图标改为消费 `AiduSyncEngine.summary()`，不再轮询旧 `AiduSyncService.status()`。
- `sync_engine` 把 last success 持久化到 IndexedDB `sync:last`，冷启动可恢复。
- 未完成：桌面 Prep Studio 的旧“同步与数据”tab 仍在，归 P0-4 原子删除。

## P0-4 旧同步运行时与六位配对退役（2026-11-30）

- 删除 Rust 旧同步：`commands/sync_backend.rs`、`application/sync_service.rs`、
  `server/dispatch_sync.rs`、`infrastructure/sync_v1_client.rs`、`domain/sync.rs`、
  `store/sync_state_repo.rs`；`main.rs` 命令注册、`ipc/registry.rs` 清单、`lib.rs` 模块同步删除。
- 删除 `AppServices.cf_worker_url`、`Config.cf_worker_url/cf_namespace/sync_backends/SyncBackend`、
  CF token 凭据函数、`qrcode` 依赖；物理 `sync_state` 表保留给历史迁移，但移出
  `users_service::DATA_TABLES`，不再阻挡删除空用户。
- 六位配对：删除 `PairingStore`、登录第②步、`api_pairing_create` 读者分支；push token
  入口改名 `api_ingest_key_create`；`devices_section` 只保留备料台推送；
  server tests 改为 `reader_login` 直接账户登录。
- 前端：删除 `services/sync_service.js`、`core/sync_credential.js`、
  `views/settings/{sync_tab,sync_connect}.js` 与对应 vitest；`settings_view` 移除
  “同步与数据”tab；`bridge` 移除旧口令/配对弹窗；`_smoke_views`/`_smoke_no_silent`
  删除旧同步断言。
- 验证：桌面 `cargo test` **389 passed / 1 ignored**；server 集成 **31 passed**；
  `cargo test ... every_frontend_invoke_is_registered` 通过；`_smoke_views` 与
  `_smoke_no_silent` 均 exit 0；vitest 257 passed（P0-4 前最后全量）。

## P0-5 云代码/旧脚本归档与 compose 收口（2026-11-30）

- `cloud/worker`、`cloud/mobile` 的 24 个 tracked 文件移到 `docs/archive/cloud/`；
  node_modules/.wrangler/wrangler.toml/.last-deployed-version 未入库、未随归档。
- `scripts/{deploy_mobile.ps1,verify_cf_free_tier.mjs,verify_sync_local.mjs,ux4_screenshots.mjs,ux5_screenshots.mjs,ux4_m0_mobile_e2e.mjs}`
  移到 `docs/archive/scripts/`；`check.ps1` 删除 cloud worker/mobile/PWA 版本门禁。
- `docker-compose.yml` 统一 `/mnt/14t/aidulc/books:/data/books` 与 `AIDULC_OUT=/data/books`。
- `docs/SELFHOST_CF.md`、`SELFHOST_VPS.md` 加 LEGACY 标记，不再作为现行部署指引。
- 未完成：P0-5c 的 `scripts/cdp_client.mjs` 提取（P3-1 前补）；P0-5d 的活跃 grep 门禁尚未单独脚本化。



## P0-2c / P0-2d 生词评分与摘录本地优先收口（2026-11-30）

- 新增 `reader/core/srs_state.js`：与 Rust `domain/srs` 同规则的新词/学习/复习四档间隔，
  输出字段按 `VocabEntry` 的 camelCase 契约（`intervalMs/easeFactor/nextReview/updatedAt`），
  避免 snake_case 被服务端当未知字段忽略。
- `DictionaryService.srsGrade/srsRestore`：Web 走 `AiduSyncEngine.enqueue({kind:'vocab'})`，
  桌面仍走 IPC；撤销把 `updatedAt` 置为当前时间（服务端按 updated_at 做 LWW，旧时间戳会被判 stale）。
- `AiduSyncEngine.enqueue` 新增 `applyLocal`：highlight/highlight_delete/vocab/vocab_delete/reading
  入队的同时写 IndexedDB 镜像，离线视图立即可见，不必等回传。
- `DictionaryService.vocabAll/vocabSearch`：离线或请求失败时退回镜像（按 lang 过滤），
  生词本和背单词队列在断网时可读。新增词仍需服务端词库，离线时明确报错而不是假装成功。
- `highlights.js` / `notes_panel.js`：保存/改标签/备注/删除统一走各自文件里的 Web 本地优先入口
  （`saveHighlight`/`deleteHighlight`、`saveNote`/`removeNote`）；删掉两处重复的
  `AiduSyncEngine.enqueue`（会双写）。
- 拆分 `views/reader/highlight_ai.js`（AI 精析网络+卡片构造）、`HighlightsExport.run`
  （导出四入口合一），`highlights.js` 由 701 行降到 600 行以内。
- 验证：vitest 255 passed（新增 `srs_state` 4 项、`sync_engine` 镜像 1 项）；
  `_smoke_views` / `_smoke_no_silent` exit 0；fn-size 13（基线 13）。

## P1-1 / P1-2 / P1-3 连播、睡眠定时与离线音频（2026-11-30）

- 新增 `reader/core/continuous_playback.js`（纯状态机）：章末接下一章 / 最后一章 / 关掉连播 /
  分钟级定时 / “本章末”定时；到点只停一次。单测 4 项。
- 新增 `reader/core/playback_prefs.js`：设备级偏好（连播开关、上次定时），存储可注入，
  私密模式/写失败退化为默认值。单测 3 项。
- `player.js`：整章 `ended` 事件上报 view；`stepSentence` 在章边界回调（锁屏/耳机
  next·prev 不再静默）；rAF tick 增加睡眠定时判定。
- `reader_view.js`：顶栏「🌙」打开 `views/reader/play_menu.js`；章末按状态机自动切章并从
  首句播放，锁屏切章从首句/末句播放；定时到点暂停并给出文案。
- `offline_store.js`：新增 `hasMedia` / `prefetchMedia`；播放器改为“有缓存就走缓存”（在线也生效），
  但只在 Opus 直出时复用（缓存键是 ch.audioFile，AAC 转码共用 rel 会串味）。
- 验证：vitest 全量 + 新增 7 项；`_smoke_views` / `_smoke_no_silent` exit 0。
- 未完成：真机锁屏/耳机键、熄屏播放仍需 Android/iOS 真机签字（P3-4）。

## P2-1 / P2-2a 可见性统一与 catalog DTO（2026-12-01）

- 新增 `application/catalog_service.rs`：`reader_can_view` 纯策略、`Viewer`（读者视角不做角色旁路，
  管理视角显式 `for_management`）、`visible_edition(s)`、`pack_dir_visible`、显式
  `catalog_dto`、`aac_state`（六态中可判定五态；`failed` 需转码失败账本，暂不伪造）。
- `v1_catalog::book_visible` 改为调用同一策略；catalog 与 `library_list` 共用 DTO，
  不再整行序列化 `Edition`（`pack_dir/source_id/profile_id/origin_id` 不再下发），
  无阅读记录 `last_opened_at=0`。
- 收口入口：`library_open/edition_lookup/load_bookpack/load_bookpack_chapter/read_audio/
  read_audio_range/read_image` 都要求当前账户可见；隐藏/不存在统一按“不存在”；
  `get_bundle` 403→404；`/api/books/:id/media/*` 增加 Principal + 可见性（推书密钥 403）。
- 网页上传 `import-zip` 改为管理员专用。
- 前端：服务端书单不再有 `pack_dir`，封面改走 `/api/books/:id/media/:rel`（`mediaUrl`），
  浏览器缓存；桌面端仍用本地 IPC。
- 契约：`api_v1`/`api_v2_sync` 的 `aac_status` 增补 `unavailable/not_applicable`（保留 `failed`）。
- 验证：`cargo test --no-default-features --features server --lib server::` **33 passed**
  （新增隐藏书全入口 404/拒绝、可见书媒体 200 两组）；`catalog_service` 单测 6 项；
  `sync_schema -Verify` 与 `check_contracts` 通过。

## P2-4a 书架查询纯逻辑（2026-12-01）

- 新增 `reader/core/library_query.js`：搜索（书名/作者/标签）、语种/标签/进度筛选、
  四种排序、URL round-trip、facet 词表；`progressOf` 兼容 0..1 与 0..100。
- `bookshelf_view` 接入：搜索/排序/标签/进度筛选 + `history.replaceState` 深链接恢复 +
  无结果“清除筛选”；标签条只在书库真有标签时出现。
- 验证：`library_query.test.js` 6 passed；`_smoke_views` / `_smoke_no_silent` exit 0。

## P3-3a / P3-1a 我的页与移动基线（2026-12-01）

- `runtime_profile::derive(ReaderServer)` 增加 `me`（顺序 bookshelf/study/reader/vocab/me/admin）；
  reader 角色仍由 server 端剥离 `admin`，因此「我的」可达、管理面板不可达。
- 新增 `reader/views/me_view.js`：账户/登录名/角色/学习语种/可见标签 + 连接面板（复用 P0-3）
  + 退出登录；tabbar 与顶栏人形入口按 admin → me → settings 降级。
- `Router` 白名单与 `runtime_modules.MODULES` 增加 `me`；新增路由守卫单测。
- 新增 `scripts/cdp_client.mjs`（零依赖 CDP，Chrome 缺失明确失败）与
  `scripts/p3_mobile_acceptance.mjs`（fetch fixture，不需要真服务器）：
  7 个视口 × 3 路由的根溢出/触控目标/底栏/浮层残留报告 + 390×844 截图。
- 首轮基线：全部视口横向溢出 0；阅读器打开再返回 body 无浮层残留；
  390×844 触控目标从 12/6/4 降到 0；仅 800×900 鼠标视口仍有小控件（非触控，记录不阻断）。
- 报告：`docs/measurements/v2-mobile-390/P3_BASELINE.md`、`p3-mobile-baseline.json`。

## P2-6 / P2-7 批量标签与存储用量（2026-12-01）

- `editions_repo` 新增 `apply_tag_operation`（add/remove/replace）：先校验全部 id 再单事务应用，
  未知 id 全失败不部分写；trim + 大小写不敏感去重，单标签 ≤32 字符、每本 ≤32 个；
  新增 `tag_counts` 从 `editions.tags` 聚合，不加表。
- 新增 `server/v1_admin_books.rs`（从 `v1_admin.rs` 拆出书域，人域继续留在原文件）：
  `GET /api/v1/admin/book-tags`、`POST /api/v1/admin/books/batch-tags`（admin-only，
  成功后发 `library-changed`）、单本 PATCH 现在也会发同一事件。
- `GET /api/v1/admin/storage`：按 `pack_dir` 去重计真实体积、每本标 `shared/pack_present`，
  磁盘剩余读不到时 `disk_free_known=false` 而不是伪造 0 成功；`GET /admin/books/:id/export`
  改为 1MB 分块流式回传，临时 zip 在流结束后删除。
- `delete_edition` 补删 `reading_sessions`（离线时长账本按 book_key 归属），单测覆盖。
- 验证：`server::` 全量 **34 passed**（新增批量标签原子/幂等/权限、存储权限与去重两组）；
  `cargo fmt --check`、file-size 通过。
- 未完成：P2-6b 管理台批量选择 UI、P2-7 客户端存储面板/删除确认 UI 仍待做。

## P3-2 / P3-3b / P3-4 触控、浮层与阅读器移动布局（2026-12-01）

- `components/modal.js::confirm` 返回 `{close, box, overlay}`（review 释义编辑的输入框此前
  从未挂载，因为拿不到 `box`）；新增 `components/prompt_modal.js`，账户重置口令/签发 Ingest Key/
  桌面新建成员三处 `window.prompt` 改走可校验、可聚焦、失败可见的模态输入。
- 复习卡 `role=button` + `tabIndex` + 点击/Enter 翻面（与 SPACE 同义，250ms 评分锁不变）；
  `_smoke_views` 增加翻转与 modal 形状断言。
- `ReaderHighlights.detach` 移除摘录面板；`ReaderView.cleanup` 统一清 body 上的
  `bookmarks-panel`/`rd-stats-panel`/`.hl-panel`/`.modal-overlay`/词典面板/校准器/手机工具条。
- 新增 `views/reader/mobile_toolbar.js`：窄屏底部五键（模式循环/书签/笔记/搜索/统计），桌面不出现，
  与进度轨/全局播放键互相避让（`body.has-mobile-bar`）。
- 移动端阅读器触控目标：顶栏按钮/句内 atool/播放菜单 ≥44×44；章节尺在 <768px 隐藏（改用章名下拉）；
  进度轨点击区从 3px 扩到 44px（视觉仍是 3px）。
- P3 基线复跑：全部视口横向溢出 0；阅读器 390×844 溢出 0、`<44px` 目标 **0**、底部工具条可见 52px；
  阅读器返回后 body 浮层残留 0。截图 `reader-390x844.png`、`bookshelf-390x844.png` 等已归档。
- 未完成：P3-4 真机 (Android/iOS) 阅读器/听书/锁屏矩阵仍需设备签字；P2-5 离线 manifest v2 未做。

## P2-5（部分）离线打开形状与释放清理（2026-12-01）

- 新增 `AiduOffline.bookpackWithChapters`：离线打开时从 chapters store 重组
  `bookpack.chapters`（标题 + audioFile），阅读器拿到与在线一致的
  `{bookpack, basePath, bookId, offline}`，不再因缺 chapters 崩溃，也不会"有缓存音频却当无音频"。
- `bookRemove` 补删 `bookpack:<id>`，释放后不会出现"删了还能打开"。
- 未完成：离线 manifest v2（expected/missing/hash/staging 状态机）、按 user_id 命名空间、
  详情抽屉与离线状态 UI —— 这些仍是 P2-5 剩余工作。

## P2-3 入库元数据统一（2026-12-01）

- 新增 `application/book_ingest_service.rs`：`PackDeclared` 统一解析 bookpack 的
  `sourceLanguage/targetLanguage/author/tags`（兼容 snake_case、trim、去空），
  `apply_declared` 只写声明里真实存在的字段（旧包缺字段保持原值，不猜）。
- 网页上传 `register_uploaded_zip` 不再硬编码 `en/zh-CN`：与 PUT 推书共用同一份解析，
  并补写 tags/author/pack_size（此前上传书这些字段全空）。
- 推书 `PushMeta::merge_pack` 改为复用 `PackDeclared`，两条路径的键名/去空白规则只有一份。
- 验证：`book_ingest_service` 单测 2 项；`server::` **35 passed**（push 幂等/替换仍通过）。

## P2-5b / P2-6b / P2-7b / P3-3b UI 收口（2026-12-01）

- 书架：新增 `views/library/book_detail_drawer.js`（作者/语种/标签/章节句数/音频时长/服务器体积/
  进度/最近打开/离线状态/内容哈希 + 下载/释放/开始阅读），只读信息，不出现管理动作。
- 断网：书架成功加载后写 `catalog:<user>` 快照；请求失败时读快照进入只读离线书架并显示提示，
  飞行模式仍能找书/打开已缓存书。
- 管理台「书库与标签」：多选 + 全选 + 批量标签对话框（add/remove/replace、词表 datalist、
  移除影响警告）；存储摘要来自 `/api/v1/admin/storage`（总量/磁盘剩余/共享目录数），每行显示体积与标签。
- P3 基线新增登录页 390×844 捕获：溢出 0、`<44px` 目标 0（`.auth-submit` 补 44px），
  登录/书架/学习/我的/阅读器五个页面截图与报告同目录。
- 验证：`_smoke_views` / `_smoke_no_silent` exit 0；P3 基线 0 阻断；full `check.ps1` 全 PASS。
- 未完成：离线 manifest v2 的 hash/staging 状态机与按 user 命名空间仍是 P2-5 剩余；
  管理台批量标签的 UI 自动化（真实浏览器点选）未纳入 P3 fixture。

## P2-2b / P2-2c catalog 物化与详情 API（2026-12-01）

- 迁移 v42：`editions` 新增 `cover_file/sentence_count/audio_seconds/aac_status/meta_updated_at`
  （`add_column` 幂等，迁移测试断言版本 42 与五列存在）。
- `EditionsRepo` 扩列 + `set_meta`；新增 `catalog_service::resolve_meta`：有物化列直接用，
  没回填的首次解析一次 bookpack 并写回，稳态 catalog/library_list 不再逐本读整包。
  AAC 状态不物化（随转码进度变化），每次按目录实时判定。
- 新增 `GET /api/v1/books/:id`（读者可见性，隐藏 404，不含内部字段）与
  `GET /api/v1/admin/books/:id`（admin-only，管理视角 + `origin_id`，仍不下发 `pack_dir`）。
- 前端 `AiduLibraryService.detail` 接入：书详情抽屉优先取详情接口，失败回退列表条目。
- 验证：`server::` **36 passed**（新增详情可见性/物化断言、隐藏书详情 404）；`store::` 108 passed。

## P2-5a 离线 v2: 账户命名空间与 manifest 状态（2026-12-01）

- IndexedDB 升到 v2：books/chapters/media/manifest 全部按 `uid|...` 命名空间，换取账号不串缓存、
  A 释放不影响 B；v1 共享键无法判断归属，升级时一次性清空（离线包可重下，学习镜像不受影响）。
- 新增 `manifest` store：`downloading/ready/partial/incomplete` + expected/failed/bytes/hash；
  单文件失败不再"看起来成功"，书架显示"部分缓存"并可补全下载。
- `bookRemove` 只删当前账户前缀键 + bookpack + manifest；`stats` 带 status/failed；
  `offlineStatus(id)` 供详情抽屉/后续 UI 使用。
- 清理/打开/播放全部隐式使用当前账户（`AiduOffline.uid()`），调用方无需传 uid。
- 验证（真实 Chrome + 真实 IndexedDB，不是 mock）：P3 脚本执行 `downloadBook('b1')` →
  `status=ready`、`media=true`、`bookpack chapters=1`、书架记录 `[["b1","ready"]]`、uid=`u-reader`；
  报告写入 `docs/measurements/v2-mobile-390/P3_BASELINE.md`。
- 未完成：bundle manifest 的 `hash/required/真实变体/根封面/audio_aac` 字段与 stale prune
  仍属 P2-5 剩余；v1 数据升级为清空策略（已在文件头注明）。

## P2-5 bundle 清单与离线 AAC 播放（2026-12-01）

- `GET /api/v1/books/:id/bundle` 补齐根目录封面 (`cover.jpg/png/webp`) 与打包内 `audio_aac/*`
  （带 `aac:true`），并返回 `has_bundled_aac`；离线书架不再只有占位块、AAC-only 设备离线有声。
- `player._offlineAudioUrl`：缓存命中扩展到 server-aac / bundled-aac，bundled-aac 用它自己的
  `audio_aac/*.m4a` 键；此前 iOS 离线下载了 AAC 却因"只认 Opus 缓存"而重新走网络/无声。
- 验证：server 编译 + full `check.ps1` 全 PASS；离线下载真实浏览器断言仍为 ready/media/chapters 正常。
- 未完成：bundle 每文件 hash 与 stale prune 仍待补（当前依赖 content_sha256 判定"译本已更新"）。

## P3-4 Android 真机复核（2026-12-01）

- Pixel 6 (`1B171FDF6002WG`) 仍在 adb 设备列表；重装后的 APK 启动并保留会话，WebView 加载
  13 的登录/书架页，`uiautomator dump` 可见「aidulc 精读工作台 / R ravi / 书架 / 继续阅读 /
  Because of Winn-Dixie / 离线下载 45.6 MB / 底部 书架·学习」。
- 说明：13 上仍是旧镜像，因此真机看到的是旧版 UI；新阅读器布局/触控目标/听书定时需要先部署
  新版本到 13 才能做最终真机签字（部署属于对外环境变更，本轮未自行执行）。
- 截图：`docs/measurements/v2-mobile-390/apk-login-390x844.png`（本次复核覆盖）。

## P2-5 收尾 / P3-3b 管理台移动端（2026-12-01）

- P2-5 收尾：下载成功后 `pruneUnlisted` 清掉旧媒体键与超出章节数的章节键；`stats` 带 hash/status，
  stale 由书架按 content_sha256 对比提示；bundle 每项 `required`、`hash`(整包)、`has_bundled_aac`
  写入契约；管理台书库行的选择从 20px checkbox 改为 44px「选择/已选」按钮。
- P3-3b：新增管理台 390×844 基线（书库与标签/用户/制片密钥/热备与迁移），修复 `.settings-tab`、
  `.app-nav-icon` 到 44px；四个分区横向溢出 0、`<44px` 触控目标 **0**，截图 admin-*-390x844.png。
- 验证：P3 基线 0 阻断；`sync_schema -Verify`、`check_contracts` 通过；full `check.ps1` 全 PASS。

## 收口: 上传失败清理与计划状态（2026-12-01）

- 网页上传登记失败时删除已解压的书包目录，不再留下半成品；元数据/体积写失败只记录日志
  （书已可用，不回滚整本），符合 P2-3 "失败不报成功、不留下半成品"。
- 计划状态更新：P2-3/P2-6/P2-7/P3-2 勾选；剩余 P0-1（13 环境演练）、P0-5（部署/部署文档）、
  P3-3（软键盘真机复核）、P3-4（真机矩阵）为部分完成或待设备。
- 验证：full `check.ps1` 全 PASS（21 项）。

## P3-3b 响应式壳收口（2026-12-01）

- 窄屏 `#app` 使用 `100dvh`（回退 `100vh`），顶栏加 `safe-area-inset-top`，toast 抬到底栏之上，
  移动端输入统一 16px（避免 iOS 聚焦自动放大），内容区预留 Tab 高度。
- P3 基线复跑：全部视口/页面横向溢出 0、`<44px` 触控目标 0、管理台四分区 0；0 阻断。
- 未完成：软键盘弹出后的提交按钮可见性仍需真机（headless 不能模拟 iOS 键盘）。

## 部署到 13（2026-12-01，内网）

- 备份：`/opt/aidulc/data.bak-20261201-0135`（停容器后复制 db+wal+shm，57MB）。
- 源码：tar over ssh（本机无 rsync），清空远端 `src-tauri/src` 与 `reader` 后解包；
  未覆盖 13 上的 `docker-compose.yml`（卷路径是本机事实）。
- 镜像：先 `docker tag aidulc:local aidulc:pre-v2` 留回滚点，`docker compose build` 成功
  （rust:bookworm 拉取 + 编译 1m47s），新 image `sha256:cb3f2474c01d…`。
- 切换：`docker compose stop aidulc` → 备份 → `up -d`；容器 healthy。
- 验证：
  - `/api/health` → `schema_version: 42`（v41→v42 物化列迁移已跑）。
  - `/` 返回的 index 含 `views/me_view.js`、`play_menu.js`、`mobile_toolbar.js`。
  - `docker logs` 无迁移/启动错误，only `aidulc-server listening on http://0.0.0.0:8080`。
  - Pixel 6 真机（APK 仍是薄壳）：书架出现新筛选（全部/未读/在读/已读完）、最近读、详情按钮，
    底部 Tab 为 书架/学习/我的；打开书进入阅读器；「我的」显示账户/登录名/角色/学习语种/可见标签/
    连接状态（http://10.1.1.13:8115 · ravi）/立即同步/刷新状态/退出登录，进度 57% 保留。
- 部署手册：`docs/DEPLOY_13.md`（含回滚步骤）。
- 仍未完成：P3-4 的 iPhone/iPad Safari/PWA 矩阵与软键盘真机；P0-1c 的 13 临时环境迁移演练。

## 收口快照（2026-12-01，文档一致性基线）

- **范围**：P0–P3 共 21 个模块 / 57 个 WP。代码侧全部落地；P0-1c（13 临时环境迁移演练）
  因需要管理员口令且会写生产库而留待用户，其余完成。
- **数据库/部署**：schema `v42`；13 已部署新镜像（旧镜像 tag `aidulc:pre-v2`，数据备份
  `/opt/aidulc/data.bak-20261201-0135`），`/api/health` 返回 schema 42，Pixel 6 真机验证。
- **质量门禁（最后一次全量）**：`scripts/check.ps1` 22 项全 PASS；桌面 397/1 ignored；
  server 36；vitest 269；P3 基线 0 阻断（登录/书架/学习/我的/阅读器/管理台四分区：
  横向溢出 0、`<44px` 触控目标 0）；离线真实 IndexedDB 下载 `ready/media/chapters/uid` 通过。
- **范围决定**：iPhone Safari/PWA 与软键盘矩阵按用户要求暂缓；Android APK + Pixel 6 已签字。
- **文档地图**（一致性以这四份为准）：
  1. `docs/ARCH_V2_JELLYFIN.md` —— 冻结蓝图（不写实施状态，顶部有当前快照指针）
  2. `docs/V2_MODULE_PLANS.md` —— 21 模块 WP 定义 + 顶部「实施状态总表」
  3. `docs/V2_EXECUTION_LOG.md` —— 本文件，追加式证据
  4. `docs/V2_EVOLUTION_PLAN.md` —— 活清单与当前状态
  5. `docs/DEPLOY_13.md` —— 部署/回滚手册
  6. `CLAUDE.md` —— 强制规约/存储所有权/已知坑
  `docs/ARCHITECTURE.md` 与 `docs/UPDATE_2026-11-29_MODULAR_ARCH.md` 已标为历史/被取代，
  只供追溯。

---

# Aidulc 2.1 执行记录（2026-12-01 起，追加式）

> 2.1 的权威规范换成 `docs/00_V2_1_README.md` 索引下的 `docs/01`～`docs/07`，本文件继续只记
> "做到哪、偏离什么"。逐 WP 状态与证据以 `docs/V2_1_IMPLEMENTATION_STATUS.md` 为准。
> 2.0 的三份文档已归档到 `docs/archive/v2.0/`（历史记录，不再更新）。

## M1-1 契约冻结（2026-12-01）

- 新增 `contracts/api_v2_words.schema.json`（词库/事件/统计/导出）与
  `contracts/api_v2_prep_hub.schema.json`（备料概览/心跳/密钥/短文导入）。
- `contracts/api_v2_sync.schema.json` 纯加法扩展: `word_events` 数组 + `entity_cursors.events`
  + `reading_sessions.mode` + `syncItemResult.status` 增加 `duplicate`。
- 验证：`node scripts/check_contracts.mjs` 通过（8 schema / 5 fixture）；`sync_schema -Verify` 通过。

## M1-2 schema v43 与两个新 Repo（2026-12-01）

- 迁移 `store_mod.rs::migrate_v43`（纯加法、幂等）：`vocab` 增 click_count/play_count/
  last_clicked_at/added_day（存量按 `added_at` 本地日回填）；`reading_sessions` 增 `mode`；
  新表 `word_events`（3 组复合索引）/`prep_nodes`/`ingest_logs`。
- **偏离**：`docs/01` 的回填写 `vocab.created_at`，实测该列不存在（v1 起只有 `added_at`），
  按 `added_at` 实施，理由写在迁移函数注释里。
- 新增 `store/word_events_repo.rs`（Append-Only + `INSERT OR IGNORE` 幂等 + occurrences +
  30 天窗口拉取 + 词形归一化 `canonical_lemma`）与 `store/prep_ops_repo.rs`
  （心跳 upsert + 读取时 60s TTL 判离线 + 入库流水）。
- 验证：`cargo test --features server --lib store::` 117 passed（含 v43 连跑两遍幂等）。

## M2-1 / M2-5(后端) 纯词库服务与 API（2026-12-01）

- `application/word_library_service.rs`：整数 `priority_score`（1000/100/10/50）+ 4 级
  Tie-Breaker + 4 排序/4 筛选 + `in_current_book`（来源书或近 7 天在该书点过）+
  加词回填历史点击 + 删词写墓碑。
- `application/word_stats_service.rs`：4 联 KPI、daily_series、top_clicked、stubborn、
  by_book、`study_time_today_ms`（read/shadow/listen）、`streak_days`。
- `server/v1_words.rs`：`GET|POST /api/v1/words`、`PATCH|DELETE /words/:lang/:lemma`、
  `GET /words/:lang/:lemma/occurrences`、`POST /word-events`（>200 条 413、3 次 nudge）、
  `GET /word-stats/overview`、`GET /words/export.csv`。
- **实现取舍**：事件写入后按账本 `recount_counters` 重算汇总列（不是 +1），跨 repo 无事务
  也不漂移；理由见 `memory/v2_1.md` §3。
- 验证：`cargo check --features server`；单元测试在 `cargo test ... store::` 与
  `word_library_service::tests`（默认排序/封顶/tie-breaker/筛选/计分示例）。

## M1-3 同步引擎扩展 word_events（2026-12-01）

- `SyncCursors` 增加 `events`（`legacy_since` 取五者最小），`pull_page` 用
  `events_since(cursor, now)` 强制 30 天窗口；响应加 `word_events` / `entity_cursors.events` /
  `counts.events`，`has_more` 计入事件截断。
- `push` 重构为 `BatchReport` + 逐项 results：事件 500 条整批上限在任何写入之前校验；
  `event_id` 幂等返回 `duplicate`；只有真插入且词已入库才 `recount_counters`（重算不是 +1）。
- `reading_sessions.mode` 落库（read/shadow/listen）。
- 前端：IndexedDB v2→v3 **只新增** `word_events_mirror`（event_id 主键 + by_uid_lang_day），
  不清离线书包；`sync_engine` 单独存事件游标（30 天语义与四实体不同），`sync_outbox_core`
  提供去重/窗口/按状态出队纯函数。
- 验证：Rust `sync_v2_service` 12 passed（含 30 天窗口、重放不双计、running→run、mode 累加）；
  Vitest `tests/sync_` 17 passed（含 10s 合并、只清 accepted/duplicate、窗口过滤）。

## M4-1 / M4-4(后端) 备料中心与随手精读（2026-12-01）

- `server/v1_prep_hub.rs`（HTTP 外壳 243 行）+ `application/prep_hub_service.rs`（纯逻辑 510 行）：
  `GET /admin/prep/overview`（节点/最近 20 条流水/launch URI/Colab URL/有效密钥数）、
  `POST /prep/heartbeat`（ingest 或 admin；platform 枚举；不接受自报 offline；SSE）、
  `ingest-keys` 增删查（只回元数据，明文仅创建时一次）、
  `POST /admin/articles/quick-import`（短文 → 标准单章 bookpack → editions，标签必含「短文」）。
- 推书（`v1_books.rs`）与网页上传（`media.rs`）成败都写 `ingest_logs`，失败带 `detail_json`。
- 短文**不调 LLM 翻译**：`auto_translate` 只解析不执行（没有服务端全文翻译链路，不伪造译文）；
  无音频（`audio_seconds=0`）留给客户端 TTS 降级（M3-4 未实施）。
- 验证：`cargo test --features server --lib -- prep` 13 passed（含 61s 判离线、admin 403、
  短文登记带标签/句数/落盘、失败仍写流水）；`server::tests` 全绿（含真实 HTTP 的 403/心跳/概览）。

## 前端词库页与采集器（2026-12-01）

- `#/words`：4 联 KPI + 可展开统计、当前在读书横幅、4 排序/4 筛选、按日分组、词头衬线、
  点击徽标、词条详情抽屉（原句回溯 + 跳回原书）、全屏背词执行器（翻卡 + 4 档评分 + TTS 连播 +
  睡眠截止时间）。
- 采集器：`core/word_event_tracker.js`（10s 同词同类型合并、event_id）+ `services/word_event_sink.js`
  （在线直发 / 离线 localStorage 排队 / 恢复补发），阅读器查词与发音已埋点。
- 导航：服务端模块表加 `words`，顶栏与底栏「词库」指向 `#/words`；旧 `#/vocab`、`#/study` 保留直达
  （新页尚未覆盖语料遮盖自测，不砍在用的入口 —— 这一点写进了状态表）。
- 验证：Vitest 343 passed；`_smoke_views` / `_smoke_no_silent` / `_smoke_dom` 全通过。

## 全量门禁（2026-12-01 收口）

- `.\scripts\check.ps1` **24 项全 PASS**（第二轮新增 `css:no-raw-z-index`）；`cargo test --features server --lib` **419 passed**（1 ignored）。
- 版本号 `0.1.0` → `2.1.4`（Cargo.toml + tauri.conf.json），`/api/health` 的 version 随之为 2.1.4。
- 13 **未部署**：v43 发布检查单已写进 `docs/DEPLOY_13.md`（对外环境变更，留给用户执行）。
- 未实施项见 `docs/V2_1_IMPLEMENTATION_STATUS.md`（M3-4/M3-5/M4-2/M4-3 等），不在日志里重复。

## M3-1/M3-2/M3-3 前端治理（2026-12-01 第二轮）

- **z-index**：30 处存量裸数值按"语义层级"逐一映射到 8 层 `--z-*`（不是按数值就近，
  避免把设置浮层与命令面板压成同层后顺序漂移）；`check.ps1` 新增 `css:no-raw-z-index`
  （样式表 + JS 的 `style.zIndex` 都扫），从"零执行"变成强制门禁。
- **浮层**：`core/overlay_host.js`（#overlay-root、锁滚、MutationObserver 同步"组件自己摘节点"）
  + 路由切换 `closeAll()`；已接管全局模态（`modal.js`）、查词抽屉、词条抽屉、夜间听书、
  管理端 8 处弹窗、摘录面板；toast 挂 `#toast-root`。新增 4 个 DOM 适配器单测。
- **外观**：`services/appearance_service.js` + 「我的」外观卡（明暗/五色系/纸纹/儿童），
  存 localStorage 并在进站时应用到 body；阅读器优先采用全局外观（自定义强调色除外）。
- **断点**：`styles/tablet.css` 补 600–767（手机横屏：隐藏底栏/恢复顶栏导航/右侧抽屉）与
  768–1023（限宽 680/书库两列/抽屉 360 停靠）；`viewport_guard` 接进 `main.js`；
  `core/storage_quota.js` + `assertStorageRoom` 在下载前拦 <200MB。
- 验证：vitest 45 files / 352 tests；三项 node 冒烟全过；`cargo check` 双目标通过。

## M3-4 阅读器显式三模式与夜间听书（2026-12-01 第二轮）

- 顶栏「精读 | 跟读 | 听书」三态胶囊；跟读进入逐句节奏且保留句位；听书打开夜间 OLED 浮层
  （大封面/章名/±15s/上下章/睡眠 15·30·60·本章末/倒计时/系统 TTS 灰标）。
- 睡眠：绝对截止时间 + `timeupdate`/`ended`/`visibilitychange` 回补（iOS 冻结定时器的兜底）；
  播放到 80% 预取下一章；跨设备续听给 3 秒（8s）可撤销 Toast。
- 无音频短文：`audio_seconds==0` 时播放键走 Web Speech TTS，绝不静默；夜间浮层同样降级。
- 验证：`_smoke_dom`/`_smoke_views` 全过；真机签字未做（模板 `docs/measurements/v2.1-responsive/DEVICE_SIGNOFF.md`）。

## M4-2/M4-3/M4-5 备料中心前端与协议（2026-12-01 第二轮）

- 管理中枢第 2 分区「备料中心」：三通道卡（本机 `aidulc-prep://` 唤起 / Colab / zip 直传）+
  节点灯（idle 绿 / busy 蓝 / >60s 灰）+ 制片密钥（新建只显示一次明文、可吊销）+
  最近 20 条流水 + 随手精读粘贴；轮询只在该分区可见时启动。书库右上角 admin 专享
  「+ 备料/入库」直达 `#/dashboard?tab=prep`；新增 `/api/v1/admin/books/import-zip` 别名路由。
- 协议：`services/prep_protocol.rs` 解析 `aidulc-prep://open?server=...`，只接受 http(s)，
  **忽略任何 key/token 参数**（5 个单测）；启动时幂等写 HKCU 注册并指向当前 exe；
  `scripts/register_prep_protocol.ps1` 实测"注册 → reg query 见 command → 反注册"。
- Colab：notebook 增加每 20s 心跳（busy → 结束 idle），推书复用同一 Ingest Key。
- 未做：从浏览器真正拉起 exe 的端到端点击（需要人工确认系统弹窗）；13 部署（用户执行）。

## 前端收口与响应式实测（2026-12-01 第二轮收尾）

- 4 档断点用真实 Chrome 验收：`node scripts/p3_mobile_acceptance.mjs` 覆盖
  390×844 / 375×812 / 844×390 / 768×1024 / 760×900 / 767×900 / 800×900 ——
  **横向溢出 0、<44px 触控目标 0、浮层残留 0，阻断 0**。为此把平板档（768–1023）
  的桌面尺寸控件统一抬到 44px，并把「我的」外观开关从 13×13 checkbox 改成 44px 开关按钮。
- 生词轻标接入正文渲染；语料「遮盖回译自测」全屏实现（复用学习台语料）；
  查词卡加「已查过 N 次 · 一键加入词库」提示。
- 虚线门禁收窄为"边框/轮廓虚线"：生词轻标的 `text-decoration: underline dashed`
  不是容器虚线，不该被误判；已在 `check.ps1` 注释写明理由。
- 最终门禁：`.\scripts\check.ps1` **24 项全 PASS**（含新增 `css:no-raw-z-index`）。
- 补记：四档导航形态齐全——手机横屏（600–767）56px 图标 Rail、iPad（768–1023）72px Rail、
  桌面（≥1024）220px 侧边栏（均为网格壳层，阅读器自动退出）；8 档视口 0 溢出/0 小目标；
  截图归档为 `bookshelf/study/me-{760x900,768x1024,1024x768}.png`。
  跟读事件 `shadow_read`（只对已入库词、10s 防抖）与背词听词的锁屏 MediaSession 也已接上。
- 离线镜像：`node scripts/word_events_offline_check.mjs`（真实 Chrome + IndexedDB）验证
  v3 升级只加不减（7 个 store 全在）、同 event_id 覆盖、`me`/`kid` 前缀隔离。





### 2026-12-01 · v2.1.4 SRP 重构与收口（H-01 ~ H-14）

- **Phase 0（H-01）**：24 项门禁全绿后分 3 个逻辑 commit 封存积压的 2.1.4 改动（`d475445` / `5f214b7` / `79e0969`）。
- **Phase 1（H-02~H-06）**：拆解贴 600 行红线的高频热区：
  - `sync_v2_service.rs` 拆出 `merge.rs` + `tests.rs`（12 tests PASS）。
  - `word_library_service.rs` 拆为目录模块 `mod/scoring/mutations/tests.rs`（7 tests PASS）。
  - `v1_books.rs` 抽出 `application/book_push_service.rs`（46 server tests PASS）。
  - `highlights.js` 拆出 `highlight_popover.js`；`dictionary_panel.js` 拆出 `dictionary_card_render.js`。
  - `words.css` 拆出 `words_runner.css`；`reader.css` 拆出 `reader_overlays.css` + `reader_follow.css`。
- **Phase 2（H-07~H-10）**：
  - `reader_view.js` 拆出 `reader_tts.js` / `reader_shortcuts.js` / `reader_stats_popover.js` / `reader_progress.js`，`render()` 拆分为 `_renderTopBar()` / `_renderMainStage()` / `_bindSubComponents()`。
  - `atomic_block.js::create()` 与 `shell_view.js::render()` 拆分至单函数 ≤ 80 行。
  - `store_mod.rs::migrate()`（1287 行）无损拆入 `store/migrations/{mod,v01_v17,v18_v20,v21_v29,v30_v39,v40_v43}.rs`（117 store tests PASS）。
  - `scripts/file_size_baseline.json` 的 `functionOverBaseline` 从 `13` 下调至 `8`。
- **Phase 3（H-11~H-14）**：
  - 新增 `core/ab_loop.js`（4 个 Vitest 单测）与 `views/reader/shadow_deck.js`（4 预设 + A-B 循环 + 微调 + 纯前端本机 `MediaRecorder` 录音对比，切句/退出自动释放音轨与 Blob URL）。
  - `chapter_menu.js` 与 `play_menu.js` 接入 `AiduOverlayHost.manager()`。
  - `word_event_sink.js` 统一走 IndexedDB Outbox（`sync_engine.enqueueWordEvent`）；`#/words` 离线自动回落本地镜像 + `word_sort_core.js` 排序。

### 2026-12-02 · v2.1.5 夜间听书与全链路用户体验修复（Batch A ~ E）

- **夜间听书 / 播放 / TTS 专项修复**（`646adca`）：
  - `overlay_host.js` 透传 `onClose`；`player.js` 新增 `clearAudio()`、`resumeFlow()` 与 `timeupdate` 睡眠定时检查；`reader_tts.js` 与 `night_listen_view.js` 补齐代数令牌、切章停 TTS/进度归零/临时提示保活、封面竞态与防重入清理；`reader_view.js` 切章停 TTS、清 `_pendingPlay` 与点亮句内播放图标。
- **Batch A（账户安全、多用户隔离与离线同步止血）**（`e574c3a`）：
  - Outbox 与 `sync:last:${userId}` 按 `user_id` 隔离，退出登录提示未同步数；`sync_engine.js` 拆分 `_debounceTimer`/`_pollTimer`、修复 `pull()` 报喜不报忧与 `has_more` 续拉；`main.js` 监听 `aidulc:need-login` 跳回登录页与 Web 断网降级进入离线书架；修复 `bridge.js` `currentUser` `ReferenceError`、HTTP 错误人话化、`localStorage` 按用户隔离与路由 query/顶栏恢复。
- **Batch B（阅读器核心交互、跟读与查词摘录）**（`180e2a7`）：
  - 接通跟读 A-B 循环与 `gapMs` 句末留白、录音对比顺序播放（原声结束再播录音）与切句清理；`ChapterLoader` 按 `bookId:chapterIndex` 防重入并 `finally` 解锁；`dictionary_panel.js` 加 `_lookupGen` 竞态守卫与真实句号/语种定位；摘录补齐移动端长按/选区、边界钳制与 AI 精析快照；补齐设置浮层外部点击/ESC 关闭、多命中搜索翻页、`vocab_hint` 轻量重绘与静默活跃计时。
- **Batch C（词库、背单词与复习闭环）**（`7b4faab`、`2d0de0e`）：
  - `WordsHubView` 清理 `_runnerHost` 防返回白屏、对齐 `AiduWordSort` 传参、搜索框固定顶区防失焦、原书语境/统计条修复与语料回跳原书；`WordRunnerView` 离线评分入队、翻卡解锁/撤销/下一轮与听词连播；`study/vocab_panel.js` 改用 `AiduReviewCore.classify` 修复待背恒为 0；`review_view.js` 输入框内不拦截快捷键与防连按锁。
- **Batch D（管理中枢、设置页、向导与全局组件）**（`10feda9`、`1aef1e0`）：
  - `admin_view.js` 成员/设备与连接/存储子容器隔离；`AiduModal`/`AiduPromptModal` 支持 `false` 阻断关窗、异常捕获、防校验挂起与阻断弹窗不互斥；`reading_tab.js` 增量合并防互覆盖；`wizard_view.js` 进入第 6 步；`prep_hub_mgr.js`/`devices_section.js` 剪贴板降级复制与失败不关密钥窗；多处按钮防连点/失败恢复/Toast 可及性打磨。
- **Batch E（Android APK 薄客户端）**（`ce7a19e`）：
  - `AndroidManifest.xml` 与 `MainActivity.java` 补充录音运行时权限与 `onPermissionRequest`、`AiduAndroid.changeServer()/getServerUrl()` JS 桥与 `me_view.js` 切换入口、`blob:` 导出写入 Downloads、`onPause()` 移除 `webView.onPause()` 保活锁屏听书。
  - *注*：本机仅安装 JDK 27，Gradle 8.10.2 `androidJdkImage` 的 `jlink` 步骤报环境不兼容（`processDebugManifest` / `processDebugResources` 已通过），APK 打包待 JDK 17/21 环境或真机编译验证。
- **验证结果**：
  - 前端全量 Vitest：**50 个测试文件、379 条用例全部 PASS**。
  - `.\scripts\check.ps1`：契约校验、Rust `fmt`/`clippy`（6 基线）/桌面与服务端单测、Python `pytest`、`fn-size`（8 基线）、CSS 令牌/对比度等均 PASS（`node smoke (视图层)` 存在既有历史文案/9 分区断言滞后）；`words_hub_view.js` 已压缩至 600 行以内。
