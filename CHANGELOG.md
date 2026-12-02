# Changelog

> 本项目按"一次逻辑独立的大改动一个 commit"记录。近期变更在顶部。
> 项目初建时无版本控制(实测交付 3 本书后建立, 见 tag `v0.1.0-working-3books`)。
> 时间线中的 commit 名可 `git show <commit>` 查看完整说明。

## [Unreleased]

## [2.1.5] - 2026-12-02

### 修复与体验提升: 夜间听书专项 + 全链路用户体验修复 (Batch A ~ E)

- **夜间听书 / 播放 / TTS 专项修复**：
  - `overlay_host.js` 透传 `onClose`；`player.js` 新增 `clearAudio()`、`resumeFlow()` 与 `timeupdate` 睡眠定时检查，解决切无音频章继续发声与锁屏睡眠定时失效。
  - `reader_tts.js` 与 `night_listen_view.js` 补齐代数令牌防 `cancel()` 异步 `onerror` 误杀、切章停 TTS、进度归零、加载提示不被 1s 轮询覆盖、封面竞态与防重入清理。
  - `reader_view.js` 切章停 TTS、清理旧 `_pendingPlay` 并点亮全局起播句内图标。
- **Batch A — 账户安全、多用户隔离与离线同步止血**：
  - IndexedDB Outbox 与 `sync:last:${userId}` 按 `user_id` 隔离，退出登录提示未同步记录数；`sync_engine.js` 拆分 `_debounceTimer`/`_pollTimer` 修复 800ms 防抖失效，`pull()` 失败如实报错并支持 `has_more` 续拉。
  - `main.js` 监听 `aidulc:need-login` 防死循环跳回登录页，Web 端断网启动允许降级进入离线书架；修复 `bridge.js` `currentUser` `ReferenceError`、HTTP 错误人话化、`localStorage` 分用户隔离与路由 query/顶栏恢复。
- **Batch B — 阅读器核心交互、跟读与查词摘录**：
  - 接通跟读 A-B 循环与 `gapMs` 句末留白、录音对比顺序播放与切句清理；`ChapterLoader` 按 `bookId:chapterIndex` 防重入并 `finally` 解锁。
  - `dictionary_panel.js` 增加 `_lookupGen` 守卫与真实句号/语种定位；摘录补齐移动端长按/选区、边界钳制与 AI 精析快照；补齐设置浮层外部点击/ESC 关闭、多命中搜索翻页、`vocab_hint` 轻量重绘与静默活跃计时。
- **Batch C — 词库、背单词与复习闭环**：
  - `WordsHubView` 清理 `_runnerHost` 防返回白屏、对齐 `AiduWordSort` 签名、搜索固定顶区防失焦、原书语境/统计条修复与语料回跳原书；`WordRunnerView` 离线评分入队、翻卡解锁/撤销/下一轮与听词连播；`study/vocab_panel.js` 改用 `AiduReviewCore.classify`；`review_view.js` 输入框不拦截快捷键与防连按锁。
- **Batch D — 管理中枢、设置页、向导与全局组件**：
  - `admin_view.js` 成员/设备与连接/存储子容器隔离；`AiduModal`/`AiduPromptModal` 支持 `false` 阻断关窗、异常捕获、防校验挂起与阻断弹窗不互斥；`reading_tab` 增量合并防互覆盖；`wizard_view` 进入第 6 步；`prep_hub_mgr`/`devices_section` 剪贴板降级复制与失败不关密钥窗。
- **Batch E — Android APK 薄客户端**：
  - 补充录音运行时权限与 `onPermissionRequest`、`AiduAndroid.changeServer()/getServerUrl()` 切换主库、`blob:` 导出写入下载目录、`onPause()` 移除 `webView.onPause()` 保活锁屏听书。

### 视觉与交互打磨: 品牌 Logo 重绘 + 统一矢量图标 + 悬停与手机触控反馈 (2026-12-02)

- **品牌 Logo 与统一矢量图标库**：
  - 重绘 `reader/assets/icon.svg`（暖陶土渐变底 + 翻开精装书页 + 书签缎带 + 生词高亮条与听读声波纹），`shell_view.js` 同步接入同源矢量 Logo。
  - 新增 `reader/components/icons.js`（`AiduIcons`，24×24 线性描边 + 纸感填充，`currentColor` 自动适配浅/深色与 5 套色系），替换阅读器顶栏、手机工具条（先答后核/静默正文/对照台/书签/笔记/放大镜/统计）、模式胶囊（精读/跟读/听书）、句下微条、悬浮听书胶囊、夜间听书、录音跟读、AI 精析、词典发音与背词快捷按钮中的零散系统 Emoji。
- **桌面悬停落差与手机触控落点**：
  - `tokens.css` 补齐 `--rd-state-hover` / `--rd-state-pressed` 并提亮明暗两态悬停/按压对比度，修复 `reader.css` 此前引用未定义变量的静默悬停问题。
  - 顶栏章名改为带目录图标与可旋转下拉箭头的胶囊按钮；手机端增加左侧 3px 主题色竖标与边框落点；章节列表项与正文句子块（`.atomic-block`）在桌面悬停及手机按压时均提供左竖标 + 底色反馈，手机端句块常驻 2px 轻竖标与分隔线以明确可点区域。

### 修复与重构: APK 音频/听书封面修复 + 手机端交互与模块化 + 听歌式背词 (2026-12-02)

- **P0 修复**:
  - Android WebView 音频鉴权：`MainActivity` 补充 `CookieManager.flush()`；`player.js` 在 `<audio>` 报 `error` 时自动用带 `Bearer` 的 `fetch` 转 `Blob URL` 兜底续播，并精确映射 `MediaError.code`。
  - 听书封面显示：修正 `coverUrl()` 误读 `bookpack.cover` 改为读取 `cover_file`；`night_listen_view.js` 补 `onerror` Bearer-Blob 回退及圆形唱片旋转样式。
- **P1 交互重构 & P2 模块化**:
  - 移除阅读器顶栏三胶囊，新增单实例复用的句下操作微条 `views/reader/sentence_action_bar.js`（朗读/跟读/译解说/书签，8px 滑动防误触），左下角 `GlobalStopButton` 升级为「播放 + 🎧 听书」双按键胶囊。
  - 从 `reader_view.js`（1558 行 → 1335 行）拆出 `follow_controller.js` 与 `listen_controller.js`。
- **查词提权 & 听歌式背词**:
  - `dictionary_panel.js` 查词自动静默入池提权；`word_sort_core.js` 新增 `recommendScore`（今日查过 `+2000`）与 `buildDailyStream`（每日 20 词流式推荐）；`word_runner_view.js` 新增 `❤️ 重点记` 与 `👎 太熟了` 单手快捷操作。

### 新增: Aidulc 2.1 — 纯词库点击排序 + 备料中心 (schema v43, 2026-12-01)

按 `docs/01`～`docs/07` 的 v2.1.4 设计包迭代。逐 WP 落实状态见
`docs/V2_1_IMPLEMENTATION_STATUS.md`（未实施项也列在里面, 不藏）。

- **schema v43**（纯加法, 幂等）: `vocab` 增 click_count/play_count/last_clicked_at/added_day
  （存量按 `added_at` 本地日回填）；`reading_sessions` 增 `mode`；新表 `word_events` /
  `prep_nodes` / `ingest_logs`。迁移测试重放两遍断言幂等。
- **纯词库**: `word_events` 事件账本（`event_id` 幂等、词形归一化、14 天 3 次晋升提示）+
  `word_library_service` 整数排序公式（1000/100/10/50 + 4 级 tie-breaker）+ `word_stats_service`
  （4 联 KPI / 趋势 / 榜单 / 分模式时长 / streak）+ `/api/v1/words*`、`/word-events`、
  `/word-stats/overview`、`/words/export.csv`。
- **前端**: `core/word_sort_core.js`（与 Rust 共用 `contracts/fixtures/word_sort_cases.json`
  golden 用例）、`word_event_tracker.js`（10s 防抖）、`overlay_manager.js`、`theme_store.js`、
  `viewport_guard.js`、`vocab_highlighter.js`；新增 `#/words` 页面、词条详情抽屉（原句回溯）、
  全屏背词执行器（翻卡 + TTS 连播 + 睡眠截止时间）；阅读器查词/发音自动记事件。
- **备料中心后端**: `GET /admin/prep/overview`、`POST /prep/heartbeat`（60s TTL 判离线）、
  ingest-keys CRUD、`POST /admin/articles/quick-import`（短文 → 标准单章 bookpack）。
- **文档**: v2.1 七份规范入库（`docs/00`～`07`）、视觉稿 `design/mockups/`、旧三份 2.0 文档归档到
  `docs/archive/v2.0/`；`CLAUDE.md`/`README`/`ROADMAP`/`DEPLOY_13`/`V2_EXECUTION_LOG` 同步。
- **未实施（写在状态表里）**: 阅读器三模式与无音频 TTS 降级（M3-4）、iPad 四档断点壳层（M3-3）、
  管理中枢备料页面（M4-2）、`aidulc-prep://` 协议注册（M4-3）、真机签字（M3-5）、13 发版（M4-5）。

### 新增: 模块化架构 Phase 4 —— v1 数据面 / AI 代调 / 纯备料台 / Colab (2026-11-29)

P2「按需触发」里不依赖额外硬件决策的部分落地; 分片续传与备料端直出 AAC 按触发条件暂不做。
- **v1 数据面** (`server/v1_data.rs`): `GET/PUT /api/v1/reading/{id}`、`GET/POST /api/v1/vocab`、
  `POST /api/v1/dict/lookup` (未配置 AI → 503 `AI_NOT_CONFIGURED`), 全部复用现有 repo/application。
