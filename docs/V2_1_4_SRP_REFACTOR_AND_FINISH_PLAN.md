# Aidulc v2.1.4 进度审计、SRP 重构与收口执行计划（交付 Hydrogen）

> **编制日期**：2026-12-01  
> **适用范围**：`F:\my_ai\aidulc`（对应设计规范 `docs/00_V2_1_README.md` ~ `docs/07_ARCH_AND_UX_REVIEW_V2_1.md`，源自 `aidulc-v2.1.4-docs-20261201T070948Z-1-001`）  
> **执行对象**：Hydrogen  
> **核心策略**：**先封存基线 → 拆解贴线/巨型文件（落实单一职责原则 SRP） → 补齐 2.1.4 剩余功能缺口 → 全量门禁验收 → 交还用户部署 13 与真机签字**。

---

## 一、v2.1.4 执行进度全景审计（实测交叉核对）

依据 `docs/05_IMPLEMENTATION_WBS_V2_1.md`（18 个原子 WP）与 `docs/V2_1_IMPLEMENTATION_STATUS.md` 对源码逐项核实，当前真实进度如下：

| 阶段 | 总数 | 完全落地 | 存在隐性缺口 / 部分落地 | 未实施 | 关键事实 |
|---|---:|---:|---:|---:|---|
| Milestone 1（契约 / v43 / 同步） | 3 | 2 (M1-1, M1-2) | 1 (M1-3) | 0 | `word_events` 双轨并存（`word_event_sink.js` 写 localStorage，`sync_engine.enqueueWordEvent` 无调用方）；缺“离线攒事件→联网回传”真实服务端 E2E |
| Milestone 2（纯词库 / 背词 / 轻标） | 5 | 3 (M2-1, M2-2, M2-5) | 2 (M2-3, M2-4) | 0 | M2-3：`word_sort_core.js` 未接离线主列表，旧 `#/vocab` 入口未收敛；M2-4：翻卡评分仅写 `srs_stage`，未算 `next_review` |
| Milestone 3（主题 / 浮层 / 响应式 / 三模式） | 5 | 2 (M3-1, M3-3) | 2 (M3-2, **M3-4**) | 1 (M3-5) | **实测发现 M3-4 隐性缺口**：WBS 要求新建 `reader/views/reader/shadow_deck.js`（4 预设胶囊：听懂/跟读/复述/孩子 + A-B 循环 + 微调 + 纯前端本机录音对比），目前目录无此文件，仍用旧版 3 预设 `follow_bar.js`；M3-2 遗漏 `chapter_menu`/`play_menu`/模型子面板；M3-5 真机签字待部署 |
| Milestone 4（备料中心 / 短文 / 发版） | 5 | 2 (M4-1, M4-2) | 3 (M4-3, M4-4, M4-5) | 0 | M4-3 缺浏览器点击拉起 `aidulc-prep://` 实测；M4-4 `auto_translate` 明确暂缓；M4-5 13 服务器仍为 `v42`，未部署 `v43` |
| **合计** | **18** | **9** | **8** | **1** | **高危现状**：工作区积压 **100+ 未提交/未跟踪文件**，从 2.0 收尾到整个 2.1.4 均未分批 commit，缺乏安全回滚点 |

---

## 二、根因诊断：为何执行进度慢、频繁报错？

通过全仓代码行数扫描与 `node scripts/fn_size_check.mjs` 实测（共扫 2704 个函数，13 个超 150 行踩满基线），定位出三大直接病因：

### 1. A 类：贴着 600 行硬上限的高频热区（一改就撞 `file-size` 门禁报错）

`scripts/check.ps1` 对未豁免文件强制执行 `defaultMaxFileLines = 600` 硬上限。以下 2.1.4 核心文件已几乎零余量：

