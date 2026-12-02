# aidulc

本地整本书英语精读 + 跟读工作站。丢一本 EPUB / PDF / TXT 进去，全自动跑完
**分词 → 翻译 → 分档讲解 → 高质量朗读 → 逐词时间轴**，然后你在一套为专注而设计的
阅读器里精读、查词、收生词、跟读。

架构与强制规约见 [CLAUDE.md](CLAUDE.md)(存储所有权表、contracts 校验、测试门禁、已知坑)。
2.1 的权威规范是 [docs/00_V2_1_README.md](docs/00_V2_1_README.md) 索引下的
[docs/01](docs/01_ARCH_V2_1_BLUEPRINT.md)～[docs/07](docs/07_ARCH_AND_UX_REVIEW_V2_1.md) 七份文档,
逐 WP 落实情况见 [docs/V2_1_IMPLEMENTATION_STATUS.md](docs/V2_1_IMPLEMENTATION_STATUS.md);
桌面/产品缺口见 [docs/ROADMAP.md](docs/ROADMAP.md)；历史执行记录(已归档, 仅供追溯)在
[docs/archive/](docs/archive/)。变更记录见 [CHANGELOG.md](CHANGELOG.md)。

## 当前版本与状态 (2026-12-02)

| 组件 | 版本 | 状态 | 说明 |
|---|---|---|---|
| **核心 / 桌面端 / 服务端** | `v2.1.4` (`schema v43`) | 已落地并部署 | Rust + Axum 单端口主控 (`:8115`) 与 Tauri 桌面备料台 |
| **Android 薄客户端** | `v2.1.5` (`versionCode 3`) | 已更新 | WebView 客户端，支持 Bearer-Blob 音频兜底与听书封面渲染 |
| **Aidulc 2.1 WBS** | 15 已落地 / 2 部分 / 1 待签字 | 持续收尾 | 逐 WP 证据见 [docs/V2_1_IMPLEMENTATION_STATUS.md](docs/V2_1_IMPLEMENTATION_STATUS.md) |
| **自动化门禁** | `check.ps1` 23/24 PASS | 稳定 | Rust / Python / Vitest (46 files, 357 tests) / WCAG AA 对比度全通过 |

## 界面预览

| 桌面精读器（暖纸陶土 · 句下微条） | 纯词库与点击频次排序（`#/words`） |
|---|---|
| ![桌面精读器](docs/screenshots/01-reader-desktop.png) | ![纯词库](docs/screenshots/02-words-hub-desktop.png) |
| **书架与阅读进度（`#/bookshelf`）** | **深色主题阅读器（Dark Clay）** |
| ![书架](docs/screenshots/03-bookshelf-desktop.png) | ![深色模式](docs/screenshots/04-dark-listen-desktop.png) |
| **移动端精读器（390×844 · 统一矢量图标）** | **管理中枢 · 备料中心（`#/dashboard?tab=prep`）** |
| ![移动端精读器](docs/screenshots/05-mobile-reader.png) | ![备料中心](docs/screenshots/06-prep-hub-desktop.png) |

## Aidulc 2.1: 纯词库 + 备料中心

2.0 的分体底座（单端口主控 + 多账户 + Outbox 同步）保留不变，2.1 在其上加两块：

- **纯词库（没有歌单）**: 阅读中每次点词/发音/跟读都写进 `word_events` 事件账本，
  词库默认按「当前在读书 + 近 7 天点击频次」的**整数**公式自动排序，一键开始背词。
  规范见 [docs/03_WORD_LIBRARY_AND_STATS_V2_1.md](docs/03_WORD_LIBRARY_AND_STATS_V2_1.md)。
- **备料中心（Prep Hub）**: 管理中枢里能看见备料节点心跳、入库流水与制片密钥，
  并支持 `.bookpack.zip` 直传与「随手精读」短文导入。规范见
  [docs/04_UI_RESPONSIVE_AND_PREP_ENTRY_V2_1.md](docs/04_UI_RESPONSIVE_AND_PREP_ENTRY_V2_1.md)。

## Aidulc 2.0: 分体架构（2.1 的底座，仍然有效）

2026-11-29 起按 [docs/archive/v2.0/ARCH_V2_JELLYFIN.md](docs/archive/v2.0/ARCH_V2_JELLYFIN.md)
（蓝图已冻结，2.1 未推翻物理边界）重构为三个物理边界，
落地情况见 [docs/V2_EXECUTION_LOG.md](docs/V2_EXECUTION_LOG.md)：