- **AI 代调** (`POST /api/v1/ai/chat`, push/admin): 服务端注入 Key, 客户端永不接触明文;
  受「整本在线外发」授权开关约束 (关闭时 403, 不偷偷花钱), 每令牌 60 次/分钟限流, 记日志不含 Key。
- **纯备料台模式**: 设置新增「运行形态」(`desktop-full` / `prep-workbench`), 重启生效;
  只改模块装配 (备料台不挂生词本), 不迁移/不删数据。后端 `app_mode_get/set` + registry 同步。
- **Colab Notebook** (`colab/aidulc_prep_colab.ipynb`): 挂 Drive → 装依赖 → 组 job_request →
  跑 `aidulc_prep.cli` → 瘦身 zip → 按 push 令牌 PUT 同一 v1 契约 (幂等)。
- 明确本期不做: 分片续传 (实测 VPS 线路推送 45 MB 未出现高失败率, 触发条件未满足)、
  备料端直出 `audio_aac/` (服务端转码已兜底, 书包体积翻倍收益不足)。

### 新增: 模块化架构 Phase 3 —— 一键幂等推书 (2026-11-29)

备料电脑把瘦身书包直接推到 13: 手机书架自动出现, 同一本重推不产生副本、进度不丢。
- **服务端 v1 契约** (`server/v1_books.rs` + `contracts/api_v1.schema.json`):
  `PUT /api/v1/books/{origin_id}` (push/admin)、`GET /api/v1/books` (reader)、
  `DELETE /api/v1/books/{id}` (admin); 正确 HTTP 状态 + `{ok:false,error:{code,message}}`。
  迁移 v40 给 `editions` 加 `origin_id`/`content_sha256` (origin 唯一), 重推按 sha 判定
  `unchanged/replaced`, 替换保留服务端 edition_id; 章节/句数变化返回 `layout_changed`。
- **替换实现改成版本化目录**: 原计划"原地 rename 旧 pack"在 Windows 上会被正在跑的
  ffmpeg 转码占用而 `拒绝访问 (os error 5)` (实测第二次推同一本必失败)。现在新内容解到
  `<id>-v<ts>`, DB 的 pack_dir 指过去, 旧目录由后台线程重试清理 (rename 成 `.trash-*`
  后删, 启动清扫兜底); edition_id/进度/媒体 URL 都不受影响。
- **导出字节确定性**: 固定 zip 条目顺序与时间戳 (2000-01-01)。此前同一书包两次导出
  sha 不同, 服务端幂等永远不命中; 现在第二次推送返回 `unchanged:true` (实测)。
- **导出/导入共同剔除中间产物**: `audio_raw/` + `checkpoints/` 两侧同一条 `is_intermediate`
  判据; 实测 792 MB 书包 → 45.6 MB zip。
- **桌面端** (`services/remote_push.rs` + `commands/remote_push.rs`): 设置新增「服务器推送」
  (地址 + push 令牌, 令牌进凭据库), 测试连接校验连通/作用域/书包版本; 译本子卡 ⋯ 菜单
  「推送到服务器」+ 菜单内显示 从未推送/已是最新/本地有更新; 失败按
  网络/401/403/413/422 版本/5xx 分类成人话。
- 实测: 45.6 MB 真实书包推送 5.5 s, 重推 4 s 返回 unchanged; `push_probe` 连推两次
  第二次 `unchanged:true`; 21→23 条 server 集成测试。

### 新增: 模块化架构 Phase 2 —— 移动端适配与 iPhone 音频兼容 (2026-11-29)

按计划 Phase 2 落地**代码部分**; 实机验收 (iPhone/Android 三视口) 仍待用户按 §八第 0 步实测。
- **朗读三档兼容** (`core/audio_format.js` + 6 条单测): 原生 Opus → 书包自带 `audio_aac/` → 服务端 `?fmt=aac` 转码 → 都不行时明确提示 (含 iOS 18.4+ 出路), 绝不静默无声。
- **Web 音频改 Range 直出** (`player.js` + `AiduLibraryService.audioUrl`): 旧实现把整章 base64 成 Blob (大音频吃内存); 现在直接 `<audio src=/api/books/{id}/media/...>` 流式播放, 桌面仍走本地分块。这也修好了 Web 模式音频读取返回 `{data,total}` 与播放器期望 `data_b64` 不匹配的断链。
- **服务端 AAC 转码** (`application/audio_transcode_service.rs` + `server/audio.rs`): ffmpeg 48 kHz 单声道 48 kbps, 导入后单并发预转, 按需请求未命中回 `202 TRANSCODE_PENDING` 并插队; 缓存放数据目录 `transcode/<edition>/` (不进书包、不写数据库), 删除书包时清缓存; 书架清单返回 `aac_status: bundled|ready|pending` + SSE `transcode-progress`。
- **移动端 Shell**: `styles/mobile.css` (断点字面量唯一处) + `core/viewport.js` (同值常量) + 底部 Tab (书架/生词本/我的, 阅读器隐藏), 窄屏顶栏 48px、查词面板改底部抽屉 (≤65vh)、生词本单列、书库单列。
- **PWA**: `manifest.webmanifest` + `apple-mobile-web-app-*` meta + 图标; 按计划**不引入 Service Worker**。
- **Media Session**: 锁屏/耳机线控播放/暂停/上一句/下一句, 不支持的环境静默跳过。
- Docker 运行时加入 `ffmpeg` (镜像体积 +~100 MB, 待实测回填; 后续可换精简静态构建)。

### 安全: 模块化架构 Phase 1b —— 设备令牌/作用域/流式上传达标 (2026-11-29)

按计划 Phase 1b (P0, 接入公网反代前必须完成)。核心变化: **浏览器 Cookie 不再存访问口令本身**, 而是可逐设备吊销的作用域令牌; 上传与媒体不再整包进内存。
- **设备令牌 v39**: 新表 `api_tokens` (只存 SHA-256 摘要, 唯一写者 `store/api_tokens_repo.rs`), 作用域 `admin/reader/push`。引导口令 `AIDULC_AUTH_TOKEN` 只用于登录换令牌 (恒定时间比较), 设备令牌可单独吊销, 吊销后下一次请求即 401。CLAUDE.md 存储所有权表已登记。
- **ACL 默认拒绝** (`server/acl.rs`): 命令→作用域静态表, 未登记命令一律 admin; reader 可读书/查词/生词/摘录/进度/阅读偏好/导出, 改 AI 配置、删书、增删成员、同步后端一律 403; push 只能探测能力, 不能读阅读数据。
- **配对**: 管理员在「我的 → 设备与令牌」生成 6 位一次性配对码 (10 分钟 TTL), 手机在登录框输入即签发 reader 令牌; 备料台生成 push 令牌, 明文只显示一次。
- **登录防护**: 按来源 IP 限流 10 次/10 分钟 (429); 反代场景 `AIDULC_TRUST_PROXY=1` 信任 `X-Forwarded-For` 最右一跳 (照搬 SELFHOST_VPS 实测结论); HTTPS 下自动 `Set-Cookie: Secure`。登出会吊销该设备令牌。
- **R3 媒体**: 手写 Range + `std::fs::read` 整段读内存改为 `ServeFile` + `as Body::new` 流式 (Range/If-Modified-Since/416 自带), 媒体响应加 `private, max-age=31536000, immutable`。集成测试覆盖 206/416/Content-Range。
- **R3 上传**: `field.bytes()` 改 `field.chunk()` 边收边落盘 (1 GB 上限, 超限即中止), 解压改 `.staging-*` + 原子 rename, 加条目数 (5000) / 解压总量 (2 GB) 防线, 丢弃 `audio_raw/`、`checkpoints/`, 服务启动清扫遗留 tmp/staging/.trash。
- 门禁新增 `cargo test --no-default-features --features server --lib server::` (17 条: 公开面/登录换令牌/配对单次使用/reader 403/push 隔离/吊销即 401/向导恒 done/查词错误码/Range)。

### 新增: 模块化架构 Phase 1a —— 能力声明驱动装配 + 纯净书架 / 「我的」(2026-11-29)

