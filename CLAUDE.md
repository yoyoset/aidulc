# aidulc 项目规约

本地整本书英语精读/跟读工作站。Rust 外壳(Tauri, `src-tauri/`) + Python 侧车(`prep/`, 离线批处理,
一本书跑一次) + WebView 前端(`reader/`)。三者靠 `contracts/` 下的 JSON Schema 通信。

审计与规约生效日期 2026-08-07。此前项目零版本控制历史地跑通过 3 本书交付,本文件是审计后新建的
强制规约,记录的是**实测验证过的现状**,不是设计意图的复述——发现现状与本文件矛盾时以现状为准并回来改本文件。

## 存储所有权(强制)

`src-tauri/src/store/` 下每张表只允许一个 repo 写。新代码不得绕过:

| 表 | 唯一写者 | 说明 |
|---|---|---|
| `vocab` | `vocab_repo.rs` | SRS 学习状态 (V1 起带 user_id, user ≠ profile) |
| `dictionary` | `dict_repo.rs` | 个人词典资产 (V1 起带 user_id) |
| `dict_base` | `dict_base_repo.rs` | **v33 新增**: 全局词典基底, 不分 user/profile——种子(ECDICT, `resources/dict_seed.jsonl`, build 时 `include_str!` 编进二进制)+ 历次查词积累的稳定字段(pos/phonetic/meanings/phrases), 例句/用法等语境字段不进这张表(仍在 `dictionary` 里按人隔离)。**在线 AI 查词结果不进这张表**——只写 `dictionary`(个人缓存), 见下方 memory 链接的产品决定 |
| `dict_base_sources` | `dict_base_sources_repo.rs` | **v35 新增**: 自定义词典导入批次的记账表(文件名/标签/词数/时间), 支持"多词典源"管理(列出/单独删除)。`dict_base.source_id` 列指回这张表。跟 `dict_base` 是两张不同表, 但 `dict_base_repo.rs` 仍是 `dict_base` 唯一写者(删词典源时先删 `dict_base` 里对应词条这步留在 `dict_base_repo.rs`, 只把 `dict_base_sources` 自身的读写拆出去)——拆分理由/坑见 `memory/dictionary.md` |
| `users` | `users_repo.rs` | **V1 新增**: 身份 ("谁"), 与 profile("讲解策略")分开; 顶栏切人 |
| `profiles` | `profile_repo.rs` | 讲解策略/音色/语速/高亮粒度 |
| `reading_state` | `reading_repo.rs` | 阅读进度/书签/播放位置 (V1 起复合主键 user_id+book_key) |
| `highlights` | `highlights_repo.rs` | 摘录标注 (V1 起带 user_id)。`kind` 列 **2026-09-05 起改自由文本**: 空串=未打标签, 非空=某个 `highlight_tags.id`, 不再是固定枚举 |
| `highlight_tags` | `highlight_tags_repo.rs` | **2026-09-05 新增**: 摘录自定义标签定义(只存 id/label, 不存"谁打了谁"——那部分是 `highlights.kind`)。取代同一天上线又被用户否掉的固定三分类("默认/待复习/生词相关")。删标签需要级联清 `highlights.kind`, 这是唯一一处 `highlight_tags_repo.rs` 之外的调用方(`ipc::commands::highlight_tag_delete`)依次调两个 repo 各自方法完成级联(不是事务, 两步都幂等)——决策/坑见 `memory/reader.md` 附录"摘录标注与自定义标签域" |
| `reading_daily` | `reading_repo.rs` | 按日阅读时长 (V1 起复合主键 user_id+book_key+day) |
| `books` | `books_repo.rs` | 原书(source)登记；不承载可阅读成品 |
| `editions` | `editions_repo.rs` | 译本/成品(edition)及生成参数快照 |
| `reader_settings` | `settings_repo.rs` | 阅读器设置 |
| `jobs` | `jobs_repo.rs` | 备料任务 |
| `batches` | `batches_repo.rs` | 批量任务 |
| `model_registry` | `model_repo.rs` | 模型绑定 |
| `sync_state` | `sync_state_repo.rs` | **V6 新增**: 每 user 的同步状态 (last_push_at 算待推数, last_pull_rev 增量拉取)。**2.0 起只服务桌面端与旧 CF 后端, 新 Client 走 `/api/v1/sync`** |
| `sessions` | `sessions_repo.rs` | **v41 新增 (2026-11-29)**: 账户登录会话 + 制片 Ingest Key。只存 SHA-256 摘要; `kind=device` 绑定 user_id 与角色, `kind=ingest` 不代表任何人。取代旧 `api_tokens` (迁移时哈希原样搬入, 已登录设备不掉线) |
| `sync_tombstones` | `sync_tombstones_repo.rs` | **v41 新增**: 生词/笔记删除墓碑 (user_id, entity_type, entity_key, deleted_at)。多端同步据此删本地缓存并拒绝早于删除时间的旧写入; 保留 90 天 |
| `reading_sessions` | `reading_sessions_repo.rs` | **v41 新增**: 离线阅读时长幂等账本 (session_id PK)。服务端只做 `INSERT OR IGNORE`, 真正的日累计仍由 `reading_repo::add_daily_time` 写 `reading_daily`。**v43 起有 `mode` 列** (`read`/`shadow`/`listen`), 支撑分模式时长统计 |
| `word_events` | `word_events_repo.rs` | **v43 新增 (2026-12-01)**: 词库点击/听读/复习事件账本 (Append-Only)。2.1 词库排序的事实源; `vocab.click_count/play_count/last_clicked_at` 是它的物化汇总, 由 `vocab_repo::recount_counters` 按事件表**重算**(不是 +1 累加, 跨 repo 无事务也不漂移)。`event_id` 主键幂等 (CR-02) |
| `prep_nodes` | `prep_ops_repo.rs` | **v43 新增**: 备料节点心跳 (idle/busy/offline)。离线判定在**读取时**按 60s TTL 实时算, 不靠后台任务改库 |
| `ingest_logs` | `prep_ops_repo.rs` | **v43 新增**: 推书/上传/短文导入的入库流水, 成败都记 (失败带 `detail_json`), 备料中心展示最近 20 条 |
| `wizard_state` | `application/wizard_service.rs` | **例外**:唯一不走 `store/*_repo.rs` 模式、直接发 SQL 的表。新代码沿用现状(改这里前先问是否该补一个 `wizard_repo.rs` 而不是继续叠加直连 SQL) |

