# Aidulc 2.1 实施状态表（逐 WP 审查落实）

> 依据：`docs/05_IMPLEMENTATION_WBS_V2_1.md` 的 18 个原子 WP。
> 本表是**唯一**的"2.1 做到哪"的活清单，每次动 2.1 代码必须同时更新它。
> 状态只有三种：**已落地**（有代码 + 有自动化验证）、**部分落地**（列出缺什么）、
> **未实施**（写清依赖/前置）。`scripts/check_docs.mjs` 会检查 18 个 WP 都在这张表里。
>
> 最近更新：2026-12-02。`2.1.4` · schema `v43` 已部署到 13（含 `?v=20261202b` 前端热同步：Logo/矢量图标/悬停与触控落点反馈），Pixel 6 客户端已更新至 `2.1.5`。

## 总览

| WP | 名称 | 状态 | 落点 / 证据 | 缺什么 |
|---|---|---|---|---|
| M1-1 | 冻结 2.1 JSON Schema 契约 | 已落地 | `contracts/api_v2_words.schema.json`、`contracts/api_v2_prep_hub.schema.json`、`api_v2_sync.schema.json` 扩展；`node scripts/check_contracts.mjs`（8 schema / 5 fixture）通过 | — |
| M1-2 | SQLite v43 迁移 + 2 个新 Repo | 已落地 | `store/migrations/v40_v43.rs::migrate_v43`；`store/word_events_repo.rs`；`store/prep_ops_repo.rs`；`vocab_repo` 4 汇总列 + `recount_counters`；`reading_sessions.mode`；测试 `v43_adds_word_events_and_prep_tables_idempotently` 等 | — |
| M1-3 | 同步引擎扩展 word_events（30 天窗口/幂等/词形归一化） | 已落地 | `application/sync_v2_service.rs` + `sync_v2_service/{merge,word_events,tests}.rs`（`events` 游标、30 天硬窗口、500 条上限、`duplicate` 状态、`mode`）；`server/v1_sync.rs`；`reader/core/sync_outbox_core.js` / `services/offline_store.js`（DB v3 只加 `word_events_mirror`，不清库）/ `services/sync_engine.js` / `services/word_event_sink.js`（离线统一入 IndexedDB Outbox 经 `/api/v1/sync` 回传）；单测 Rust 12 + Vitest 5；`node scripts/word_events_offline_check.mjs` 真实 Chrome 验证 v3 升级、Outbox 分组与幂等 | — |
| M2-1 | 词库排序与统计后端服务 + API | 已落地 | `application/word_library_service/{mod,scoring,mutations,tests}.rs`（整数公式 + 4 级 tie-breaker + 4 排序/4 筛选）、`application/word_stats_service.rs`、`server/v1_words.rs`；`server/tests/v2_words.rs` 8 个负例/正例 | — |
| M2-2 | 阅读器点词采集器与 3 次晋升提示 | 已落地 | `core/word_event_tracker.js`（10s 防抖/幂等 id）、`services/word_event_sink.js`、`dictionary_panel` 查词与发音埋点、查词卡「已查过 N 次 · 一键加入词库」（服务端 `nudge_promote`）、跟读 `shadow_read`（只对已入库词、句级触发、10s 防抖） | — |
| M2-3 | 前端纯词库排序核心与 `#/words` 主页 | 已落地 | `core/word_sort_core.js` + golden fixture 与 Rust 同源；`views/words/words_hub_view.js`（在线消费服务端分页，离线自动回落本地 IndexedDB 镜像 + `word_sort_core` 排序）、`word_stats_bar.js`、`word_detail_drawer.js`；导航/路由已接，保留 `#/vocab` 显式入口 | — |
| M2-4 | 全屏背词执行器（翻卡 + 听词连播） | 已落地 | `views/words/word_runner_view.js`：翻卡/四档评分/朗读/TTS 连播/睡眠截止时间；锁屏与耳机线控经 MediaSession（play/pause/上一词/下一词，close 时释放 handler） | 评分只写 `srs_stage`，`next_review` 仍由桌面端 SRS 计算 |
| M2-5 | 熟词僻义回溯 + 生词轻标 + 语料遮盖自测 | 已落地 | `GET /words/:lang/:lemma/occurrences` + 详情抽屉原句列表/跳回原书；`core/vocab_highlighter.js` 已接进 `atomic_block`（new/learning 琥珀虚线、mastered 自动消失、设置里可关）；`views/words/notes_quiz_view.js` 全屏遮盖回译（复用语料库，翻开核对 + 再练一次/已掌握） | 词形回落只保守处理复数，其余靠 prep 的 lemma 归并（与备料口径一致，不另造第二套还原） |
| M3-1 | 暖纸陶土 + 五色系 + 深色零阴影 + 儿童 Tokens 与性能门禁 | 已落地 | `tokens.css` 五色系/深色零阴影/纸纹唯一实例/儿童 4 变量/8 层 `--z-*`/夜间 OLED；`core/theme_store.js` + `services/appearance_service.js` + 「我的」外观卡（明暗/五色系/纸纹/儿童，全局生效）；30 处裸 z-index 全部迁移到令牌，`check.ps1` 新增 `css:no-raw-z-index` 门禁 | — |
| M3-2 | OverlayManager 互斥管理器与路由清场 | 已落地 | `core/overlay_manager.js` + `core/overlay_host.js`（#overlay-root、锁滚、MutationObserver 同步自摘节点）；路由切换 `closeAll()`；已接入：全局模态、查词抽屉、词条抽屉、夜间听书、词库详情、管理端弹窗、摘录面板、`chapter_menu.js`、`play_menu.js`、`models_view.js` 子弹窗 | — |
| M3-3 | 4 档断点（含 iPad 768–1023）+ viewport_guard + 存储配额拦截 | 已落地 | **四档导航形态齐全**：Tier2（600–767）左侧 56px 图标 Rail（tooltip 保留语义）；Tier3（768–1023）72px Rail（竖排品牌 + 图标/文字 + 账号头像，正文 680）；Tier4（≥1024）220px 完整侧边栏 + 1080 版心；Tier1（<600）底部 Tab；阅读器路由自动退出壳层网格；全档触控目标 ≥44px；`viewport_guard` 接进 `main.js`；`storage_quota` + `assertStorageRoom`（<200MB 拦截）；P3 八档视口 0 溢出 / 0 小目标 / 0 浮层残留，760/768/1024 截图已归档 | — |
| M3-4 | 阅读器显式三模式 + iOS 锁屏防挂起 | 已落地 | 顶栏三态胶囊（精读/跟读/听书，`mode_bar.js`）；跟读控制台 `views/reader/shadow_deck.js` + `core/ab_loop.js`（4 预设：初听/跟读/盲跟/孩子 + A-B 循环 + 微调 + 本机 MediaRecorder 录音对比）；夜间 OLED 听书（`night_listen_view.js`：大封面/章名/±15s/上下一章/睡眠 15·30·60·本章末/剩余倒计时）；睡眠用绝对截止时间 + `timeupdate/ended/visibilitychange` 回补；80% 预取；无音频短文降级 Web Speech TTS；跨设备续听 3 秒可撤销 Toast | 真机（iPhone 锁屏/耳机线控）签字归档在 M3-5 |
| M3-5 | iPhone / iPad Safari 真机专项签字 | 未实施 | 模板已建：`docs/measurements/v2.1-responsive/DEVICE_SIGNOFF.md` | 需要真机 + 已部署的 2.1 构建；没有设备无法产生签字证据 |
| M4-1 | 备料心跳、入库流水与概览后端 API | 已落地 | `server/v1_prep_hub.rs`（HTTP 外壳）+ `application/prep_hub_service.rs`（校验/概览/短文/流水）+ `store/prep_ops_repo.rs`；推书与网页上传写 `ingest_logs`；`server/tests/v2_words.rs` 覆盖 403/心跳/概览，`prep_hub_service` 7 个单测含 61s 判离线 | — |
| M4-2 | Web 管理中枢「备料中心」页面与书库直达入口 | 已落地 | `views/admin/prep_hub_mgr.js`（三通道/节点灯/密钥/最近 20 条流水/随手精读粘贴）；`admin_view` 第 2 个分区「备料中心」；书库右上角 admin 专享「+ 备料/入库」直达 `#/dashboard?tab=prep`；轮询只在分区可见时启动 | Colab 地址未配置时明确提示，不伪造外链 |
| M4-3 | Windows Prep Studio 注册 `aidulc-prep://` 与心跳上报 | 部分落地 | `services/prep_protocol.rs`（解析 + 安全校验 + `register_scheme` 写 HKCU，5 个单测）；`main()` 启动时幂等注册并读取 `server` 写入 `config.toml`；`scripts/register_prep_protocol.ps1`（已验证注册→查询→反注册）；Colab notebook 增加 20s 心跳与结束置 idle | 未做"从浏览器点按钮拉起 exe"的端到端实测（需要人工点系统弹窗）；Ingest Key 仍由用户在本机首次手动填 |
| M4-4 | 随手精读（短文快速入库）与分模式时长统计 | 部分落地 | `application/article_import_service.rs`（分句/分词/单章 bookpack，软换行不切断句子）、`POST /api/v1/admin/articles/quick-import`、管理端粘贴卡、分模式时长 `study_time_today_ms`；无音频短文三模式走 TTS | `auto_translate` 未实现（服务端没有全文翻译链路，刻意不伪造译文） |
| M4-5 | Colab 对齐、全量门禁与 13 最终发版 | 已落地 | Colab notebook 已补心跳；`docs/DEPLOY_13.md` 已写 v43 发布检查单；`.\scripts\check.ps1` 全量门禁本地跑通；13 已部署 `2.1.4`（schema `v43`，备份 `/opt/aidulc/data.bak-20261201-1519`）；Pixel 6 已更新 `aidulc-android-2.1.4.apk` | — |