| 文件路径 | 门禁口径行数 / 物理总行 | 距 600 红线余量 | 违规混杂的职责 |
|---|---:|---:|---|
| `reader/views/reader/highlights.js` | 600 / 644 | **0 行** | 摘录存储操作 + 划词弹窗表单 + 侧边栏列表渲染 + 标签管理 |
| `src-tauri/src/server/v1_books.rs` | 596 / 640 | **4 行** | HTTP 路由鉴权 + 流式写临时文件 + 推书入库/覆盖替换业务逻辑 + 删书 |
| `src-tauri/src/application/sync_v2_service.rs` | 595 / 675 | **5 行** | Pull/Push 编排 + 多实体 LWW 合并 + 批处理报告 + **~260 行内联单测** |
| `reader/styles/words.css` | 590 / 603 | **10 行** | 词库主页 + 统计条 + 词条抽屉 + 全屏背词器 + 语料自测样式全混一体 |
| `reader/components/dictionary_panel.js` | 588 / 623 | **12 行** | 查词请求 + 发音/埋点 + 晋升提示 + **`_render()` 单函数 232 行** |
| `src-tauri/src/application/word_library_service.rs` | 580 / 631 | **20 行** | 纯整数排序/筛选公式 + 列表组装 + 增改写库 + **~150 行内联单测** |
| `src-tauri/src/store/word_events_repo.rs` | 554 / 609 | **46 行** | SQL 读写 + 词形规则表 + 内联单测（贴线预警） |

### 2. B 类：豁免区“上帝文件”与超大函数（严重违反 SRP，改一处动全身）

这些文件虽在 `scripts/file_size_baseline.json` 的 `exempt` 名单中不被 `file-size` 拦停，但因职责极度耦合，导致 AI 每次修改都需加载海量无关上下文、极易引发回归和函数长度超标（`functionOverBaseline = 13` 已满格）：

| 文件路径 | 非空行 / 总行 | 超标函数（>150 行） | 2.1.4 痛点说明 |
|---|---:|---|---|
| `reader/views/reader_view.js` | **1640 / 1853** | `render()` **251 行** | **头号痛点**：同时承载阅读器布局、音频播放控制、TTS 降级、三模式切换、跟读、夜间听书、查词埋点、快捷键分发、统计弹窗、跨设备续听 Toast、进度持久化等 10+ 职责 |
| `src-tauri/src/store/store_mod.rs` | **2610 / 2819** | `migrate()` **1287 行** | v1~v43 所有迁移 DDL 全塞在单个 1287 行函数里，阅读和加迁移极易出错 |
| `reader/components/atomic_block.js` | 358 / 380 | `create()` **369 行** | 几乎整个文件是一个巨型函数，生词轻标/译文/操作条全揉在一起 |
| `reader/views/shell_view.js` | 406 / 435 | `render()` **243 行** | 四档导航（Bottom Tab / 56px Rail / 72px Rail / 220px Sidebar）全堆在一个 `render()` 中 |
| `reader/views/reader/player.js` | 427 / 488 | `loadChapter()` **155 行** | 章节音频加载、缓存与事件绑定过长 |
| `reader/styles/reader.css` | **1142 / 1179** | — | 阅读器基础排版、跟读、夜间听书、浮层、响应式全混在一起 |

> 注：`job_orchestrator.rs`（1599 行）、`models_view.js`（1264 行）、`data_migration.rs`（1251 行）、`library_view.js`（775 行）属于非 2.1.4 热区历史大文件，**本轮不碰**，避免扩大回归面（见第五节范围控制）。

### 3. C 类：高频环境与工程踩坑

1. **PowerShell 5.1 编码破坏**：用 `Get-Content`/`Set-Content` 改 UTF-8 源码会吞 CR 并破坏中文注释，导致诡异编译错误（必须用编辑工具或 Python `encoding='utf-8'`）。
2. **Rust 测试并行假失败**：必须加 `-- --test-threads=1`。
3. **挪动命令漏改注册表**：移动 `commands/*.rs` 必须同步更新 `src-tauri/src/ipc/registry.rs` 的 `CommandInfo.path`。
4. **单写者与事务约束**：禁止跨 repo 事务；`vocab` 汇总必须保持 `recount_counters` 重算，不得改回 `+1`。

---

## 三、Hydrogen 执行铁律（每步必守）

1. **严格按序推进**：`Phase 0 → Phase 1 → Phase 2 → Phase 3`，**绝不跳过 Phase 0 封存基线，绝不在拆分完成前继续往贴线文件里堆新功能**。
2. **SRP 硬指标**：
   - 新建或拆分后的每个文件：**≤ 350 非空行**（距 600 上限留 ≥250 行余量）。
   - 新建或重构后的每个函数：**≤ 80 行**（绝对不超 150 行）。
   - **禁止**往 `scripts/file_size_baseline.json` 的 `exempt` 新增条目；Phase 2 结束必须下调 `functionOverBaseline`（目标从 `13` 降至 `≤ 7`）。