按 [docs/UPDATE_2026-11-29_MODULAR_ARCH.md](docs/UPDATE_2026-11-29_MODULAR_ARCH.md) Phase 1a 落地。目标是结束"桌面单体外壳硬塞进 Docker"的补丁式适配: 服务端空卷首启直接进书架, 全站没有模型/显卡/原书/数据目录入口。
- **唯一推导链**: 新增 `domain/runtime_profile.rs` 纯函数 `derive(mode, features) → modules` (6 个单测: 三形态矩阵 + "无 GPU 桌面端仍有备料台" + 未知 mode 回落 desktop-full)。桌面新命令 `runtime_capabilities` 与 13 服务端共享同一结构; `/api/capabilities` 瘦身为公开启动信息 (runtime/mode/api_version/server_version/auth_required), 不再泄露模块与模型配置。
- **服务端零向导**: `wizard_state` 恒返回 `{status:"done", skipped_in_server:true}` 并用 `wizard_service::TOTAL_STEPS`, 不再写死 `set_step(3)`; 查词在未配置在线引擎时返回错误码 `AI_NOT_CONFIGURED`(invoke 仍 200+ok:false, 多带 `error_code`), 不再用占位释义冒充成功。
- **前端装配**: 新增 `core/runtime_modules.js`(默认落点/路由守卫/导航项/细粒度 feature, 6 条 vitest) + `main.js` 启动状态机 (Probe→Login→Caps→Mount→桌面检查→Route)。视图改为按需实例化, 服务端不再 new 出 LibraryView/PrepView/ModelsView; `#/prep`、`#/settings`、`#/wizard` 在服务端被静默重定向到默认书架, 桌面端行为零变化 (探测失败回退 desktop-full, Web 端失败显示错误与重试)。
- **纯净书架** `views/bookshelf_view.js`: 平铺可读成品 + 最近阅读/搜索/空书架两步引导; 订阅 `library-changed` 自动刷新; 列表接口补齐 `cover_file`/句数/音频时长 (读 bookpack 头, 不整本读入)。
- **管理中心** `views/admin_view.js` + `views/admin/*`: 阅读偏好(复用桌面控件)/AI 查词服务(只显示"已配置 + 末 4 位", 绝不回显明文)/书包管理(上传/清单/级联删除)/同步与备份(CF + `.aidu-data` 导出导入)/账户(退出登录); reader 作用域看不到书包管理, AI 只读。
- **查词面板降级**: `local_llm_dict=false` 时不渲染"重置本地模型"和显卡占用检查, 改为"去 AI 查词设置"/"请联系管理员配置"。
- 门禁新增 `cargo check --no-default-features --features server --bin aidulc-server` (已实测 Windows 可编过); 视图冒烟新增 22 节 (书架/管理中心作用域/查词降级共 17 条断言)。

### 新增: 13 Docker 服务端 (`aidulc-server`) 与阅读器 Web 化 (2026-11-28)

解耦本机重资源依赖: 备料继续由本机 GPU/Colab 产出瘦身书包 `.zip`, 13 作为常开主库承载 Web 阅读、在线 API 查词、生词本 SRS 与 CF 同步。
- **跨平台与依赖隔离**: `Cargo.toml` 拆分 `desktop` (Tauri) 与 `server` (Axum) 双 feature; `win32job` 与 `keyring` 归入 `[target.'cfg(windows)'.dependencies]`; `services/credentials.rs` 在 Linux 下走 `0600` 权限文件存储与环境变量兜底; `services/process.rs` 统一隔离 `CREATE_NO_WINDOW`。
- **Web 服务端 (`src-tauri/src/server/`)**: 按单一职责拆分为 `mod.rs`、`auth.rs`（`AIDULC_AUTH_TOKEN` 口令鉴权）、`media.rs`（Range 流式媒体直出 + `.zip` 书包上传 + `.aidu-data` 备份）、`dispatch_read.rs`、`dispatch_dict.rs`、`dispatch_vocab.rs`、`dispatch_system.rs`、`dispatch_sync.rs`，全部文件控制在 118–327 行。
- **前端最小适配 (`reader/ipc/bridge.js`, `reader/main.js`)**: 浏览器环境自动走 `/api/invoke/*` + SSE `/api/events`, 书包导入走网页上传, 生词本发音降级 Web Speech API, `/api/capabilities` 探测无本地 GPU 备料时隐藏备料台入口。
- **桌面端单一职责拆分**: 原 `commands/library.rs`（985 行）拆分为 `commands/library.rs`（511 行，移出豁免清单）、`commands/bookpack.rs`（379 行）和 `commands/book_transfer.rs`（108 行），同步更新 `ipc/registry.rs` 与 `main.rs`。
- **Docker 部署与验证**: 多阶段 `Dockerfile`（`rust:bookworm` → `debian:bookworm-slim`，镜像 103 MB，不含 Python/CUDA）+ `docker-compose.yml`，部署至 `10.1.1.13:8115` 实测 `healthy`；本机 `scripts/check.ps1` 26 项全绿（clippy 持平基线 7）。

### 修复: 立即同步拉不回云端已有生词(2026-11-21)

用户现场: 云端 1000+ 词, 本地只有 6 个, 点「立即同步」后本地还是 6 个, 界面却显示已同步。
- **根因**: 桌面端「立即同步」是"先推后拉", 但拉取用的是 **push 返回的 rev** 当 `?since=`,
  而 worker 的 rev 是全 deck 单调递增的版本号 —— 刚推完 6 个词, 这个 rev 已经是服务端最新版本,
  `词条 rev > since` 一条都不命中。云端存量词永远拉不回来, 进度却被推进到最新, 之后的「拉取」
  也一直从错误的位置开始。(单独点「拉取」不受影响, 因为它用 `last_pull_rev`。)
- **修复**: 拉取改用本地上次真正拉到的 `last_pull_rev` 作 since; 先推后拉的顺序不变(推完再拉,
  本地未推的改动仍不会被远端覆盖)。同一处还有一条同源问题: 推送只成功一部分时那条路径也没走到拉取,
  却把拉取游标写成了推送后的 rev —— 一并改成停在原处。
- **自愈**: 新增迁移 v38, 把所有 `sync_state.last_pull_rev` 归 0 —— 已经写坏的游标不会自己回头。
  下次同步重新全量拉一遍, 合并仍按 `updated_at` 新者胜, 本地较新的词不会被覆盖, 只是多一次下载;
  `last_push_at` 保留, 不触发全量重推。
- 测试: mock worker 改成和真 worker 一样按 `词条 rev > since` 过滤; 新增
  `fresh_local_pulls_existing_remote_deck_after_push`(新设备 1 词 + 云端 3 词 → 同步后 4 词)、
  部分推送失败不推进拉取游标的断言, 与迁移 v38 的回归测试。

### 同步页: 「连接同步服务器」引导卡(2026-11-16)

用户反馈: 填了 Worker URL 之后完全不知道怎么继续。根因是"新增后端(名称+URL)"只把地址加进列表、不连接, 真正换 token 的是
下面另一行"CF Worker URL + 密钥框", 两处重复又没有任何说明; 配对手机、加电脑的入口还藏在「更多」里。
- 同步页最上面新增引导卡: ① 同步地址 ② 凭据 → 「连接」。输入框下一句话实时说明当前输入会被当成 6 位邀请码还是 ROOT_SECRET、还缺什么。
- 连上后卡片显示"✓ 已连接", 并直接给「添加另一台电脑」(把 6 位码显示在界面上, 不再是一闪而过的 toast)和「手机扫码连接」。
- 去掉重复的 CF Worker URL / 换 token 行; 「新增后端」收进"高级: 管理多个同步服务器"折叠。
- 连接失败时说原因和下一步(邀请码过期/ROOT_SECRET 不一致)。判定逻辑在 core/sync_credential.js (单测 5 条) + 视图冒烟 9 条。
- SELFHOST_CF/VPS 文档同步改成新流程, 并写明"忘了 ROOT_SECRET 去哪找"。
- **粘贴手机配对链接直接连接**: 凭据框里粘贴 `https://…/#t=<令牌>&u=<地址>` 形式的链接(「手机扫码连接」复制出来的、或像 13 上 homepage 卡片那样存下来的), 自动拆出地址和令牌, 不必再找 ROOT_SECRET。
  新命令 `sync_connect_token` **先联网验证令牌再保存**(无效/被踢返回 401 → 明确报错, 不存成"已连接")。线上实测: 假令牌 → HTTP 401。
  代价: 和手机共用同一个令牌, 手机上「踢掉这台设备」会让桌面一起失效; 服务端 user 未知按空记, 之后若改用邀请码连接会全量重推一次(不丢数据)。
未在真实窗口里点过。

### 开箱体验收尾: 带朗读样书 / 系统通知 / 磁盘预检 / 拆长函数(2026-11-16)

- **E1 带朗读的内置样书**: 随安装包发 Alice's Adventures in Wonderland (1865 公版) 前三章 11 句的成品, 用真实侧车(Qwen3-4B 讲解 + Kokoro af_heart 朗读)跑出, 11/11 句五阶段全成功; 书包 32 KB + 音频 184 KB 编进二进制, 新用户不装模型就能听着读。向导完成页把它排第一。老用户导入过的纯文本样书再点导入会补齐音频。
- **E3 系统通知**: 备料结束且窗口不在前台时弹一条系统通知(完成/部分失败/失败文案不同), 设置页「处理完成通知」可关, 默认开。用 WebView 自带 Notification API, 没加 Rust 依赖。
- **E4 磁盘预检**: 单书/批次/批量三个备料入口开始前检查数据目录所在盘可用空间, 不足 2 GiB 时拒绝并给出剩余/需要的 GB 数和出路; 查询失败时放行。
- **E6 拆长函数**: `main.rs::main`(447 行)按启动阶段拆成 7 个函数, `settings/system_tab.js::render`(468 行)拆成各区块方法; 超标函数基线 17 → 15。

### 阅读器: 没处理成功的句子有标记, 可就地重试(2026-11-15)

备料可以部分成功(某句翻译/讲解/朗读失败时书包照常生成, 失败句写静音占位), 但阅读器此前完全不看句子上的 `status` / `failedStages`,
读到没译文或没声音的句子分不清是程序坏了还是本来就失败了, 也没有补救入口。
- 句旁常显「!」(不依赖 hover), 点开说明缺哪些环节(分词/翻译/讲解/朗读/逐词高亮), 朗读类失败会说明"播放时是静音"。
- 「重试失败句」按书反查生成它的任务(新命令 `job_retry_for_book`), 只重跑失败/未完成的句子, 已成功的不重做; 任务在跑/已取消/记录被清理时给可操作的提示。
- 判定只信后端写下的事实, 不去猜"译文为空=失败"(无可翻译内容的句子会被刻意跳过)。

### 安全与可访问性小修: 配对限流按来源 / innerHTML / aria-label / 减少动态效果(2026-11-15)