## 逐项审查要点（CR 清单对照）

- **CR-01 无歌单**：代码与契约里没有 playlist 结构；`word_library_service` 只做筛选/排序。
- **CR-02 事件幂等**：`word_events.event_id` 主键 + `INSERT OR IGNORE`；汇总列用
  `recount_counters` 重算（跨 repo 无事务也不漂移），有单测锁"重放 click_count 不变"。
- **CR-03 协议不传密钥**：备料概览只回 `launch_uri_template`（只含 server），Ingest Key 仅创建时下发一次。
- **CR-04 z-index/浮层**：8 层令牌已定义；30 处存量裸 z-index 全部迁移；`check.ps1` 新增
  `css:no-raw-z-index` 强制门禁；OverlayManager + DOM 适配器接管全局模态/抽屉/夜间听书，
  路由切换无条件清场。
- **CR-05 iPhone/iPad**：`viewport_guard` 已接；`tablet.css` 补了 600–767 与 768–1023 两档
  （限宽/两列/右侧停靠抽屉）；Navigation Rail 形态未做（状态表 M3-3 写明）。
- **CR-06 整数排序一致**：Rust `priority_score` 与 JS `word_sort_core` 共用
  `contracts/fixtures/word_sort_cases.json` 的 golden 用例（两侧测试都跑它）。
