<!-- 由 aidulc-v2.1.4-docs 设计包 (docx) 原样转换, 是 2.1 的权威规范。
     改动规则见 docs/05_IMPLEMENTATION_WBS_V2_1.md; 视觉稿在 design/mockups/。 -->

# Aidulc 2.1 小模型可执行级实施路线图（WBS）与文档维护公约
版本：v2.1.4（2026-12-01 · 终版零漂移 · 18 个原子 WP） 使用说明：本文件将 Aidulc 2.1 全量改造拆分为 4 个 Milestone、18 个原子 Work Package（WP）。小级别模型每次只领取 1 个 WP，严格按顺序执行，严禁跨 WP 自由发挥，发版步骤严格排在最后一个 WP（M4-5）。
## 一、全套 2.1 文档体系地图（7 份规范 + 8 组视觉稿 + 3 份沿用手册）

| 序号 | 文件名 | 定位 | 维护规则 |
|---|---|---|---|
| 01 | 01_ARCH_V2_1_BLUEPRINT.md | 架构总蓝图、2.0 诊断、Schema v43 完整 SQL DDL 与 IndexedDB v3 规则 | 冻结基线；取代 ARCH_V2_JELLYFIN.md |
| 02 | 02_MODULES_IO_AND_API_V2_1.md | 12 模块进口/出口、API 契约、内部执行流水线与必测用例矩阵 | 随 API 加法同步更新 |
| 03 | 03_WORD_LIBRARY_AND_STATS_V2_1.md | 纯词库、点击事件账本、整数排序公式、熟词僻义、生词轻标与语料自测 | 词库逻辑唯一权威来源 |
| 04 | 04_UI_RESPONSIVE_AND_PREP_ENTRY_V2_1.md | 8 层 Z-Index、OverlayManager、4 档断点、三模式与 iOS 听书、备料入口 | 响应式与备料接入权威来源 |
| 05 | 05_IMPLEMENTATION_WBS_V2_1.md | 本文档：18 个原子 WP 实施路线图与文档维护公约 | 随 WP 完成逐项勾选 |
| 06 | 06_FRONTEND_UI_DESIGN_SPEC_V2_1.md | 全套前端界面设计档（暖纸陶土 / 深色 / 五色系 / 儿童 / 三模式 / 8 组视觉稿对照） | 前端像素与色彩唯一权威 |
| 07 | 07_ARCH_AND_UX_REVIEW_V2_1.md | Google 工程标准设计与 CR-01～CR-26、LRR 审查报告 | 质量签字与 CR 门禁清单 |
| 沿用 | V2_EXECUTION_LOG.md / DEPLOY_13.md / CLAUDE.md | 追加式执行日志 / 13 部署回滚手册 / 仓库单写者规约 | 同步 v43 新表与 2.1 验收记录 |