- **同步服务端**(`cloud/worker`): 配对码兑换限流从"按被猜的码计数"(换码即绕过, 100 万个码可无限枚举; ROOT_SECRET 路径不限速)
  改为按来源计数 + 全站每分钟失败上限。VPS 入口由 `server.mjs` 写可信来源头; 经 CF Tunnel 部署请加 `TRUST_PROXY=cf`,
  经 nginx/caddy 加 `TRUST_PROXY=1`。**已部署的服务端需重新部署才生效。**
- 阅读器: 4 处把文本拼进 `innerHTML` 改为 `textContent`; 20 余个只有图标的按钮补 `aria-label`; 系统开了「减少动态效果」时
  过渡/动画和 JS 平滑滚动都收敛为瞬时。


### 可交付: 侧车依赖锁 / 文档归档 / 检查更新 / 发版脚本(2026-11-15)

按 `docs/EVALUATION_2026-11-15.md` 阶段二落地 (D1–D5, 每项单独提交)。
- 侧车依赖: `prep/pyproject.toml` 声明 7 个直接依赖精确版本, `prep/requirements.lock` 锁 105 个包, `scripts/check_venv_lock.py` 三方比对并接入门禁。
- `docs/ROADMAP.md` 从 1042 行收敛到 101 行(只留开放项), 已完成阶段文档移入 `docs/archive/`。
- 设置页「检查更新」: 只在点按钮时联网一次查 GitHub Releases, 不带用户数据, 不下载不替换。
- `scripts/release.ps1` 发版脚本 + `docs/SMOKE_NEW_USER.md` 新用户走查清单(发版前置条件: 该版本要有走查记录)。
- **未做**: `v0.2.0` tag(要先有人走查); 在全新目录真装一遍侧车依赖; `release.ps1 -Apply` 端到端。

### 稳固: 快照可恢复 / 同步失败不再显示成功 / 锁中毒不再连环崩溃 / 导入如实计数(2026-11-15)

按 `docs/EVALUATION_2026-11-15.md` 阶段一落地 (S1–S5, 每项单独提交)。
- 数据库快照可恢复: 设置页「数据快照与恢复」+「找不到书库」弹窗第 4 个按钮。恢复在重启后、开库之前生效,
  替换前当前库另存为 `data-before-restore-*`。
- 同步拉取: 远端词条写本地库失败时不再推进 `last_pull_rev`、状态显示「同步失败」(此前显示已同步且这批变更永远拉不到)。
- 全库 172 处 `lock().unwrap()` 换成可从中毒恢复的 `lock_or_recover` (一个线程持库锁时 panic 不再让所有命令连环崩溃)。
- 任务进度/排队/登记书库等失败改为记日志; 恢复备份时写库失败的条目不再计入「已恢复 N 个生词」, 提示里说出没导入几条。

### feat: 摘录标签从固定三分类改成用户自定义, 修复选区交互 bug(2026-09-05)

同一天分两轮返工。第一轮先修"点摘录按钮没反应"——根因是"显示"(判定选区变化)和
"隐藏"(点别处收起)共用同一个全局 `document` `mouseup` 监听, 点按钮自己产生的
`mouseup` 会把刚点的按钮在 `click` 派发前就地摧毁重建, 浏览器不会对已摘掉的元素派发
`click`。**第一版修复实际更差**: 把监听器绑到 `getContainer()` 查到的节点上, 但
`attach()` 在正文容器插入真实 DOM **之前**调用, 那一刻查不到节点, 静默 fallback 回
`document`——等于没生效, 而且顺手删掉的"忽略按钮自身"判断也没了。真正修法是不在
`attach()` 那一刻把监听器绑死在某个节点引用上, 而是两个监听器都留在 `document`,
事件触发时**现查**当前正文容器判断目标是否在范围内。这次之后, 涉及 DOM 事件时序的
改动一律搭一个独立 HTML 页面用真实浏览器操作验证, 不再只靠读代码推理。

同一天用户接着反馈: 顺手加的"默认/待复习/生词相关"固定三分类不够用, 而且完全不知道
去哪加标签。改成用户自建标签(新增 `highlight_tags` 表, `highlights.kind` 从固定枚举
变成自由文本——空串未分类, 非空是某个标签 id), 摘录面板加"管理标签"入口, 摘录成功
后原地弹出标签选择器, 导出补上 HTML 和"打印/存为 PDF"(借系统打印对话框, 没有引入
PDF 生成库)。真机测试过程中还抓到一个真实 bug: 删标签后端会级联清空引用它的摘录,
但前端内存缓存没跟着同步, 标签"找不到就当未分类"的兜底文案被导出逻辑误当成真标签,
印出`**[未分类]**`这种荒谬方括号——修法是标签增删改后主动跑一遍孤儿引用清理。
详细决策/坑记录见 `memory/reader.md` 附录"摘录标注与自定义标签域"。

### fix: 查词失败自动重试一次, 不再依赖用户点重置(2026-09-05)

上一条修复解决了"失败不该被当成答案", 但用户追问得更进一步: "为什么不重新指定即使
失败也可以重新用本地来查询的方式从结构上杜绝这个问题" —— 与其教用户在失败面板点
「重置本地模型并重试」, 不如让失败本身自动可恢复。

`dict_daemon::lookup` 现在自带一次内部重试: 第一次失败(挂死超时/进程提前退出/写请求
失败)→ 自己调 `stop()` 清一次注册表 → 再试一次 → 仍失败才把(第二次的)原因交给上层。
多数瞬时故障用户根本看不到失败态。重试有界(只一次), 不会拖成无界等待; 面板的手动
重置按钮留着当自动重试也失败之后的最后兜底。

这类"kill + 重建 + 重试"而不是"温柔处理错误状态"的思路, 是 crash-only 软件设计
(Candea & Fox 2003)的延伸 —— 系统唯一的恢复路径就是重启, 让这条路径被反复演练、
足够可靠, 而不是另开一条没测过的"优雅降级"分支。

### fix: 查词失败被永久当成答案缓存, 导致同一个词永远秒失败(2026-09-05)

用户实测复现: "suggested 秒失败, 点重置也秒失败"。根因排查发现是一个独立于超时/截断
的更严重的 bug —— `word_lookup` 之前无条件把 daemon 调用结果(不管成功还是失败占位)
传给 `persist_llm`, 而失败占位把失败原因编进了 `meanings[0]`(如"suggested 的词义查询
失败 (...)")。这段"假词义"就这样被当成真答案写进个人词典缓存, 还经 `upsert_if_absent`
合并进 first-write-wins 的共享词典基底(几乎不会被后续成功结果覆盖)。下次查同一个词,
`lookup_local` 直接命中这条缓存瞬间返回"失败"——**从没有真正再碰过本地 LLM**, 这才是
"点重置也秒失败"的真正原因: 重置杀的是守护进程, 但请求在第一步(读个人缓存)就返回了,
根本没走到守护进程那一步。"未配置 LLM 模型"的占位分支有同一个毛病。

根子是一个 stringly-typed 错误编码问题: 用同一个 `LookupTuple`(String/Vec\<String> 的
元组)表示"真答案"和"错误占位"两种语义完全不同的东西, 靠字符串里藏关键词和人肉记住
"这条分支不能持久化"来区分, 类型系统帮不上忙。这次的修法是给结果显式带一个"是否真
生成成功"的 bool, 调用方据此决定要不要落库(`word_lookup` 只在成功时调
`persist_llm`, 否则改调新增的 `dictionary_service::unsaved_llm_lookup`, 只组装响应
给面板渲染, 绝不碰 `DictRepo`/`DictBaseRepo`)——这是"补丁级"修复, 更彻底的版本应该是
把 `LookupTuple` 换成 `Result<LookupTuple, String>` 或专门的 enum, 让"把失败传给持久化
函数"直接编译不过, 留作技术债记在 `memory/dictionary.md`。

这个 bug 已经存在了一段时间(失败占位的设计从 2026-08-11 就有), 老用户机器上大概率
已经有历史脏数据 —— 加了 `DictRepo`/`DictBaseRepo::cleanup_failed_entries`, 在
`main.rs` 启动流程里常驻调用, 一次性清掉 `meanings`/`payload` 里含"词义查询失败"/
"词义待补充"字样的行, 让这些词能重新走一次真实查询(清完之后恒为 no-op, 代价可忽略)。

### fix: 查词偶发失败 —— LLM 生成词典 7 个字段超预算截断, JSON 未闭合报解析失败(2026-09-05)

用户实测复现: 查 "dixie" 报 "Unterminated string starting at: line 1 column 478", 点
"重置本地模型并重试"仍然失败。根因是 `dict_lookup.py` 固定 `max_tokens=200`, 词典要
生成 7 个字段(pos/phonetic/meanings/examples/example_zh/usage/phrases), 有些词生成
量超预算, JSON 右花括号还没写完就被截断, `json.loads` 必然报同一个"字符串未闭合"——
这不是进程挂了, 重置只是重新触发同一次必然失败的生成。

照抄 `llm/stage.py` 里 `EXPLAIN_MAX_TOKENS`/`EXPLAIN_RETRY_MAX_TOKENS` 那套已验证过的
修法: 首次给 200 token 基础预算, 只对 `json.JSONDecodeError`(不是任意异常, 避免误吞
`complete()` 本身的推理失败, 单测 `test_failure_isolated_and_continue` 锁住了这条
边界)用 400 token 重试一次。

### feat: 查词失败面板自诊断/自修复 + 多词典源管理(2026-09-04)