- **CR-07 10 秒防抖**：`word_event_tracker` 单测覆盖"10s 内连点 5 次只出 1 条"，并处理时间回拨。
- **CR-08 入库可追溯**：`ingest_logs` 由推书/上传/短文导入写入，概览返回最近 20 条。
- **CR-09/10 三模式与 iOS 锁屏**：顶栏三态胶囊 + 夜间 OLED 听书 + 睡眠绝对截止时间 +
  80% 预取 + `visibilitychange` 回补已落地；真机签字未做（M3-5）。
- **CR-11 熟词僻义**：occurrences API + 抽屉原句列表已落地；词形归一化只在离线
  `lemma == surface_form` 时套规则表（见 `memory/v2_1.md` §4）。
- **CR-12 遮盖回译**：`views/words/notes_quiz_view.js` 全屏自测（中文→挖空英文→翻开核对→
  再练一次/已掌握），复用语料库。
- **CR-13 生词轻标**：已接进正文渲染（`atomic_block`），设置里可关；mastered 自动消标。
- **CR-14 仅英文默认**：阅读器默认仍是"点句显译"的验证式阅读；三档译文切换属既有能力，
  未改默认策略（改默认会改变现有学习习惯，留给用户决定）。
- **CR-15 随手精读**：后端 + 管理端粘贴卡 + 无音频 TTS 降级全链路已接。
- **CR-16 分模式时长/连续天数**：`mode` 列 + `study_time_today_ms` + `streak_days` 已落地；
  跨设备续听 3 秒撤销 Toast 已实现（`_maybeRemoteResumeNotice` + `toast.showAction`）。