3. **原子提交纪律**：
   - 每完成一个 `H-xx` 任务，跑完本任务验收命令变绿后立即提交。
   - **严禁 `git add -A` 或 `git add .`**，只按精确文件路径 `git add <path>` 提交；Commit message 写明任务编号与实测数据（如行数前后对比、测试通过数）。
4. **产品红线不变**：
   - 严禁出现 playlist / 歌单；严禁裸 `#hex`、裸 `z-index`、`.blk` 上写 `backdrop-filter/background-image`；严禁 `aidulc-prep://` 传明文 Ingest Key。
   - 严禁擅自部署 13 服务器（留给用户执行）。

---

## 四、分阶段原子执行计划（H-01 ~ H-14）

### Phase 0：安全基线封存（建立可回滚锚点）

#### `H-01` · 验证当前基线并分批提交积压的 2.1.4 改动
- **目标**：清空工作区 100+ 未提交文件的巨型风险敞口，为后续重构提供干净的 `git diff` 与回滚点。
- **操作步骤**：
  1. 先跑 `.\scripts\check.ps1`，确认 24 项门禁全绿（若有红项，先单独修复再继续）。
  2. 按逻辑域分 3~4 个 commit 精确 `git add <path>` 提交（**不要把 `aidulc-v2.1.4-docs-20261201T070948Z-1-001.zip` 和解压目录提进仓库**，可保留未跟踪或确认是否忽略）：
     - Commit 1：2.1.4 权威文档、视觉稿与契约（`docs/`、`design/`、`contracts/`、`CLAUDE.md`、`memory/v2_1.md`、`scripts/install_v21_docs.py`）
     - Commit 2：后端 schema v43、词库服务、同步扩展、备料中心与短文导入（`src-tauri/`）
     - Commit 3：前端主题令牌、OverlayManager、纯词库、阅读器三模式与响应式验收产物（`reader/`、`scripts/`、`colab/`、`docs/measurements/`）
- **验收命令**：`git status -s` 除临时文档包外完全干净；`.\scripts\check.ps1` 全绿。

---

### Phase 1：贴线高频热区拆解（根治 600 行门禁频繁报错）

#### `H-02` · 拆解 `src-tauri/src/application/sync_v2_service.rs`（595 → ≤ 300 行）
- **目标**：把内联单测和批处理/合并逻辑按职责拆入子模块（沿用已存在的 `sync_v2_service/word_events.rs` 目录结构）。
- **拆分方案**：
  - `sync_v2_service/mod.rs`（或保留 `sync_v2_service.rs` 入口）：对外 `pull` / `pull_page` / `push` 编排（≤ 250 行）。
  - `sync_v2_service/merge.rs`：单实体合并逻辑（`merge_vocab`、`merge_highlight`、`record_reading_session`、`push_reading`、`push_*_deletes`）与 `BatchReport`。
  - `sync_v2_service/tests.rs`：原文件 406 行之后的全部 `#[cfg(test)]` 测试。
- **禁止事项**：不改任何对外函数签名与 JSON 返回字段；不破坏 30 天窗口与幂等逻辑。
- **验收命令**：`cargo test --no-default-features --features server --lib -- --test-threads=1 sync_v2_service` + `.\scripts\check.ps1` 中 `file-size` 通过。

#### `H-03` · 拆解 `src-tauri/src/application/word_library_service.rs`（580 → ≤ 280 行）
- **目标**：纯排序公式、数据写操作、单元测试三者解耦。
- **拆分方案**（改为目录模块 `src-tauri/src/application/word_library_service/`）：
  - `mod.rs`：对外查询入口 `list_words`、`all_items`、`build_item`、结构体定义。
  - `scoring.rs`：纯函数 `priority_score`、`is_due`、`is_stubborn`、`sort_items`、`filter_items`（无 DB 依赖）。
  - `mutations.rs`：`add_word`、`update_word` 写路径。
  - `tests.rs`：原内联单测（含 golden fixture 对拍测试）。
- **禁止事项**：不得改动整数排序公式与 4 级 tie-breaker；golden fixture 测试必须继续通过。
- **验收命令**：`cargo test --no-default-features --features server --lib -- --test-threads=1 word_library_service`。