用户报告"本地模型没拉起来, 没有检查/重置按钮"。`dict_daemon::stop()` 早就存在且幂等,
但没有 Tauri command 把它暴露给前端 —— 查词失败只能等 30s `LOOKUP_TIMEOUT` 被动检测
到挂死。新增 `dict_daemon_reset` 命令, 面板报错时点按钮立即强杀重建。另外"模型被
占用"最常见的根因是显卡被外部进程占着, `gpu_status`/`gpu_kill_process` 早就写好了
(用于"打开书"流程), 这次复用同一对命令接到查词失败面板, 命中就给"关闭占用进程并
重试"。

顺带按用户设计做了两处查词体验调整: "用本地 AI 再查一次"改成不分来源常驻可点(原来
只在词典基底命中时才出现, 换了新模型也能重查一次); 在线 AI 查词结果新增"存入我的
词典"确认步骤 —— 只写个人词典缓存, 不碰全体共用的词典基底, 避免一次可能出错的在线
查询静默污染这台机器上其他人/其他档案看到的默认答案。

另外新增多词典源管理: `dict_base_import_file` 早就支持导入 JSONL/CSV, 但所有导入词条
混进同一个笼统的 'custom' 桶, 删不掉某一批。加 `dict_base_sources` 表(文件名/标签/
词数/时间)+ `dict_base.source_id` 列, 设置页新增"我的词典源"列表, 逐条可删。

### fix: 拼接与时间轴各信各的 —— 上一轮留下的句 wav 被当成本句音频拼进去(2026-09-01)

上一条把 40 章归类成"时间轴自身坏、重跑修不好"。**归类错了**, 它和"陈旧 opus"是同一个
家族, 只是发生在 wav 层。逐句追 Hatchet ch000(错位 −21.3s):

```
句158 = "Bad."
  checkpoint: audio=null, failedStages=[tts, align]  → 时间轴按占位给 500ms
  磁盘:  s00158_sil.wav    500ms   (08-18 这一轮写的占位)
         s00158.wav      21800ms   (08-13 上一轮留下的; 那轮句子切分不同,
                                    158 号指的是**另一句话**)
```

`_encode_chapter` 的规则是"磁盘上有 `s{i:05d}.wav` 就拼它", 于是音轨里凭空多出 21.8 秒
不相干的朗读, **从这句起恒定错位到章尾**。

根因: **同一句的时长有两个来源而且会打架**。tts 命中 checkpoint 时只从 checkpoint 借时长,
从不看磁盘那个 wav 多长; pack 拼接只看磁盘, 不看时间轴。两边各信各的, 谁也发现不了。

修法: 定唯一权威 = **时间轴**。新增 `_sentence_plan(out_dir, ch)` 产出逐句"拼哪个文件 /
多长", 句 wav 只有时长对得上(±50ms)才用。`_encode_chapter` 与 `_chapter_opus_ok` 共用
**同一份计划**, 而不是各自照着同一条规则再算一遍 —— 后者正是这个缺陷的形状。

顺带: 缺失句原来固定补 0.5s, 改成补**时间轴给它的时长**(时间轴说 2 秒而 wav 没了, 补
2 秒后面全对得上, 补 0.5s 则整章错位 1.5s)。真正合成失败的句在 tts 阶段本就拿到 0.5s,
常见情况行为不变。

重跑清单因此从 62 章升到 **99 章 / 8 本**(Wild Robot 30 / Wonder 22 / Winn-Dixie 14 /
Despereaux 12 / Holes 12 / Hatchet 7 / Number the Stars 1 / Tuck Everlasting 1), 另外
8 本共 449 章一章都不用跑。The First State of Being 反而从"1 章坏"变成 0 —— 它那章只是
缺 wav, 按时间轴补静音就对上了。

### fix: 校准接缝把句子压成零长度; 书签跳转量位置时插图还没落位 (2026-09-01)

三个用户实测报上来的问题:

**① "我对齐了这一句, 结果这一句根本对不上, 还弹播放失败"** —— `repairMonotonic` 原来
先从前往后钳 start, 那是把**后面**的句子往前挤, 而"后面"正是刚平移过去、想要对齐的那几
句。实测 ch16 锚点 `-13000` 时句 39/40/41 全部 `end == start`。零长度的后果:
`findSentenceIndex` 判命中用 `t >= start && t < end`, 永远不命中(高亮不上); `playOne`
把停止点设成句末 == 句首, 第一帧就 pause, 打断 `play()` 抛 AbortError(报"播放失败")。
改成只从后往前扫一趟, 一趟满足全部三条约束, 且天然优先保住靠后的句子。
另: `play()` 的 AbortError 不再报给用户(那是正常时序, 原来一律报"播放失败"是噪音)。

**② 分段锚点改成整章平移** —— 上面那条治了"锚点句自己被压没", 但接缝处**总得**牺牲一边:
牺牲前面那几句, 就变成"往回退一句没有声音", 面板还说"声音已经念过去了"。用户拍板:
"你是不是应该把前面所有的音频都顺序地提前, 这样我读前一句就不会出现声音已经过去了";
"如果声音还是错的, 我再修正一下或者复位就可以了"。改成整章一个偏移: 没有接缝, 也就没有
零长度句(只有章首会被 0ms 钳住)。表结构不动 —— `from_sentence` 仍是主键的一部分, 只是
恒写 0, 免一次迁移; 库里旧的分段锚点在下一次微调时被清掉。

面板的"从第 55 句起生效"也随之去掉。它本来就没意义: 正文里句子并没有编号, 用户认不出
第 55 句是哪句(用户原话)。中间试过改成显示原文摘要, 整章语义下不再需要。

**③ 第一次打开一本书时点书签, 会滚到书签下面很多行** —— 插图是 `<img>` + 异步设 src
(base64 走 IPC 读盘), 而 bookpack 的图片记录只有 `{file, at}`、**没有宽高**, CSS 也只给了
max-width/max-height, 所以 src 到位之前每张图高度是 **0**。`scrollIntoView` 照着"没有图"
的短布局算, 图随后撑到 60vh, 目标句被顶到视口下方。第二次就正常 —— "只有第一次错"正是
资源未就绪的签名。新增 `renderer.figuresSettled(uptoIndex, 2000ms)`, 量位置前先等目标句
之前的插图落位(等 `<img>` 的 load 事件而非 IPC 返回: 设完 src 还要解码+回流才有高度),
有 2s 上限免得读盘慢时把跳转卡死。

**引导语**: 零长度句(整章平移到章首之外)的提示从"声音已经念过去了"改成告诉用户下一步 ——
"用 ⏱ 里的「高亮延后」调回来, 或「复位本章」"。用户当场提的: "这个引导不太对吧, 是不是
应该引导我该怎么做"。

### fix: 跟读校准三处不可用, 并删掉「自动对齐」(2026-09-01)

上一条做的校准面板用户实测后三处不可用, 每处都有数据佐证:

- **对齐算的是废数**: 拿"高亮停在哪句"当"用户听到哪句", 而这两者不同**正是**要校准的
  原因。`delta = 播放头 − 该句起点` 永远落在 [0, 句长) 里。库里残留的 ch5 句54 = +4146ms
  就是这么来的。
- **微调按钮会撒锚点**: 通篇模式下当前句随播放前进, 连按四次会在四个不同句上各建一条
  锚点(实测库里 ch5 留下 55/56/57/60 四条)。改成打开面板时**冻结**校准目标。
- **±号读反**: "偏移 +0.5s" = 区间整体后移 = 用户看到的**高亮变晚**。数值方向与观感方向
  天生相反。面板改为只出现「高亮提前 / 高亮延后」, 步长 ±0.1/±0.5 → ±0.5/±2。
- **区间重叠**: `repairMonotonic` 只修 start 不修重叠, 向下接缝上一句的 end 会盖住后面
  好几句(实测 ch5 那两条废锚点让句54 变成 207921..222271, 而句55 起点 213293, 重叠 9 秒),
  `findSentenceIndex` 的二分前提失效 → 高亮在一句上卡十几秒再连跳好几句。补反向钳位。

**「自动对齐」两轮修完仍不可用, 已删除**, 只留手动微调 + 复位:

1. 第一轮锚点打在"听到的那句"上, 而锚点语义是"从第 N 句起平移、之前的原封不动" ——
   高亮落后时播放头所在的那句排在锚点前面, 当场纹丝不动。改成锚在靠前那句后, 用真实
   时间轴测 9/9 全对。
2. 第二轮撞到设计上的天花板: **句子够长时它无解**。错位小于句长时用户听到的就是高亮
   那一句, 起点之差恒为 0。而句子十几秒长是常态 —— 在最常见的量级上它是失效的。
   要句内精度得把选择粒度降到**词**, 那是另一套交互; 手动微调已经够用, 不值得再叠一层。
   **一个用不上的按钮比没有更糟**, 所以是删而不是留着当摆设。

另: `player.speed` 补 setter, 写它立刻推给正在播的 audio(原来只在 playFrom/playOne 里
设 playbackRate, 设置页改语速对正在播的这章要等下次点句才生效)。顺带澄清高亮与语速无关
—— `currentTime` 是媒体时间, 不随 playbackRate 变。

**误差形状更正**: 上一条写的"误差是阶跃函数、平移一次管到章尾"只看了 ch007。同法复测
ch005(silencedetect 逐句核)发现不成立: 前 34 句吻合, 之后残差持续累积到章尾 −3.9s。
一章可能要打几个锚点。


### fix: 跟读错位且"无法修正"的根因 —— 陈旧章节 opus 被判"完好"(2026-08-31)