归档指令：开工前将旧版 ARCH_V2_JELLYFIN.md、V2_MODULE_PLANS.md、V2_EVOLUTION_PLAN.md 移入 docs/archive/v2.0/。
## 二、小模型通用执行守则（所有 WP 必须遵守）
严禁新增任何「歌单 / playlist」表、接口或界面；词库只有筛选与排序。
严禁绕过单写者 Repo 直接写 SQL；每张表只能由 01 号文档指定的唯一 Repo 写入。
色彩唯一权威：严禁从早期视觉稿 UI-01～UI-04 吸取旧靛蓝 #2B59C3；所有颜色必须引用 06 号文档第 1 节的 clay 陶土 默认色及五色系/深色 CSS Tokens。
样式性能与层级门禁：除 tokens.css 外严禁出现裸数字 z-index；严禁在 .blk 及其子元素上写 backdrop-filter 与 background-image；严禁裸调 document.body.appendChild 挂浮层。
安全红线：aidulc-prep:// URL 严禁携带明文 Ingest Key；严禁调高任何质量门禁基线（单文件 <= 600 行、单函数 <= 150 行）。
## 三、分阶段原子 Work Package 清单（4 Milestone · 18 个 WP，严格按序执行）
### Milestone 1：Schema v43 与契约底座（3 个 WP，后端先行，零前端破坏）
#### WP M1-1 · 冻结 2.1 JSON Schema 契约
必读参考：02 号文档 M3 / M4 / M6 节。
精确文件：新建 contracts/api_v2_words.schema.json、contracts/api_v2_prep_hub.schema.json；修改 contracts/api_v2_sync.schema.json（新增 word_events、events_since 与 reading_sessions.mode）。
禁止事项：不写业务代码；不破坏已有 api_v1 / api_v2_sync 兼容字段。
验收命令：node scripts\check_contracts.mjs && .\scripts\sync_schema.ps1 -Verify
#### WP M1-2 · SQLite v43 迁移与 2 个新 Repo
必读参考：01 号文档第三节（完整 SQL DDL 直接照抄）。
精确文件：修改 src-tauri/src/store/store_mod.rs（新增 migrate_v43）、store/vocab_repo.rs（支持 4 个汇总列与原子递增）、store/reading_sessions_repo.rs（支持 mode 列）；新建 2 个 Repo：store/word_events_repo.rs、store/prep_ops_repo.rs（同时管理 prep_nodes 与 ingest_logs）；更新 CLAUDE.md 单写者表。
禁止事项：不得删改 v41/v42 历史迁移；migrate_v43 必须幂等可重放。
验收命令：cargo test --release -p aidulc store:: -- --test-threads=1
#### WP M1-3 · 同步引擎扩展 word_events（含 30 天窗口、幂等与 Lemma 归一化）
必读参考：02 号文档 M4 & 5.3 节、01 号文档 3.4 节。
精确文件：修改 src-tauri/src/application/sync_v2_service.rs、server/v1_sync.rs、reader/services/sync_engine.js、reader/core/sync_outbox_core.js、reader/services/offline_store.js（IndexedDB v2 -> v3 无损升级，严禁清空离线书包）。
核心要求：POST /api/v1/sync 对 word_events 先做 Lemma 归一化再 INSERT OR IGNORE，仅 rows_affected == 1 时递增 vocab 计数；GET /api/v1/sync 仅拉最近 30 天 word_events。
禁止事项：同 event_id 重放不得双计；IndexedDB v3 升级不得清空已下载离线书包。
验收命令：cargo test --no-default-features --features server --lib -- --test-threads=1 server:: && cd reader && npx vitest run sync_
### Milestone 2：纯词库、点击排序统计与语料自测闭环（5 个 WP，无歌单）
#### WP M2-1 · 词库排序与统计后端服务 + API
必读参考：02 号文档 M3 & 5.1 节、03 号文档第二～四节。
精确文件：新建 src-tauri/src/application/word_library_service.rs、application/word_stats_service.rs、server/v1_words.rs；修改 server/mod.rs。
核心要求：严格实现纯整数 priority_score 公式与 4 级 Tie-Breaker；实现 GET/POST/PATCH/DELETE /api/v1/words、POST /api/v1/word-events（含 3 次 nudge_promote）、GET /api/v1/word-stats/overview（含 study_time_today_ms 与 streak_days）、GET /api/v1/words/export.csv。
禁止事项：严禁信任请求体 userId；严禁实现任何 playlist 端点。
验收命令：cargo test --no-default-features --features server --lib -- --test-threads=1 server::
#### WP M2-2 · 阅读器点词采集器与 3 次晋升提示
必读参考：03 号文档第三节、06 号文档页面 3。
精确文件：新建 reader/core/word_event_tracker.js（10s 防抖 + UUIDv7）；修改 reader/components/dictionary_panel.js、reader/views/reader_view.js。
核心要求：点词查释义/发音自动记 word_events（含 surface_form 与 context_sentence）入 Outbox；收到 nudge_promote 在查词 Sheet 顶部展示暖琥珀一键入库提示。
验收命令：cd reader && npx vitest run word_event_tracker
#### WP M2-3 · 前端纯词库排序核心与 #/words 主页面
必读参考：03 号文档、06 号文档页面 4 & UI-02 / UI-07。
精确文件：新建 reader/core/word_sort_core.js、reader/views/words/words_hub_view.js、word_stats_bar.js、word_detail_drawer.js；修改 reader/main.js（新路由 #/books、#/words 及旧路由静默重定向）。
核心要求：4 联 KPI 卡、当前在读书高亮条、4 排序/4 筛选、按日分组头、词头衬线体 + 暖琥珀点击徽标、近 7 天柱状图仅当天用 --accent-primary。
禁止事项：严禁出现任何「歌单」UI。
验收命令：cd reader && npx vitest run word_sort_core && node tests\_smoke_views.mjs
#### WP M2-4 · 全屏背词执行器（翻卡自测 + 听词连播）
必读参考：03 号文档第五节、06 号文档页面 4 & UI-03。
精确文件：新建 reader/views/words/word_runner_view.js；复用 reader/core/srs_state.js、reader/core/sleep_timer.js。
核心要求：直接消费 #/words 当前排序数组；支持翻卡自测（点卡/Space 翻面 + 4 档大按钮）与听词连播（TTS + 停顿 + MediaSession + 睡眠定时）。
验收命令：cd reader && npx vitest run && node tests\_smoke_views.mjs && node tests\_smoke_no_silent.mjs
#### WP M2-5 · 熟词僻义多语境回溯、阅读器生词轻标与语料遮盖自测
必读参考：02 第四节、03 第六节、06 视觉稿 UI-06。
精确文件：修改 store/word_events_repo.rs（list_occurrences）、server/v1_words.rs（GET /api/v1/words/:lang/:lemma/occurrences）；新增 reader/core/vocab_highlighter.js（本地 IndexedDB O(1) 四通道词态匹配）、reader/views/words/notes_quiz_view.js（语料·金句·语法 4 分类 + 遮盖回译自测）。
禁止事项：生词轻标严禁发网络请求；删书严禁删 word_events 或 highlights。
验收命令：cargo test --no-default-features --features server --lib -- --test-threads=1 server:: && cd reader && npx vitest run vocab_highlighter
### Milestone 3：原生特色主题、窄屏/iPad/iPhone 防错层与阅读器三模式（5 个 WP）
#### WP M3-1 · 原生暖纸陶土 + 五色系 + 深色零阴影 + 儿童模式 Tokens 与性能门禁
必读参考：06 号文档第一节、UI-07 / UI-08。
精确文件：更新 reader/styles/tokens.css（完整写入 clay / sage / ocean / rose / slate 五色系、深色 9 明度点差零阴影、.mode-night-listen OLED 纯黑、:root[data-kid="1"]、纸纹变量、三档 motion、8 层 --z-*）；更新 reader/styles/app.css（body::before 唯一纸纹层）；新建 reader/core/theme_store.js；更新 reader/views/me_view.js（外观与主题设置区）；更新 scripts/check.ps1（新增 2 条静态门禁：零裸 z-index + .blk 禁写 backdrop-filter/background-image）。
禁止事项：严禁使用旧靛蓝 #2B59C3；严禁把纸纹加在 .blk 或卡片上。
验收命令：.\scripts\check.ps1
#### WP M3-2 · OverlayManager 互斥管理器与路由清场
必读参考：04 号文档 1.2 节、06 号文档第二节。
精确文件：新建 reader/core/overlay_manager.js；修改 reader/index.html（#overlay-root、#toast-root）、reader/main.js、reader/components/modal.js 及所有抽屉/Popover 组件。
验收命令：cd reader && npx vitest run overlay_manager && node tests\_smoke_views.mjs
#### WP M3-3 · 4 档断点壳层重构（补齐 iPad 768–1023px）与 viewport_guard + 存储配额拦截
必读参考：04 号文档第二节、06 号文档第二、三节。
精确文件：新建 reader/core/viewport_guard.js、reader/styles/tablet.css；更新 reader/styles/app.css、mobile.css、reader.css、reader/views/shell_view.js、reader/services/offline_store.js（下载前 navigator.storage.estimate() < 200MB 拦截）。
禁止事项：严禁用 overflow-x: hidden 掩盖横向溢出。
验收命令：node scripts\p3_mobile_acceptance.mjs（覆盖 390×844、844×390、768×1024、1024×768，横向溢出 0、<44px 目标 0、浮层残留 0）。
#### WP M3-4 · 阅读器显式三模式（精读 / 逐句跟读 / 夜间息屏听书）与 iOS 锁屏防挂起
必读参考：04 第四节、06 视觉稿 UI-05、02 5.3 节（无音频短文 TTS 自动降级）。
精确文件：修改 reader/views/reader_view.js、reader/views/reader/player.js、reader/core/sleep_timer.js、reader/styles/reader.css；新建 reader/views/reader/shadow_deck.js（4 预设胶囊 听懂 / 跟读 / 复述 / 孩子 + A-B 循环 + 微调 + 纯前端本机录音对比）、reader/views/reader/night_listen_view.js（纯黑 #0D0D0C + 80% 下一章 Blob 预载 + 三事件睡眠定时 + 跨设备续听 3 秒撤销 Toast + 无音频自动降级 Web Speech TTS）。
禁止事项：睡眠定时严禁仅依赖 setTimeout；本机跟读录音严禁上传服务器。
验收命令：cd reader && npx vitest run sleep_timer continuous_playback && node scripts\p3_mobile_acceptance.mjs
#### WP M3-5 · iPhone / iPad Safari 真机专项签字
必读参考：04 号文档第二节、06 号文档第四节。
精确文件：归档真机截图与核验表至 docs/measurements/v2.1-responsive/DEVICE_SIGNOFF.md。
验收标准：真实 iPhone 与 iPad Safari 验证地址栏伸缩、软键盘避让、安全区、五色系/深色/夜间听书无错层全通过。
### Milestone 4：备料中心（Prep Hub）、随手精读短文与 13 实机发版（5 个 WP）
#### WP M4-1 · 备料心跳、入库流水与概览后端 API
必读参考：02 号文档 M6 节、04 号文档第三节。
精确文件：新建 src-tauri/src/server/v1_prep_hub.rs；修改 server/v1_books.rs、server/media.rs（推书/上传成败均写 ingest_logs）、server/mod.rs。
验收命令：cargo test --no-default-features --features server --lib -- --test-threads=1 server::
#### WP M4-2 · Web 管理中枢「备料中心」页面与书库直达入口
必读参考：04 号文档第三节、06 号文档页面 6 & UI-04。
精确文件：新建 reader/views/dashboard/prep_hub_mgr.js；修改 reader/views/dashboard/dashboard_view.js、reader/views/bookshelf_view.js（仅 admin 显示「+ 备料/入库」）。
验收命令：cd reader && node tests\_smoke_views.mjs && node tests\_smoke_no_silent.mjs
#### WP M4-3 · Windows Prep Studio 注册 aidulc-prep:// 与心跳上报
必读参考：02 号文档 P1 节、04 号文档 3.3 节。
精确文件：修改 src-tauri/tauri.conf.json、src-tauri/src/main.rs、Windows 协议注册脚本、reader/views/prep/*。
禁止事项：严禁从 URL Query 中传输或读取明文 Ingest Key。
验收命令：cargo test --release -p aidulc -- --test-threads=1 + Windows 本机协议拉起实测。
#### WP M4-4 · 随手精读（短文快速入库）与分模式时长统计
必读参考：01 3.4 节、02 第四节 & 5.3 节、04 第四节。
精确文件：修改 server/v1_prep_hub.rs（新增 POST /api/v1/admin/articles/quick-import）、reader/views/dashboard/prep_hub_mgr.js（新增「随手精读粘贴短文」卡片）。
禁止事项：短文必须复用标准单章 bookpack 与现有阅读器，严禁另建第二套文章阅读页；本接口保持 admin-only。
验收命令：cargo test --no-default-features --features server --lib -- --test-threads=1 server::
#### WP M4-5 · Colab 对齐、全量门禁与 13 服务器最终发版（收官 WP）
必读参考：DEPLOY_13.md、V2_EXECUTION_LOG.md。
精确文件：更新 colab/aidulc_prep_colab.ipynb、docs/DEPLOY_13.md、V2_EXECUTION_LOG.md。
发版步骤：13 停容器备份 data.db+wal+shm → docker tag aidulc:local aidulc:pre-v2.1 → 构建启动新镜像 → 验证 /api/health 返回 schema_version: 43 → 全端（Desktop / iPad / iPhone / Android）验收签字。
验收命令：.\scripts\check.ps1 全绿 + 13 容器健康检查通过。