#### `H-04` · 拆解 `src-tauri/src/server/v1_books.rs`（596 → ≤ 250 行）
- **目标**：HTTP 路由层与推书入库业务彻底分离。
- **拆分方案**：
  - 新建 `src-tauri/src/application/book_push_service.rs`：承接 `PushMeta`、`write_body_to_tmp` 外的核心推书入库逻辑（`apply_push`、`replace_existing_push`、`apply_new_push`、`dir_size`、`bookpack_profile`）。
  - `src-tauri/src/server/v1_books.rs`：仅保留 HTTP Handler（`get_book`、`put_book`、`list_books`、`manifest`、`delete_book`）、鉴权/Header 解析与响应封装。
- **禁止事项**：保持推书成败均写 `ingest_logs`（CR-08）的行为不变；不改变任何 HTTP 状态码与错误码。
- **验收命令**：`cargo test --no-default-features --features server --lib -- --test-threads=1 server::`。

#### `H-05` · 拆解 `reader/views/reader/highlights.js`（600 → ≤ 320 行）与 `reader/components/dictionary_panel.js`（588 → ≤ 340 行）
- **目标**：解除前端两个最容易爆线的组件，并把 `dictionary_panel._render()` 从 232 行压到 ≤ 90 行。
- **拆分方案**：
  - `highlights.js`：将划句浮层/编辑弹窗抽为 `reader/views/reader/highlight_popover.js`（≤ 280 行），`highlights.js` 仅负责摘录列表面板、数据同步与对外协调（记得在 `reader/index.html` 按序引入新脚本，并保证浮层仍走 `OverlayManager`）。
  - `dictionary_panel.js`：将 `_render()` 232 行拆分为 4 个独立方法（`_renderHeader`、`_renderPromoteBanner`、`_renderDefinitions`、`_renderContextExamples`），将发音与点击埋点逻辑抽入轻量的 `_speakAndTrack` 辅助模块或方法，必要时把纯模板渲染抽为 `reader/components/dictionary_card_render.js`。
- **验收命令**：`cd reader && npx vitest run && node tests/_smoke_views.mjs` + `node scripts/fn_size_check.mjs`（超标数减 1）。

#### `H-06` · 拆解 CSS 巨无霸：`reader/styles/words.css`（590 行）与 `reader/styles/reader.css`（1142 行）
- **目标**：按页面/功能域分片 CSS，减少样式冲突与排查成本。
- **拆分方案**：
  - `words.css` → 保留 `words.css`（词库主页 + 统计条 + 词条抽屉，≤ 320 行），拆出 `words_runner.css`（全屏背词器 + 语料遮盖自测，≤ 280 行）。
  - `reader.css` → 拆出 `reader_overlays.css`（摘录/书签/目录/设置浮层）与 `reader_follow.css`（跟读条与后续 ShadowDeck 样式），主 `reader.css` 降至 ≤ 550 行。
  - 同步更新 `reader/index.html` 的 `<link>` 引入顺序。
- **验收命令**：`.\scripts\check.ps1`（确认 `css:no-raw-hex`、`css:no-raw-z-index`、虚线门禁全绿）+ `node scripts/p3_mobile_acceptance.mjs`（0 溢出）。

---

### Phase 2：阅读器与核心巨兽 SRP 重构（降维提速，压低 `fn-size` 基线）

#### `H-07` · 拆解头号巨兽 `reader/views/reader_view.js`（1640 → ≤ 550 行，`render()` 251 → ≤ 90 行）
- **目标**：让 `reader_view.js` 退化为纯粹的“阅读器顶层编排器”，把 2.1.4 高频改动的子能力全部独立成单一职责模块（放在 `reader/views/reader/` 并在 `reader/index.html` 引入）：
  1. `reader/views/reader/reader_tts.js`（≤ 120 行）：无音频短文 Web Speech API 朗读状态机（原 `_toggleTts` 及边界高亮逻辑）。
  2. `reader/views/reader/reader_shortcuts.js`（≤ 120 行）：全局键盘事件分发（原 `_handleKeydown` / `_onSpace` / `_onEnter` / `_onEscape`）。
  3. `reader/views/reader/reader_stats_popover.js`（≤ 150 行）：阅读统计弹窗与今日时长加载（原 `_showReadingStats` / `_loadTodayStats`）。
  4. `reader/views/reader/reader_progress.js`（≤ 200 行）：章节进度恢复、跨设备续听 3 秒撤销 Toast、滚动锚点与防抖保存（原 `_restoreState` / `_localSeenPosition` / `_maybeRemoteResumeNotice` / `_scheduleSave` / `_saveProgress`）。
  5. 拆分 `reader_view.js::render()`（251 行）为 `_renderTopBar()`、`_renderMainStage()`、`_bindSubComponents()` 三个清晰子方法。