- **Prep Studio(Windows / Colab)**: 只做书 —— 原书体检 → GPU 备料 → 预览 → 查重并带语种/标签推书。不再持有个人阅读数据。
- **主控服务端(`aidulc-server`, 单端口 :8115)**: 唯一主库(data.db)、书包仓(`/books`)、真实账户与 `#/dashboard` 管理面板、`/api/v1/*` 网关。
- **Client(电脑/平板/手机 Web & PWA)**: `#/login` 选人登录 → 书架(按账户语言与书库标签下发) → 阅读 → `#/words` 纯词库 / `#/study` 语料维护; 学习数据与选定书包可离线, 联网按字段级规则回传。
- **Android 薄客户端**: `android/` 是 WebView APK，只加载主库 `reader/`；构建见
  [android/README.md](android/README.md)，产物在 `dist/aidulc-android-2.0.0.apk`。

执行进度与偏离见 [docs/V2_EXECUTION_LOG.md](docs/V2_EXECUTION_LOG.md)，桌面/产品待办见
[docs/ROADMAP.md](docs/ROADMAP.md)。

## 书籍主流程(原书 → 译本)

精读工作流拆成两个明确阶段, 详见 [docs/BOOK_WORKFLOW.md](docs/BOOK_WORKFLOW.md):

1. **导入原书**: 拖入/选择一本 EPUB / PDF / TXT, 只登记为"原书"(来源, 不可读)。
   同一文件重复导入不会产生第二条 source。导入前先过一遍**统一标准体检**(见下),
   不达标的书不进库 —— 免得跑到 parse 阶段才发现是本残书。
2. **创建译本**: 在原书卡点"创建译本"→ 配置学习档案 / 语言 / LLM / TTS → 开始备料。
   备料完成生成可阅读的"译本"; 相同参数重跑覆盖原译本, 不同参数生成多个译本。
3. **阅读**: 只能打开译本; 进度、书签、摘录都归属到具体译本。
4. **删除**: 删译本只清它自己; 删原书级联删除它的全部译本与数据。

## 源书统一标准 (S1-S6)

同一本 EPUB, 不同出版社导出的结构千差万别 —— 而解析出错时**最坏的情况不是报错, 是不
报错**: 书跑完了、界面写着"已就绪", 正文却少了 95%。所以有一套判据, 在导入时、备料
parse 阶段、和手动体检脚本三处**复用同一份定义**(`prep/aidulc_prep/core/standard.py`,
纯函数无 I/O):

| | 判据 | 不达标时 |
|---|---|---|
| S1 | EPUB 能否打开、读到 spine | 阻断 |
| S2 | 正文文件是否读得到(路径编码问题在这里露出来) | >10% 阻断, 否则警告 |
| S3 | 章/句规模合理(≥1 章 ≥50 句; 句多却只切出 1 章 = 切分失效) | 阻断 / 警告 |
| S4 | 句数分布(0 句章、>1000 句巨章无条件报; 普通离群 >20% 才报) | 警告 |
| S5 | 章节标题可用(无题占比 >20%, 或标题去重数/章数 <30% = 大量重名) | 警告 |
| S6 | 前后言(致谢/书评/预告)有没有混进正文章节 | 警告 |

阈值不是拍脑袋定的, 是**拿 10 本真实书标定**出来的 —— S4 的旧规则在 9/10 本上都报警,
等于没报, 重标之后 9 本达标 / 1 本警告(那本的章节标题在源文件里就是装饰图片, 属已
记录的不可恢复类)。

手动体检: `prep\.venv\Scripts\python.exe scripts\audit_sources.py`

## 功能亮点

- **三模式阅读器**(先答后核 / 静默正文 / 对照台 × 通篇 / 逐句跟读): 切换 `1/2/3`,
  `S` 换节奏, `J/K` 上/下句, `Enter` 核对, `T` 支撑卡片, `Ctrl+K` 命令面板。
  揭示机制按"先自己讲、再核对"设计(测试效应), 已核对的句子折叠成细痕, 跨会话记住。
- **主题**: 五套色系(陶土/青苔/海蓝/蔷薇/灰蓝 × 浅深)+ **自定义强调色**(色盘自由选,
  WCAG 亮度自动黑/白字)——全部经 WCAG AA 对比度实测(门禁校验)。
- **摘录标注**: 选中文字直接划句, 精确到词的软黄底 + 整句琥珀标, 可加备注, 跨设备随
  .aidu-data 备份/恢复。