用户报 Because of Winn-Dixie 第五章跟读错位, 且**重跑备料也修不好**。"修不好"这三个
字是关键线索, 它指向的不是生成质量, 是**缓存失效判据**。

`pack.py::_chapter_opus_ok` 决定"这一章 opus 能不能跳过重编码", 旧判据是
`opus 文件大小 >= 预期 * 0.9`, 预期按 `total_wav / 24` 算。两层错:

1. **字节率口径本身是错的**。注释断言"wav 是 float32(96000B/s)", 但 `tts/stage.py` 走
   `sf.write(path, float32数组, SR)` —— **soundfile 的 WAV 默认 subtype 是 PCM_16, 数组
   dtype 不决定文件位深**。实测 wav 头: `audioFormat=1(PCM) 位深=16 字节率=48000`。
   期望值只有真值的一半 → `>= 期望*0.9` 实际等价于 `>= 真值*0.45`, **容差是 55% 而不是
   注释以为的 10%**。(2026-08-13 那次把 `/12` 改成 `/24` 的"修复"前提就错了, 反而放松了
   一倍。)
2. **就算口径对了, 用文件大小当缓存失效判据也不成立** —— 它只能看出"产物被截断",
   看不出"产物是上一轮跑的、和现在的句子对不上"。

后果: 陈旧 opus 永远被判"完好", 重跑备料永远不重编那一章。实测 Winn-Dixie:

```
ch005  opus 比其输入 wav 短 3944ms      ch007 短 9694ms      ch016 短 13544ms
旧判据对这 28 章抓到 0/4
```

误差形状是**阶跃函数**(暴力搜索每段最佳恒定偏移: ch007 句 0-49 恒定 -240ms、句 50-99
恒定 -9500ms, 每段命中 10/10 —— 即单一常量能让该段所有句边界落在真实静音 150ms 内)。

判据换成**比时长**: `|opus实际时长 − Σ输入wav时长| <= 50ms`。这不是启发式, 它就是判定
"坏"的那把尺子本身。容差 50ms 有实测依据: 本轮真编出来的章差值**稳定就是 +6ms**
(28 章无一例外, opus 编码前导), 输入变过的章最小也差到 32~44ms 往上。

实现过程中**写了又删两条**, 都是被真实数据否掉的:

- **mtime 判据**("opus 比输入 wav 旧就判陈旧")看着合理, 实测把 28 章里 24 章判成陈旧 ——
  **Kokoro 是确定性的, 同样文本重新合成得到同样音频**, wav 被重写不代表内容变了。它也
  提供不了加速(ch025 是 mtime 说完好、时长说坏, ffprobe 每章都得跑)。既不安全也不省事。
- **孤儿文件检查**(2026-08-19 加的)删掉。孤儿 wav 只是磁盘残留, **不证明 opus 是拿它们
  编的**(`_encode_chapter` 只遍历当前句列表); 真拿旧的更大句集编的, 时长会多出以秒计的
  量必被抓到。留着它实测把 21 个好章判成坏的。**有直接测量就别留代理指标。**

全库扫描(修好后的判据): **7 本书 62 章需要重编**(Wild Robot 19 / Winn-Dixie 13 /
Holes 12 / Wonder 9 / Despereaux 7 / Number the Stars 1 / Tuck Everlasting 1), 7 本完全干净。

**职责边界**(实测厘清, 别再混): 本判据只回答"opus 与当前 wav 是否吻合"。另有 40 章是
**时间轴自身**与 wav 对不上。

> 2026-09-01 更正: 当时把那 40 章判成"tts/bookpack 侧的独立缺陷, 重跑 pack 修不好"。
> 追下去发现不是 —— 是磁盘上留着上一轮的、属于**别的句子**的 wav 而拼接照单全收,
> 见本文件顶部那条 fix。现在归本判据管, 且重跑就能修好。

### feat: 跟读时间轴人工校准(分段锚点, 迁移 v34)

算法和管线保证不了的情况总会有(今天是拟声词, 明天是鸟叫、机械声), 所以给一个逃生舱:
顶栏 ⏱ → **「以当前句对齐」**(把正在念的这句搬到当前播放位置)/ ±0.1s ±0.5s 微调 /
复位本章。**调整从当前句起生效, 前面的不受影响**; 存 DB, 下次打开还在。

三条设计决定:

- **分段锚点不是全章一个值**: 一章可以有多个跳变点(ch005 前半 -280ms、后半 -4150ms),
  全章单值会把已经对的那半推歪。
- **存 DB 不写回 bookpack.json**: bookpack 是备料产物, 重跑一次就没了。
- **不带 user_id**: 修的是成品音频自身的偏差, 谁听都一样偏, 与 vocab/highlights 那类按人
  隔离的数据性质不同。

防"无限成长"五道: 复合主键让反复微调走 UPSERT(行数=锚点数而非点击次数, 有测试锁定:
点 20 次仍只有 1 行)/ 偏移归零删行 / 冗余锚点删行 / 每章硬上限 64 / 删成品时级联删除。

性能: 锚点在开书时并进已有的 `Promise.all` 拉一次(通常 0 行), 切章零 IPC; 偏移在章节
加载时**一次性** O(n) 平移进 `sentence.audio`(162 句 0.023ms / 3972 句 0.123ms), 播放热
路径 `_tick`/`highlightAt`/`findSentenceIndex` **一行未改**。词时间轴是句内相对的, 句子
一挪词自动跟着走。

踩到的两个坑: `findSentenceIndex` 是二分查找、要求 start_ms 单调不减, 而句长只有 2-4s
却要平移 -4150ms, 朴素实现会让锚点句跑到前一句前面**破坏二分前提** → 平移后必须跟一趟
单调性修复; 而单调性修复是**有损钳位**, 所以应用偏移必须**基于原始快照重算**而不是在
现值上累加, 否则实时微调会叠加多遍、且钳过一次就调不回去。

### fix: 对齐器指针停滞导致整句从失配处起全丢时间轴

`align_tts_words_to_segments` 里 token 失配后 **`si` 原地不动**, 之后每个正常 token 都拿去
和卡住的位置比、必然全败 → 整句从失配处起全丢词时间轴、高亮冻结。(2026-08-04 那次把
`break` 改成 `continue` 只解决了"提前终止", 没解决"指针不推进"。)

**ch7 #42 的机制在代码上可直接验证**: spaCy 把 `little-miss-know-it-all` 切成 **9 个**
segment(little/-/miss/-/know/-/it/-/all), 而 `MAX_SPAN = 6` —— 拼接最多试到 6 个,
**永远拼不出这个词**。不需要跑 Kokoro 就能确认。

实测触发的是**缩写和连字符复合词, 不是拟声词** —— 狗叫台词(`Aaaaaarrooo` 等)实测
9/9 全覆盖, 拿音频能量包络逐 50ms 格比对, 标注区间与真实发声完全吻合。真实失配最严重
的是 ch18 #0: 34 个 segment 只覆盖 6 个(`Gloria Dump's` 的 `'s` 卡住)。

三条修复: `MAX_SPAN` 6→12 / 前视窗口重同步(失配时在窗口内往后找落脚点, 原来那条
"跳过标点"是它的特例) / 锚点间空洞按字符比例插值。

两条防线都是被自己写的测试逼出来的:

- **反误锚**: 短 token(`a`/`it`/`to`)满仓都是, 跳着找几乎必然锚错, 而**锚错比不匹配
  更糟**(后面全跟着错位)。`len(tok) < 3` 只允许原地匹配。
- **缩写附着成分要能跳过**: spaCy 把 `wasn't` 切成 `[was, n't]`、`Dump's` 切成
  `[Dump, 's]`, 这些成分**从不单独发音**, 和标点一样可安全跳过。第一版漏了这条, 结果
  `'s` 后面紧跟的短词被挡住 —— 正是 ch18 #0 的形状。

**诚实边界**: 只插值"两个锚点之间"的内部空洞, 头尾空洞照旧上报 —— 尾部缺失通常是
Kokoro 真的没念那个词, 硬填等于伪造时间轴(实测 "Bad."/"Yes"/"Now." 这类单词句就是
0 个 token)。插值**必须单独上报**(`quality.add_notice("align_interpolated")` 进
`noticeCounts`): 插值让覆盖率恒为 100%, 不单独记等于把对齐质量下降藏起来。