跨表只读查询允许(如 `transfer_service.rs` 为导出功能 `SELECT DISTINCT profile_id FROM vocab UNION ...`),
禁止的是跨 repo **写**同一张表。

**第二处例外(2026-08-13 审计确认)**:`application/library_asset_service.rs` 的级联删除
(`cleanup_orphans`/`delete_edition`/`delete_source`/`cleanup_orphan_batches`)直接发 SQL 删
`reading_state`/`reading_daily`/`highlights`/`jobs`/`editions`/`batches` 多张表。这是刻意的:
跨表级联删必须在**单个事务**里原子完成,而各 repo 的写方法各自锁 `db.conn`(std Mutex 不可
重入),在 service 已持锁的事务里调 repo 会死锁。改成"repo 收 `&Connection` 参数"是更大的
重构。这处是删除路径(数据丢失敏感),有 6 个单测锁定其行为——改它前先补 repo 级 bulk 方法,
不要直接叠直连 SQL。

## contracts/(强制)

`contracts/*.schema.json` 是 Rust/Python/前端三端唯一共享的契约来源,`prep/aidulc_prep/schemas/` 是随
侧车打包用的**拷贝**,不是第二份权威。改 `contracts/` 后必须跑:

```powershell
.\scripts\sync_schema.ps1          # 同步拷贝
.\scripts\sync_schema.ps1 -Verify  # 校验一致(接入 scripts\check.ps1, 不一致即门禁失败)
```

忘记同步不会在业务代码里报错——侧车会静默拿旧 schema 校验,只有 `-Verify` 能抓到,这是 2026-08-07
从"只有拷贝脚本没有校验"的真实缺口里补的。

## 测试(强制)

一条命令跑全部:

```powershell
.\scripts\check.ps1
```

单独跑某一层:

- Python: `prep\.venv\Scripts\python.exe -m pytest prep\tests`
- Rust: `cargo test --release -p aidulc -- --test-threads=1` ——**必须 `--test-threads=1`**,并行跑因共享
  临时 DB 状态冲突会假失败(`memory/pipeline.md` 记录过, 2026-08-07 复核仍然如此)
- 前端: `cd reader && npx vitest run`

`scripts/check.ps1` 额外跑 `cargo fmt --check` 和 `cargo clippy`(clippy 用基线放行 7 处已知结构性警告
——参数过多/类型复杂, 分布在 `job_orchestrator.rs`/`library_service.rs`/`sync_service.rs`/
`commands/library.rs`/`commands/models.rs`(2026-08-13 治理拆分 `commands/reader.rs` 后复核过一遍
分布, 已从原来的 8 处降到 7, `reader.rs` 不再在名单里——原来那处警告是随文件一起被拆没的, 不是专门
修的)。真正清零需要把多参数函数改成接收请求结构体, 是比挪文件更大的改动, 留在 `docs/ROADMAP.md` P3。
**不要为了让门禁变绿而调高基线数字,只能调低**)。还额外跑一项文件规模基线(见下"文件规模"一节)。