- **禁止事项**：不破坏三模式切换、跟读埋点、夜间听书、快捷键、跨设备续听 Toast 及 `cleanup()` 资源释放。
- **验收命令**：`cd reader && npx vitest run && node tests/_smoke_views.mjs && node tests/_smoke_no_silent.mjs` + `node scripts/p3_mobile_acceptance.mjs`。

#### `H-08` · 拆解两大单函数巨兽：`atomic_block.js`（`create` 369 行）与 `shell_view.js`（`render` 243 行）
- **目标**：消灭前端最严重的两个单函数膨胀点。
- **拆分方案**：
  - `reader/components/atomic_block.js`：将 369 行的 `create()` 拆为 `_renderTokensWithVocabHint()`（生词轻标与词元点击）、`_renderTranslationBlock()`、`_renderBlockActions()`、`_bindBlockInteractions()`，每个函数 ≤ 80 行。
  - `reader/views/shell_view.js`：将 243 行的 `render()` 拆为 `_renderNavItems()`、`_renderDesktopSidebar()`、`_renderTabletRail()`、`_renderMobileTabBar()`、`_renderUserSlot()`。
- **验收命令**：`cd reader && npx vitest run && node tests/_smoke_views.mjs` + `node scripts/p3_mobile_acceptance.mjs`（8 档视口全绿）+ `node scripts/fn_size_check.mjs`（超标数再减 2）。

#### `H-09` · 拆解 `src-tauri/src/store/store_mod.rs` 的 1287 行 `migrate()` 函数
- **目标**：保持 schema 迁移的顺序可审计性，同时消除 1287 行的巨型单函数，大幅降低后续加 `v44+` 迁移的出错率。
- **拆分方案**：
  - 新建目录 `src-tauri/src/store/migrations/`：
    - `mod.rs`：按版本号顺序调用各段迁移函数（一目了然的目录表，≤ 100 行）。
    - `v01_v20.rs`、`v21_v39.rs`、`v40_v43.rs`：各段纯 DDL/回填函数（按原代码无损搬迁，**严禁改动任何历史 SQL 语义**）。
  - `store_mod.rs` 仅保留连接初始化、PRAGMA、事务封装与调用 `migrations::run_all(&conn)`。
- **验收命令**：`cargo test --release -p aidulc store:: -- --test-threads=1`（确保所有历史迁移与 v43 幂等重放测试 100% 通过）。

#### `H-10` · 固化重构红利：下调 `functionOverBaseline`
- **目标**：防止函数再次反弹膨胀。
- **操作**：跑 `node scripts/fn_size_check.mjs` 获取最新超标函数数（经 H-05/H-07/H-08/H-09 预计从 `13` 降至 `≤ 8`），同步将 `scripts/file_size_baseline.json` 的 `functionOverBaseline` 下调为实测值。
- **验收命令**：`.\scripts\check.ps1` 全绿。

---

### Phase 3：补齐 v2.1.4 剩余功能缺口（轻量、高命中收口）

#### `H-11` · 补齐 M3-4 隐性缺口：实现 `shadow_deck.js`（4 预设 + A-B 循环 + 本机录音对比）
- **依据**：`docs/05_IMPLEMENTATION_WBS_V2_1.md` WP M3-4 & `docs/04_UI_RESPONSIVE_AND_PREP_ENTRY_V2_1.md` 第 4 节 & `design/mockups/UI-05`。
- **方案**：
  - 新建 `reader/views/reader/shadow_deck.js`（≤ 300 行）与纯逻辑模块 `reader/core/ab_loop.js`（≤ 100 行，配 Vitest 单测）：
    - 4 预设胶囊：**听懂 / 跟读 / 复述 / 孩子**（同步补齐 `follow_presets.js` 中的第 4 预设“孩子”）。
    - **A-B 区间循环**与参数微调（重复次数/留白/语速）。
    - **纯前端本机录音对比**：基于浏览器 `MediaRecorder` 录制当前句跟读音频，仅存内存 `Blob URL` 供原声/自录交替回放；切句或退出时必须 `URL.revokeObjectURL` 并释放麦克风音轨（**严禁上传服务器**，无麦克风权限时优雅降级提示）。
  - 在 `reader_view.js` 的跟读模式挂载 `ShadowDeck`（取代或升级原 `FollowBar`）。