- **阅读进度反馈**: 书库卡片显示"已读至第 X 章 · 共读 Y 分钟"; 播放位置跨会话精确恢复。
- **跟读时间轴校准**: 高亮和声音对不上时, 顶栏 ⏱ → 「高亮提前 / 高亮延后」±0.5s ±2s,
  或复位本章。**整章一起平移**, 存库下次打开还在。三条实测教训写在
  `views/reader/sync_calibrator.js` 里: 面板不出现裸的 ±ms(数值方向与观感方向天生相反,
  没人能一次按对); 做过的「自动对齐」(点出自己正听到的那一句)已删除 —— 句子常有十几秒长,
  错位小于句长时"听到的"就是"高亮的"那一句, 按句选的分辨率天生够不着; 分段锚点
  (从第 N 句起生效)也已改成整章 —— 接缝处必然把一边的句子压成零长度, 结果退回上一句
  就没有声音。
- **学习档案**: 成人/儿童/自建多档案, 每档独立讲解深度、**讲解字数上限**、**讲解触发门槛**
  (太短的句子不值得讲)、音色、语速、高亮粒度; 重跑保留原档案参数。字数上限是实测驱动的:
  没有它时讲解中位 512 字符(原文的 10.7 倍, 九成是开场白和复述常识), 加上之后同书对照
  降到 59 字符。