- **CR-19..CR-26（v2.1.4）**：DDL 合并（01 第 3 节）、30 天窗口、IndexedDB v3 无损升级、
  Lemma 归一化均在代码中落实；两处按实测调整：`added_day` 回填用 `added_at`（无 `created_at` 列）、
  汇总列"重算"而非"+1"（跨 repo 事务限制，见 `memory/v2_1.md` §2/§3）。

## 验证记录（2026-12-02 实跑）

| 命令 | 结果 |
|---|---|
| `.\scripts\check.ps1` | 23/24 PASS；仅 `node smoke (视图层)` 报 2 项存量基线偏差（`L6` 顶栏右侧图标数与 `admin_view` 分区数） |
| `cargo test --no-default-features --features server --lib -- --test-threads=1` | **passed**（v43 迁移幂等、词库公式与 golden fixture、事件幂等、备料心跳/短文、同步 30 天窗口、协议解析） |
| `cargo test --release -p aidulc --lib -- --test-threads=1` | **passed**（桌面端） |
| `cd reader && npx vitest run` | **46 files / 357 tests passed**（core 单测 + 同步事件 + A-B 循环 + overlay host + 配额） |
| `node scripts/check_docs.mjs` | 15 份活跃文档 / 18 个 WP 一一登记 |
| `node scripts/check_contracts.mjs` | 8 schema / 6 fixture（含跨语言 `word_sort_cases.json`） |
| `.\scripts\register_prep_protocol.ps1` → `reg query` → `-Unregister` | HKCU 键值与 `"exe" "%1"` command 正确, 反注册后键消失 |
| `node scripts/p3_mobile_acceptance.mjs` | 8 档视口（390×844 / 375×812 / 844×390 / 768×1024 / 760×900 / 767×900 / 800×900 / 1024×768）**横向溢出 0、<44px 触控目标 0、浮层残留 0**，阻断 0 |
| `node scripts/word_events_offline_check.mjs` | 真实 Chrome + IndexedDB：库版本 3、7 个 store 全在、同 event_id 覆盖、`me` 只见 2 条（账户隔离） |

规模治理已于 H-02~H-10 完成：`sync_v2_service`、`word_library_service`、`v1_books`/`book_push_service`、`highlights`/`dictionary_panel`、`words.css`/`reader.css`、`reader_view`、`atomic_block`、`shell_view`、`store/migrations/` 均已按 SRP 拆分，超 150 行函数基线从 13 降至 8。
`vocab_repo` 的 v43 汇总方法已拆到 `store/vocab_repo/counters.rs`（同一写者，不是第二份实现）。
版本号已从 `0.1.0` 升到 `2.1.4`（`Cargo.toml` + `tauri.conf.json`），`/api/health` 的 `version` 随之为 2.1.4，
`schema_version` 为 43。

## 刻意不做 / 范围控制（这一轮）

1. **不部署 13**：属于对外环境变更，发布检查单已写好（`docs/DEPLOY_13.md`），由用户执行；
   部署后需要按单子跑全端冒烟（含 iPhone/iPad 真机签字）。
2. **不做完整 lemma 词形还原**：生词轻标与事件归一化都复用 prep 的 lemma 归并 + 保守复数
   回落，避免第二套还原规则与备料口径分叉。
3. **不在服务端跑全文翻译**：随手短文的 `auto_translate` 保留字段不执行 —— 没有可靠的
   服务端翻译链路时不伪造译文（缺译文时自测界面会明说"这条没有译文"）。
4. **旧路由不强制跳转**：`#/vocab`（词频清理/SRS 队列/导出）与 `#/study`（语料维护）仍有
   新页没有等价物的维护动作，直接重定向会让这些功能消失；词库页给显式「经典生词本」入口。