真实数据验证(checkpoint 里的真 segment 列表 + 按 Kokoro 习惯合成的 token 流):
六句全部零缺失(ch18 #0 覆盖 6→31、ch7 #24 11→18、ch7 #42 22→41), 且**插值次数全是 0**
—— 重同步 + MAX_SPAN 就已精确对上, 插值是兜底没派上用场。

### 治理: 文件规模门禁换判据(行数表 → 豁免 + 函数长度)

旧做法"每个大文件登记一个最大行数, 只能降不能加"**实测失效了**: 审计当天 10 个文件同时
超出登记值却没有任何人发现。根因不是大家不自觉, 是这条规则对**结构性增长**的文件天然
不成立 —— `registry.rs` 每加一条命令就长、`store_mod.rs` 每加一条迁移就长, 撞线是必然的,
于是每次加代码的人要么手动调大数字、要么无视门禁, 久而久之门禁常年是红的。
**一个没人看的门禁比没有门禁更糟, 它给人"有人管着"的错觉。**

而且文件总行数只是代理指标。真正让代码难读难改的是**单个函数塞了太多事**:
`settings_view.js` 当年的病是一个 `render()` 塞 5 个 tab, `library_view.js` 是三个上百行
的模态挤在一个类里 —— 两次都是函数级问题。

改成两条判据: ① 未登记文件一律 600 行硬上限(拦的是新长胖的文件), 登记进 `exempt` 的
不限行数但**必须写明"为什么拆了更糟"**, 且每次门禁把它们当前行数**打印出来**让增长可见;
② 新增 `fn-size` 门禁 —— 单函数不超过 150 行, **超标函数总数只能降不能加**(抄 clippy
基线那一套, 只有一个数字, 不按文件登记豁免名册)。

配套把 `library_view.js` 从 1192 拆到 732: 三个模态 + 导入导出移到 `views/library/`。
顺带修一处门禁扫不到的裸 hex —— JS 内联样式里的 `#b3261e` 兜底值(`css:no-raw-hex` 只扫
`reader/styles/*.css`)。

效果: `file-size` 从"长期是红的"转为通过, 新增 `fn-size` 通过。


### fix: EPUB 解析质量 —— 三个静默丢内容的 bug(2026-08-16 ~ 08-17)

这一批的共同点是**都不报错**: 书能跑完、界面显示"已就绪", 但产出是残缺的。全部由
"拿 10 本真实书跑一遍再逐项核对"发现, 不是读代码读出来的。

**行内标签把句子切碎, 标签里的词直接消失**(影响面最大)

`_strip_tags` 把**所有**标签一律换成换行, 包括 `<em>/<a>/<span>` 这类**行内**标签 ——
它们出现在句子中间, 不是段落边界。拿 Charlotte's Web 开篇名句复现:

```
输入   '"Where is Papa going with that <em>ax</em>?" said Fern to her mother...'
旧输出 ① '"Where is Papa going with that'
      ② '?" said Fern to her mother as they were setting the table.'
```

一句变两个残句, 且 "ax" 被 `_is_real_sentence` 当碎片过滤掉, 从正文里彻底消失。约
**20% 的段落**含行内标签(Charlotte's Web 30/148, Hatchet 34/159), 下游翻译/讲解/配音/
对齐全都建立在这些残句上。

改成按 HTML 语义区分块级/行内: 行内标签去掉但不断行; 段落内部的源码换行/缩进压成空格
(calibre 那类把一段硬折成多行的 HTML, 光修行内标签仍会被源码换行切碎)。

10 本书前后回归(判据: 有内容丢失则字符数必降)——**非空白字符数 10/10 本全部增加,
无一减少, 合计 +13086**(Wild Robot +5957 / Wonder +2447 / Frindle +1679 / Holes +1392 …)。
章数两处 -1 都不是正文(一个出版社广告页、一个空章)。

同一根因还解决了两件事: Frindle 21 章标题全是 'Nick'(标题被 `<a>` 挤到下一行 → 全部
退回 TOC 兜底标题, 修复后标题去重 1 → 21); 以及 2026-08-16 为 Hatchet 试过又放弃的
"向后吸收下一行"启发式 —— 那个方案是在猜, 实测会误吞正文丢句。

**EPUB 路径未 URL 解码 → 95% 正文静默丢失**

TOC/OPF 里的 href 是 URL 编码的(`Chapter%201.xhtml`), zip 内真实成员名不编码
(`Chapter 1.xhtml`), 路径比对失败 → `_read_member` 静默返回空串 → 整章消失且不报错。
实测 Tuck Everlasting 丢了 25/27 章。归一化时加 `unquote`; `_read_member` 读不到时
记 warning 不再闷声吞。

**封面正则写死了属性顺序**

`<meta name="cover" content="id"/>` 的正则要求 name 出现在 content 之前, 但 XML 属性
顺序是任意的。实测 Winn-Dixie / Holes 写的都是 `<meta content="..." name="cover"/>`,
匹配失败 → 这两本没封面。改成两个顺序都认, 10/10 本都能解析出封面。

**另外两处**: 出版社宣传性尾页(致谢/花絮/书评摘录/预告/讨论指南)漏过滤, 被当正文
跑完整流程; 章节标题回退用"第几个产出的章"冒充真实章节号, 跟相邻真实标题的编号打架
(实测 Wild Robot 目录里 "17. Chapter 17" 后面紧跟 "18. CHAPTER 16"), 改成诚实的
`(Untitled)`。

### feat: 源书统一标准 S1-S6 + 导入时把关(2026-08-17)

以前"导入"只把文件路径登记进库, 完全不碰内容 —— 一本正文丢 95% 的书照样"导入成功",
要等用户点了开始处理、烧掉 parse 阶段才发现。

- `prep/aidulc_prep/core/standard.py`: 6 条判据的**唯一定义**(纯函数无 I/O)。
  S1 打不开 / S2 正文文件读取失败 / S3 章句规模 / S4 句数分布 / S5 章节标题可用性 /
  S6 前后言混入。三处复用同一份: 手动体检脚本、导入把关、备料 parse 拦截。
- `application/book_audit.py` + `cli.py --audit-book` + Rust `book_audit_sources` 命令 +
  前端 `core/import_gate.js`: 不达标的书**不进书库**(它们跑下去必然 parse 失败, 躺在
  库里只会让人以为"导进来了就是好的"); 有警告的照常导入只提示一句; 判不了的
  (非 EPUB / 侧车不可用)一律放行, 体检本身不许挡住用户。
- 阈值**按 10 本真实书标定**, 不是拍脑袋: S4 旧规则在 9/10 本上报警(异常率 0%~14.4%),
  报了等于没报 → 改成"严重异常无条件报, 普通离群占比 >20% 才报"; S5 补"标题去重数/章数"
  维度(Frindle 21 章标题全是 'Nick', 无题 0% 反而判达标)。
- `scripts/audit_sources.py`: 对书库里已登记的源书批量体检出表。

配套修复: 无 h1-h6 的整本书单文件兜底切分(实测 Frindle 整本正文在一个 124KB HTML 里、
零个 h1-h6, 二次切分找不到边界 → 退化成 1 章 675 句, 阅读器无法按章导航; 用
`<p class="ChapterTitle">` 这类 class 命名兜底, 严格限定在"一个 h1-h6 都没有"时启用)。

### feat: 讲解字数可调 (K33) + 讲解截断修复(2026-08-16)

- 实测 Wonder 一书讲解**中位 512 字符**(原文的 10.7 倍), 逐句核对发现约 93% 是开场白/
  复述常识/总结陈词/记忆口诀。学习档案新增 `explain_max_chars`(50-300 可选)和
  `explain_min_sentence_chars`(讲解触发门槛, 短句不值得讲), 提示词里明确禁止那几类
  跑题内容。同书对照: **512 → 59 字符, 超限率 0.11%**; explain 单次耗时也从此稳定在
  1.0-1.5s(耗时基本正比于生成 token 数)。
- 修 explain 阶段的截断即永久失败: deep 策略提示词要求"讲得啰嗦一点没关系", 而
  `max_tokens` 默认 400 → 长讲解在 JSON 右花括号写完前被截断, 且单次调用不重试。
  实测 Wonder 2983/7357 句全部报"讲解 JSON 解析失败"。改成首次 700 tokens、失败用
  1100 重试一次(致命错误不重试)。

### feat: 重跑与任务 UX(2026-08-17)

- 「重跑…」+「重试失败句」两个并排按钮**合并成单一「重新处理…」**, "只补失败句"降级成
  对话框里的默认重跑范围。入口从 failed/partial 扩到 done 和 **paused**(暂停恰恰是最
  需要改设置的时刻)。
- 对话框可**重选学习档案**(此前只能换模型, 改档案得回书库重建译本 = 整本重跑)。
  换档案**不改 book_id** —— 那是"就地改设置重跑", 不是"生成另一本书"。
- 新增 `reader/core/rerun_scope.js`(零 DOM 纯逻辑): 按"改了什么"推导够用的**最小**重跑
  范围 —— 分词变→全部, 翻译引擎变→从翻译, 只改讲解三字段→从讲解, 只改音色/语速→从语音。
  用户手动选过之后不再被联动覆盖。
- 生词本「补全发音」从前端 `for` 循环(无任务/无进度/无取消/切页就断)改成 **Rust 侧
  后台任务**, 在"处理中"页有独立进度行和取消按钮。刻意**不进 jobs 队列**: 那条队列是
  "一次只跑一本书"的严格串行(显存安全), 而补发音走常驻语音守护, 塞进去会排在几小时
  备料后面。计数分三档报(新合成/已有缓存跳过/失败)—— 跳过是幂等命中不是失败。
- 「最近完成」的判据从"完成时间是不是今天"改成**按条数**(默认 20, 可选 10/20/50/全部)。
  旧判据下昨晚 23:59 跑完的书今天 00:01 打开就进历史了。
- 书库卡片"紧凑/大图"改为持久化(原先是纯内存状态, 切页即回退)。

### perf: 书库页封面只读文件头(2026-08-17)

书库列表为了取一个封面文件名, 走的是整份读 + 整份 JSON 解析。实测 bookpack.json 一本
**5-39 MB**(Wild Robot 39.2 MB), 10 本合计约 **154 MB**, 每次打开书库页都来一遍 ——
而 `cover` 是顶层字段, 就在**第 252 字节**。改成只读文件头 64KB 扫描; 原版分支顺带
修掉一处对同一份文本的**两次**完整解析。

### fix: 「补封面」入口从写出来就点不到(2026-08-17)

K12 把这个入口只写进 `library_view` 的 `kind === 'product'` 分支, 而 `main.js` 全项目
只挂了 `new LibraryView(store, 'original')` 一个视图 —— 那个分支在 UI 上根本到不了。
接到「创建译本」旁边的 `⋯` 菜单里; 封面属于译本不属于原书, 所以目标是第一个缺封面的
译本。补 4 条 smoke 断言锁定"点得到", 防止再退化成不可达。

### chore: 成熟度审计 K1-K32 + 文件规模治理(2026-08-13 ~ 08-15)

九个功能域逐域审计(书库/封面、阅读器、生词与词典、摘录笔记、同步、模型中心、备料流程、
设置、多用户), 共记录 30+ 条缺口并按 K 编号逐条落地, 其中值得单独一提的:

- **K3**: 单句 TTS 失败拖垮整本 pack(句子 audio 校验不许 null)
- **K5/K8**: 阅读进度/阅读器设置硬编码 `default` 档案, 多用户共享设备会串数据
- **K14**: `cancel_prep_job` 只杀进程不写库 → 留幽灵任务
- **K21**: 生词本不再跟着阅读档案分区, 独立成个人词典
- **K29/K32**: 生词发音接常驻本地 TTS 守护 + 增量预生成缓存
- **文件规模门禁**: `scripts/check.ps1` 新增 `file-size` 一项(默认上限 600 行, 正当例外
  登记进 `scripts/file_size_baseline.json`, **只能降不能加**)。据此拆分了
  `commands/reader.rs`(1710 行 → 5 个按域文件)、`commands/vocab.rs`、`commands/misc.rs`、
  `settings_view.js` 的巨型 `render()`(1178 行 → 5 个 tab 子模块)等。

### chore: 性能取证(2026-08-16)

给 translate/explain/tts 每次真实模型调用加计时探针(写进 `run.log`), 据此**更正了一个
错误判断**: 原以为"批量化是最大杠杆", 实测 explain:translate 的耗时比(28.6x)与输出长度比
(27x)几乎完全一致 —— 耗时正比于**生成的 token 数**, 不是调用次数。真正的杠杆是把讲解
写短(即 K33), 而不是攒批。分析见 `docs/archive/GOAL_2026-08-16_PERF.md`。

### chore: 跑批观察日志(2026-08-17)

10 本书连跑一夜, 每小时抽查一次, 记录在 `docs/archive/WATCH_2026-08-17.md` +
`scripts/watch_run.py`(只读体检脚本)。这份日志里保留了**两次自我更正**:
用文件 mtime 判断 checkpoint 内容新旧不成立(重跑时 translate 会重写整个文件, 刷新 mtime
但保留旧 explanation), 正确判据是本轮 explain 调用次数 vs 讲解条数; 以及"字数上限=0"
是脚本的显示问题(键缺失时 `.get` 默认 0), 不是配置成 0。

### feat: 书籍主流程重构(按 docs/BOOK_WORKFLOW.md, 2026-08-09)

用户实测反馈的三件事(导入疑似重复 / "开始阅读准备"边界混乱 / 打开大书卡死)驱动了这次
全流程重构。以 `docs/BOOK_WORKFLOW.md` 为基线文档, 阶段 0 先真实 exe 取证(报告见
`docs/archive/FORENSIC_P0.md`), 再按阶段 1-7 逐步落地。

**导入(阶段 2)**
- `batch_import` 后端拆出可测的 `register_import_batch`(不需要 AppHandle): 同一路径同一
  profile 重复导入**只登记一条 source**, 二次进入 `skipped`; 全跳过时不建无意义批次。
  返回 `{batch_id, registered[], skipped[]}` 供前端提示。
- 前端 `core/import_guard.js`(纯逻辑, 可单测): `ListenerSlot` 单一槽位管理拖拽监听
  (重渲染/离开页面不累积, 修复 F34 顺序 bug——原先注册新监听后立刻被 render 里
  `_offDrag()` 杀掉); `ImportDedup` 短窗口去重(单次拖拽/连续点击只触发一次导入)。
- source 卡**不可直接打开阅读**(原书只是来源); 主动作统一为"创建译本"; 文案改为
  "已导入原书, 下一步创建译本"。
- 配套测试: `import_same_path_twice_yields_one_source_and_skips_second`(Rust)、
  `import_guard.test.js`(ListenerSlot 3 条 + ImportDedup 3 条)。

**阅读卡死(阶段 3)**
- 取证(Wolf 21 真实书包 23.88MB): `load_bookpack`/`load_bookpack_chapter` 每次请求都整文件
  读 + 全量 JSON 解析(实测单次 open ≈470ms、每切一章 ≈419ms)。新增
  `infrastructure/bookpack_cache.rs`: 按包目录缓存解析结果, `load_bookpack` 写入、
  `load_bookpack_chapter` 优先取缓存; 删除 edition/source 时失效。
- 阅读器加载态补齐: 书包/章节加载失败显示可读错误 + 重试 + 返回书库(`_showReaderState`),
  后端失败不再落空白页; 音频加载失败经状态条可见。
- 回归测试: `bookpack_path_tests`(真实书包解析 + 缓存复用 + 失效)、
  `reader_state_ui.test.js`(loading/error/retry/back)。

**译本配置(阶段 4)**
- source 卡"创建译本"进入配置面板: 学习档案 / 源语言 / 目标语言 / LLM / TTS, preflight
  失败留在面板显示原因 + 下一步, 不假成功。
- 模型快照从 job_request.json 读入 edition(此前空串导致不同参数塌缩成同一 edition)。
- 相同参数组合覆盖原 edition 且保留稳定 id; 不同参数组合生成多个 edition; 每个 edition
  独占 pack_dir。
- 配套测试: `same_params_overwrites_edition_keeping_stable_id`、
  `different_params_create_multiple_editions`。

**流程/契约细化**
- 迁移 v19: jobs 表新增 `source_id` 列并回填(book_path 精确匹配 books.source_path),
  `batch_start_prep`/`start_prep_job`/`batch_start` 建 job 时显式写 source_id
  (BOOK_WORKFLOW §2.3); `delete_source` 按 source_id 级联清 job, `cleanup_orphans` 认
  source_id 锚。真实 DB 已迁移 v19 且回填正确。
- `add_vocab` 接受可选 context 并持久化(生词本词条卡显示来源句, 设计交付 §04);
  重加不覆盖旧上下文。
- 失败任务详情模态新增"复制日志"动作(设计交付 §03 失败三动作)。

**设计交付(阶段 6, `完整设计交付确认/`)**
- 令牌层: `--rd-grain-*` 纸纹、`--md-sys-motion-*` 动效、`--md-sys-radius-xl` 标废弃;
  app.css `body::before` 纸纹单一实例(深色换暖灰)。
- 导航三层结构(左 我的书·生词本 / 右 导入·处理中(n) / 最右齿轮, 处理中徽章常驻);
  models 路由并入 settings(旧路由保留重定向)。
- 书库状态分段筛选(全部/已就绪/处理中/未处理)带计数; 跟读新增第四个预设「孩子」;
  生词本每日图表只有当天用强调色。
- 新 lint `css:no-blk-texture`(atomic-block 禁 backdrop-filter/background-image)。

**用户视角细化(阶段 7)**
- `docs/archive/UX_REQUIREMENTS.md`: 6 组 30+ 条需求明细; 落地快赢项(库刷新即时化 / prep 用
  edition_id 不再重算 book_id / 模型路径只显示文件名 / done→已就绪徽章)。

**文档**
- 新增 `docs/archive/FORENSIC_P0.md`(阶段 0 取证报告, 更新 F45/F46)、`docs/archive/ACCEPTANCE_P5.md`
  (真实 exe 验收 10 条, 9/10 已实测 + GUI 复核清单)、`docs/archive/UX_REQUIREMENTS.md`。
- README 同步更新(见下)。

**验收(阶段 5)**
- 真实 exe 冷启动多次验证, 抓到并修复 2 个前端 bug: `import_guard.js` 未注册进 index.html、
  `shell_view.js` 重构时误删 nav 根节点。门禁 `scripts/check.ps1` 11 项全绿
  (Rust 150 + 前端 85 + DOM smoke + css lint + contrast)。

---

## v0.1.0-working-3books(2026-08-07 基线)

首次建立版本控制前的实测交付: 3 本书(Number the Stars / Breath / Hitchhiker's Guide)跑通
全流程。建立后逐步补齐:

- **P0-P1**(2026-08-07): 书库路径锚定 exe_dir(合并 library_dir/out_dir 两个不同步概念)、
  书库位置可见可改 + 书包导出/导入为 zip。
- **S1-S3**(2026-08-07): 契约同步可校验(sync_schema.ps1 -Verify)、令牌层地基(颜色清零 +
  字号/间距阶梯)、命令注册表可审计。
- **S2.1**(2026-08-07): commands/jobs.rs 业务编排拆到 application/job_orchestrator.rs。
- **916534b**(2026-08-07): 大书打开卡死修复 —— load_bookpack 只回元信息 + 按需单章 +
  章节渲染分帧(真实 92MB Hitchhiker's 撞见)。
- **R0-R4**(2026-08-08): 阅读链路修复(模块化拆分/渐进渲染/书签/搜索跳转/播放锚点) +
  格式兼容(EPUB2 toc.ncx 回退/PDF) + 插图链路; build.rs 前端 rerun-if-changed。
- **F38/F39 登记**(2026-08-08): EPUB2 toc.ncx 书丢掉绝大部分正文(实测 11953→331 段) +
  处理前体检对此无效。
- **786ca83**(2026-08-08): M6 成熟度(MD3 紫 → 暖纸陶土设计语言 / Profile 系统 / 词典常驻
  服务 / 平台修复) + M7 个性化(6 套调色板 / 摘录标注 / 一键下载引擎 / 主题自定义) +
  S5 三模式阅读器。门禁新增 node smoke + contrast。