- **重新处理**: 一个入口改设置再重跑 —— 可重选模型**和学习档案**, 重跑范围会按"你改了
  什么"自动推导到够用的最小范围(只改讲解设置就只重跑讲解, 不动已生成的翻译和音频),
  也可以自己改。已完成/失败/**暂停**的任务都能进。
- **一键下载引擎**: 模型中心直接下载 Qwen3-4B-Instruct-2507 + Kokoro, 后台线程(不冻结 UI)+ 实时进度 +
  断点续传 + sha256 校验 + 防重复, 完成自动登记。
- **常驻词典服务**: 加载一次 LLM 模型, 多次查词复用(每次查词 5-8s → ~1s); 空闲自动回收/
  任务启动/退出时释放显存。
- **生词积累可见**: 近 14 天每日新增条形图 + 四阶段掌握度概览; .aidu-data 备份/恢复
  (生词/词典/摘录)。
- **完整闭环**: 书库(原书 + 译本层级) → 阅读准备(按批次分组, 暂停/继续/重试失败句/查看详情)
  → 译本 → 阅读 → 生词本 / 学习中心 → 主库同步（`/api/v1/sync` + 离线 Outbox）。

## 结构

```
src-tauri/  Rust 外壳 + 服务端: Tauri 桌面(备料) 与 aidulc-server(主库/网关) 同一 crate
reader/     WebView 前端: Client 书架 + 阅读器 + 学习中心 + 管理面板(#/dashboard) + 备料台
prep/       Python 侧车: 一本书跑一次的离线批处理流水线
android/    Android WebView 薄客户端 (只加载主库 reader/)
contracts/  三端共享的 JSON Schema (唯一权威; prep/aidulc_prep/schemas/ 是打包拷贝)
memory/     踩过的坑 (配置/外部集成/状态管理/错误反馈/阅读器), 改动前先读
docs/       2.1 权威规范: 00_V2_1_README.md 索引 + 01_ARCH_V2_1_BLUEPRINT.md
            ~ 07_ARCH_AND_UX_REVIEW_V2_1.md (七份)
            + V2_1_IMPLEMENTATION_STATUS.md(逐 WP 落实状态/证据)
            + V2_EXECUTION_LOG.md(追加证据) + DEPLOY_13.md(部署/回滚)
            + BASELINE.md + BOOK_WORKFLOW.md + ROADMAP.md
            + archive/(历史记录; archive/v2.0/ 是 2.1 之前的蓝图/模块计划/演进清单)
            + measurements/(实测报告与截图)
scripts/    check.ps1(全量门禁) + run.ps1(构建并启动) + sync_schema.ps1(契约同步)
            + cdp_client.mjs(零依赖 CDP) + p3_mobile_acceptance.mjs(移动端基线)
            + audit_sources.py(源书 S1-S6 批量体检)
```

## 工程纪律

这个项目的规约不是写给"应该怎样"的, 是被真实故障倒逼出来的, 都在
[CLAUDE.md](CLAUDE.md) 里, 其中三条会直接影响你改代码的方式:

- **存储所有权**: 每张表只允许一个 repo 写。跨表只读查询可以, 跨 repo **写**同一张表
  不行。两处刻意的例外(单事务级联删除、顺序迁移链)在规约里写明了原因。
- **contracts 是唯一权威**: 改 `contracts/*.schema.json` 后必须跑 `sync_schema.ps1`;
  忘了同步不会在业务代码里报错 —— 侧车会拿旧 schema 静默校验, 只有 `-Verify` 抓得到。
- **规模门禁两条**: 未登记文件 600 行硬上限; 单函数 150 行, 超标函数**总数只能降**。
  判断标准是"是不是真塞了多个不相关域", 不是行数本身 —— 登记进 `exempt` 的文件不限
  行数但**必须写明"为什么拆了更糟"**。这套是改过一次的: 旧的"每文件一个行数上限"对
  结构性增长的文件(命令注册表、迁移链)天然年年撞线, 结果门禁常年是红的、大家学会了
  不看它。**一个没人看的门禁比没有门禁更糟。**

还有一条不成文但贯穿全项目的: **先实测再下结论**。涉及外部工具/文件格式的行为, 能跑
就不要凭文档假设; 发现早先的判断和实测矛盾, 如实记录"最初以为是 A, 实测是 B"——
`memory/`、`docs/archive/GOAL_*.md`、`docs/archive/WATCH_*.md` 里保留了不少这类更正, 它们是排查同类
问题最有价值的线索。

## 环境要求

- Windows 11, Rust(stable, 2024 edition), Python 3.13(`prep/.venv`)
- NVIDIA GPU(RTX 3060 12GB 起步), CUDA 可用
- Node.js(仅前端测试需要; `reader/` 零构建步骤, 纯静态 JS/HTML/CSS)

## 首次设置

```powershell
# Python 侧车虚拟环境 (prep/setup.ps1 有完整步骤, 含 torch cu124 专用 index)
cd prep
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -e .

# 前端测试依赖
cd ..\reader
npm install
```

Rust 依赖由 `cargo` 首次构建时自动拉取, 无需额外步骤。

## 启动

```powershell
# 构建并启动 (构建失败会停下来, 避免跑旧 exe)
.\scripts\run.ps1

# 或手动: 先 cargo build --release (前端资源编译期内嵌), 再跑 exe
cd src-tauri; cargo run
```

首次运行走向导; 模型可到"模型中心"一键下载, 或点"扫描已有模型"复用本地文件。

## 测试

```powershell
.\scripts\check.ps1   # 全量门禁: 契约一致 / fmt / clippy / build / Rust 测试 /
                      # Python 测试 / 前端测试 / DOM 冒烟 / css 令牌纪律 / 对比度
```

单独跑某一层见 [CLAUDE.md](CLAUDE.md)(Rust 必须 `--test-threads=1`)。

## 主控服务端 (`aidulc-server`)

无 GPU 服务器（当前生产：`13`，内网 `:8115`）用单二进制单端口运行主库、书库、账户、
`/api/v1/*` 网关与管理面板。备料由本机 GPU 或 Colab 完成，用 Ingest Key 幂等推书，
或在网页上传 `.zip`（管理员）。

```bash
docker compose up -d --build
# 默认监听 0.0.0.0:8115；13 实机：/opt/aidulc/data:/data，/mnt/14t/aidulc/books:/data/books
```

- **登录**：`#/login` 选择成员 + 口令/PIN（账户由管理员在 `#/dashboard` 创建；六位配对码已退役）。
- **推书**：管理员在「我的 → 制片密钥」签发 Ingest Key（明文只显示一次），填到备料电脑；
  备料台 `PUT /api/v1/books/:origin` 幂等推送。
- **权限**：`/api/v1/admin/*` 仅 admin；读者拿不到管理面板模块，知道书 ID 也读不到不可见书。
- **同步**：Client 学习数据走 `/api/v1/sync` + IndexedDB Outbox；离线书包按账户命名空间缓存。
- **内网优先**：默认只在 Tailscale/家庭内网监听；如需反代，设 `AIDULC_TRUST_PROXY=1`
  （Cookie `Secure` 按 `X-Forwarded-Proto` 自动加），并在反代层做 HTTPS。
- **设备吊销**：管理面板「设备与令牌」吊销后下一次请求即 401，其他设备不受影响。
- **升级/回滚**：见 [docs/DEPLOY_13.md](docs/DEPLOY_13.md)（停容器备份数据、保留旧镜像 tag）。

2.1 架构蓝图见 [docs/01_ARCH_V2_1_BLUEPRINT.md](docs/01_ARCH_V2_1_BLUEPRINT.md)，
逐 WP 落实状态见 [docs/V2_1_IMPLEMENTATION_STATUS.md](docs/V2_1_IMPLEMENTATION_STATUS.md)，
执行记录见 [docs/V2_EXECUTION_LOG.md](docs/V2_EXECUTION_LOG.md)，
2.0 的物理分体底座见 [docs/archive/v2.0/ARCH_V2_JELLYFIN.md](docs/archive/v2.0/ARCH_V2_JELLYFIN.md)。