- **验收命令**：`cd reader && npx vitest run` + `node scripts/p3_mobile_acceptance.mjs`。

#### `H-12` · 收口 M3-2：剩余浮层接入 `OverlayManager`
- **目标**：消除最后几处自挂载小菜单与全局浮层的 z-index/Esc 竞争。
- **方案**：
  - 将 `reader/views/reader/chapter_menu.js`、`reader/views/reader/play_menu.js` 及 `reader/views/models_view.js` 内子弹窗接入 `AiduOverlayManager`（或注册关闭回调，确保路由切换 `closeAll()` 和 `Esc` 统一清场）。
- **验收命令**：`cd reader && npx vitest run overlay_manager && node tests/_smoke_views.mjs` + `node scripts/p3_mobile_acceptance.mjs`（浮层残留 0）。

#### `H-13` · 收口 M1-3 与 M2-3：统一事件出站链路 + 离线端到端闭环
- **目标**：消除 `word_event_sink.js`（localStorage）与 `sync_engine.enqueueWordEvent`（IndexedDB）双轨并存，并补齐离线→联网回传 E2E 验证。
- **方案**：
  - 统一事件生产全部写入 `offline_store` 的 IndexedDB Outbox（通过 `sync_engine.enqueueWordEvent`），在线时立即触发轻量 flush，离线时自动排队，联网后批量推 `/api/v1/sync`；精简或移除 `word_event_sink.js` 中的重复 localStorage 队列逻辑。
  - 在 `scripts/word_events_offline_check.mjs`（或新增独立脚本）中增加针对本地测试 Server 的“离线攒事件 → 恢复网络同步 → 验证服务端 `word_events` 落库且幂等不双计”的真实链路检查。
  - `#/words` 在离线态自动回落消费 `word_sort_core.js` 对本地镜像排序；保留 `#/vocab` 显式入口提示。
- **验收命令**：`cd reader && npx vitest run sync_ word_sort_core` + `node scripts/word_events_offline_check.mjs` + `cargo test --no-default-features --features server --lib -- --test-threads=1`。

#### `H-14` · 收口 M4-3 检查、状态表同步与发版前终验
- **目标**：同步所有活文档，完成发版前最后一轮全量验证。
- **操作**：
  1. 核查桌面端 `prep_view.js` / `prep_protocol.rs` 在 Windows 下的协议解析与心跳上报单测。
  2. 实事求是更新 `docs/V2_1_IMPLEMENTATION_STATUS.md`（同步 M1-3/M2-3/M3-2/M3-4 实际达成状态与证据）、`docs/V2_EXECUTION_LOG.md`、`CLAUDE.md`（如有新增单写者或模块约定变化）。
  3. 执行全量门禁：`.\scripts\check.ps1` + `node scripts/p3_mobile_acceptance.mjs` + `node scripts/word_events_offline_check.mjs`。
- **验收命令**：24 项门禁 + 8 档视口验收 + 离线镜像验收全部 PASS。

---

### Phase 4：人工/对外发版交接（Hydrogen 止步，移交用户执行）

以下三项涉及对外服务器变更或真机硬件交互，**严禁 AI 自动执行**，Hydrogen 完成 `H-14` 后向用户汇报并移交：

1. **13 服务器发版（M4-5）**：按 `docs/DEPLOY_13.md` 执行停容器备份 `data.db+wal+shm` → `docker tag aidulc:local aidulc:pre-v2.1` → 构建启动 v2.1.4（schema v43）→ 验证 `/api/health`。
2. **Windows 协议拉起实测（M4-3）**：在已部署网页的备料中心点击「拉起本地 Prep Studio」，人工确认浏览器系统弹窗并核对 `config.toml` 自动回填 `server`。
3. **真机专项签字（M3-5）**：使用真实 iPhone 与 iPad Safari 按 `docs/measurements/v2.1-responsive/DEVICE_SIGNOFF.md` 完成锁屏听书、软键盘避让、安全区、五色系/深色验收并签字归档。