## 文件规模(强制)

2026-08-31 重构过治理方式(旧的"每个大文件登记一个最大行数、只能降不能加"实测失效了:
审计当天 10 个文件同时超出登记值却没人发现——对 `registry.rs`(每加一条命令就长)、
`store_mod.rs`(每加一条迁移就长)这类**结构性增长**的文件,撞线是必然的,于是门禁常年
是红的、大家学会了不看它。**一个没人看的门禁比没有门禁更糟,它给人"有人管着"的错觉**)。

现在是两条判据,配置都在 `scripts/file_size_baseline.json`(那份文件的 `_why` 写了完整原委):

**① 文件行数(`check.ps1` 的 `file-size`)**
- 未登记的文件一律 `defaultMaxFileLines`(600)硬上限。这条最有价值——它拦的是**新长胖的文件**。
- 登记进 `exempt` 的不再限行数,但**必须写明"为什么拆了更糟"**,通常是这三类之一:
  拆分会破坏事务原子性 / 破坏顺序可审计性 / 破坏校验脚本的路径耦合。图省事不算理由。
- 每次门禁都会把 exempt 文件的**当前行数打印出来**,让增长保持可见而不是悄悄发生。

**② 函数行数(`check.ps1` 的 `fn-size`,跑 `scripts/fn_size_check.mjs`)**
- 单个函数不超过 `maxFunctionLines`(150);超标函数**总数**不得增加
  (`functionOverBaseline`,治理方式抄 clippy 基线那一套,**只能降不能加**)。
- 不按文件登记豁免清单——免得又变成一份没人维护的名册。
- 为什么补这条:文件总行数只是代理指标,真正让代码难读难改的是**单个函数塞了太多事**。
  `settings_view.js` 当年的病是一个 `render()` 塞了 5 个 tab,`library_view.js` 的病是三个
  上百行的模态挤在一个类里——两次都是函数级问题,文件行数只是它的影子。

**判断标准仍然是"是不是真的塞了多个不相关域",不是行数本身**:
- **该拆的例子**:原 `commands/reader.rs`(1710 行)实际注册了词典/生词本/背单词/同步后端管理/
  日志五个不相关命令域,已拆成 `dictionary.rs`/`vocab.rs`/`srs.rs`/`sync_backend.rs`/`log.rs`;
  原 `settings_view.js`(1178 行)一个 `render()` 塞了 5 个设置页 tab,已拆成
  `reader/views/settings/{system,models,profiles,sync,reading}_tab.js`;
  原 `library_view.js`(1192 行)一个类里同时装着书卡渲染、任务进度、三个巨型模态、导入导出、
  备料启动、在线整本外发,2026-08-31 拆成 `views/library/{preview,edition_profile,book_settings}_modal.js`
  + `import_export.js`,主文件降到 732 行。
- **正当例外**见 `file_size_baseline.json` 的 `exempt`,每条都带理由。其中
  `ipc/registry.rs` 有个坑必看:`CommandInfo.path` 字段会被 F29 校验解析成文件路径去反查函数
  签名——**挪动任何命令的物理文件位置,必须同步改这里对应的 `path`,漏改不会报错,只会让
  F29 校验静默去错的文件里找函数**。


## 前端(reader/)编码规约

- **运行形态只认后端声明**(2026-11-29):`domain/runtime_profile.rs` 是 `features → mode →
  modules` 的唯一真相源,前端通过 `core/runtime_modules.js` 只消费 `modules` 挂载路由/导航。
  不要在视图里按 `__TAURI__` 或 `local_gpu_prep` 自己判断该不该显示某个页面;需要页面内
  细粒度开关时用 `AiduRuntimeModules.cachedFeature(name, fallback)`。
- `reader/styles/tokens.css` 是颜色/圆角/字号/间距的唯一来源,新代码不得写裸 `#hex` 或裸 `px` 数值
  绕过令牌。**颜色(S3.1, 2026-08-07 已修)**:深色模式令牌已从 `app.css` 整体迁回 `tokens.css`,
  27 个 color role 深浅色全覆盖(此前只覆盖 18/27);`app.css` 的 43 处硬编码颜色已清零,新增
  `--md-sys-color-success/warning/info/neutral`(+对应 `on-*`)四个语义状态色和
  `--md-sys-color-scrim-surface`(+`on-scrim-surface`,固定深色不随主题反转,toast 用)。
  `scripts/check.ps1` 的 `css:no-raw-hex` 一项强制校验(零豁免):`tokens.css` 之外的样式文件
  出现裸 `#hex` 直接门禁失败。**字号/间距(仍是已知欠账)**:阶梯令牌(`--md-sys-font-size-*`/
  `--md-sys-space-*`)已建立,但存量 `rem`/`px` 用法尚未迁移替换,没有对应 lint(迁移是更大的
  改动,现在加约束会让门禁对着几百处存量代码常年变红)——新代码字号间距仍应优先用阶梯令牌。