---

## 五、范围控制：本轮刻意不做什么

| 暂缓项 | 理由 |
|---|---|
| 拆分 `job_orchestrator.rs` / `models_view.js` / `data_migration.rs` / `library_view.js` | 属于历史遗留大文件，非 2.1.4 核心改动热区；现在动会显著扩大回归面，留待 v2.2 独立技术债迭代 |
| 服务端短文自动翻译（`auto_translate`） | 服务端目前无稳定全文翻译链路，不伪造译文 |
| 全局 `repo` 改造为传 `&Connection` 跨表事务 | 改动面覆盖全部 20+ repo；当前 `recount_counters` 重算方案已锁单测且自愈无漂移 |
| 强制删除旧路由 `#/vocab` / `#/study` | 旧页仍承载词频清理、导出、语料维护等新页尚未完全替代的管理动作，保持显式入口并存 |

---

## 六、Hydrogen 执行进度追踪表（逐项勾选）

| 编号 | 阶段 | 任务 | 状态 | Commit Hash | 实测结果摘要 |
|---|---|---|---|---|---|
| H-01 | P0 | 基线门禁验证 + 分批 commit 封存积压改动 | [x] | d475445 / 5f214b7 / 79e0969 | 24 项门禁全 PASS，分 3 个 commit 封存 |
| H-02 | P1 | 拆解 `sync_v2_service.rs`（595→≤300） | [x] | eca3526 | 拆出 `merge.rs` + `tests.rs`，12 tests PASS |
| H-03 | P1 | 拆解 `word_library_service.rs`（580→≤280） | [x] | 36e0a33 | 拆为 `mod/scoring/mutations/tests.rs`，7 tests PASS |
| H-04 | P1 | 拆解 `v1_books.rs`（596→≤250）至 `book_push_service.rs` | [x] | 31b3fbf | 抽出 `book_push_service.rs`，46 server tests PASS |
| H-05 | P1 | 拆解 `highlights.js`（600→≤320）与 `dictionary_panel.js`（588→≤340） | [x] | 60f642d | 拆出 `highlight_popover.js` / `dictionary_card_render.js`，超标函数 13→12 |
| H-06 | P1 | 拆解 `words.css` 与 `reader.css` | [x] | dd8c350 | 拆出 `words_runner.css` / `reader_overlays.css` / `reader_follow.css` |
| H-07 | P2 | 拆解 `reader_view.js`（1640→≤550，`render` 251→≤90） | [x] | ed5cb3b | 拆出 `reader_{tts,shortcuts,stats_popover,progress}.js` 并拆分 `render()` |
| H-08 | P2 | 拆解 `atomic_block.js::create`（369→≤100）与 `shell_view.js::render`（243→≤100） | [x] | 420c217 | 单函数全部 ≤80 行，超标函数降至 9 |
| H-09 | P2 | 拆解 `store_mod.rs::migrate`（1287→≤100 调度表） | [x] | 01e88d4 | 拆入 `store/migrations/{mod,v01_v17,v18_v20,v21_v29,v30_v39,v40_v43}.rs`，117 tests PASS |
| H-10 | P2 | 下调 `functionOverBaseline`（13→≤8）并过全量门禁 | [x] | cd89f59 | `functionOverBaseline` 下调至 8，24 项门禁全 PASS |
| H-11 | P3 | 实现 `shadow_deck.js`（4 预设 + A-B 循环 + 本机录音对比） | [x] | a5296ef | 新增 `core/ab_loop.js` + `shadow_deck.js` + 4 个 Vitest 单测 |
| H-12 | P3 | 收口剩余小菜单接入 `OverlayManager` | [x] | 9ee3145 | `chapter_menu.js` + `play_menu.js` 接入 `AiduOverlayHost.manager()` |
| H-13 | P3 | 统一事件出站链路 + 离线→联网同步 E2E + `#/words` 离线排序 | [x] | c401a15 | `word_event_sink` 统一入 IndexedDB Outbox，`#/words` 离线回落 `word_sort_core` |
| H-14 | P3 | 同步状态表/日志 + 全量 24 项门禁与 8 档响应式终验 | [x] | 本次收口 | 状态表与执行日志已同步，全量门禁/8档视口/离线镜像终验通过 |