- `reader/core/*.js` 是零 DOM 依赖的纯逻辑模块(挂在 `window` 上的 IIFE),改动配对 `reader/tests/*.test.js`。
  这类模块新增前先看能不能保持"无 DOM 依赖", 保持这个性质才能继续用轻量的 `window=globalThis` shim
  测试,不必引入 jsdom。

## 工具坑(实测确认过,不是文档假设)

- **PowerShell 5.1 + 中文注释的 `.ps1` 文件必须是 UTF-8 BOM**,不带 BOM 会解析错乱、报错看起来像语法
  错误实际是编码问题(2026-08-07 写 `scripts/sync_schema.ps1` 时复现)。写新 `.ps1` 脚本时确认编码。
- **不要用 PowerShell 的 `Get-Content`/`Set-Content` (或 `-replace` 管道) 改 UTF-8 源码**
  (2026-12-01 实测): PS 5.1 默认按 ANSI 读, 中文注释会被双重编码; 更隐蔽的是多字节序列会
  把行尾 CR 一起吞掉, 两条源码行被拼成一行, 编译报错指向一个看不出原因的括号。改 `.rs`/`.js`
  /`.md` 一律用编辑工具(按字节精确匹配), 或用 Python 以 `encoding='utf-8'` 读写。
- PowerShell 5.1 无 `&&`/`||`,写 `A; if ($?) { B }`。

## 已知未接线的功能(写了测试但没有 command/前端调用)

`#[allow(dead_code)]` + `TODO(未接线)` 标注在源码里,2026-12-01 复核后剩余:
首次下载 URL 构造(`infrastructure/downloader/mod.rs::github_release_asset_url`)与
在线核对句子(`infrastructure/online_client.rs` 的 TODO,阅读器支撑区按钮未接 UI)。
改这两处附近代码前先看 `TODO(未接线)` 注释,别假设它们已经在跑。

历史清单里 CF 相关两项(`credentials.rs::delete_cf_token` / `get_cf_token`)已随 P0-4 删除 CF
凭据函数一起移除,不再存在;model bundle 完整性检查与 wizard 完成判断已按 R2-2 删除
(`memory/maturity.md` 有记录)。不要回去找不存在的函数。

## 2.1 文档体系(权威)

2026-12-01 起,2.1 的唯一权威规范是 `docs/00_V2_1_README.md` 索引下的七份
`docs/01_ARCH_V2_1_BLUEPRINT.md`～`docs/07_ARCH_AND_UX_REVIEW_V2_1.md`;它们**取代**了
2.0 的 `ARCH_V2_JELLYFIN.md`/`V2_MODULE_PLANS.md`/`V2_EVOLUTION_PLAN.md`(三份已归档到
`docs/archive/v2.0/`,只作追溯,不再维护)。2.0 的物理分体底座没有被推翻,只是不再是
"下一步"的清单来源。视觉稿在 `design/mockups/`(UI-01～UI-08),色彩唯一权威是
`docs/06` 第 1 节的 Tokens(不允许从 UI-01～UI-04 的旧靛蓝取色)。
逐 WP 落实状态与证据在 `docs/V2_1_IMPLEMENTATION_STATUS.md`;发现文档与现状矛盾时,
以实测为准并同时更新状态表,不要让状态表停留在"计划中"。

## 项目记忆

`memory/pipeline.md` 记录 pipeline 踩过的坑(ffmpeg concat/编码超时、TTS 时间轴对齐等),
`memory/v2_jellyfin.md` 记录 2.0 分体架构现状/部署坑,`memory/v2_1.md` 记录 2.1
(纯词库/备料中心)的决策与实测坑,`docs/BASELINE.md` 是 `v0.1.0-working-3books` tag 时的
非回归基准。2.1 当前状态与证据看 `docs/V2_EXECUTION_LOG.md` 与
`docs/V2_1_IMPLEMENTATION_STATUS.md`,部署/回滚看 `docs/DEPLOY_13.md`;
当前 schema `v43`(本地/测试已验证),13 上仍是 `v42`,v43 未部署。
改动前后如果涉及这些领域,先读一遍。
