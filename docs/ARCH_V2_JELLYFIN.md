# Aidulc 2.0 分体软件架构规范（Jellyfin 模式 · 代码级审查定稿版）

> **状态**：2026-11-29 深度代码审查定稿（取代过渡期文档 [UPDATE_2026-11-29_MODULAR_ARCH.md](UPDATE_2026-11-29_MODULAR_ARCH.md) 与 `MODULES_AND_DATA_2026-11-29.md`）。
> **本文是冻结的蓝图**，只描述"拆成什么、数据长什么样"；**实施状态不在这里更新**：
> 已落地见 [V2_EXECUTION_LOG.md](V2_EXECUTION_LOG.md)，下一步见 [V2_EVOLUTION_PLAN.md](V2_EVOLUTION_PLAN.md)。
>
> **当前实现快照（2026-12-01）**：schema `v42`（v41 账户化 + v42 catalog 物化列）；`13`
> 已部署新版并通过真机验证；21 个模块/57 WP 的当前状态见 [V2_MODULE_PLANS.md](V2_MODULE_PLANS.md)
> 顶部「实施状态总表」。iPhone Safari/PWA 矩阵按用户决定暂缓。
> 文档分工：蓝图（本文件，冻结）→ 执行记录（追加）→ 进化计划（活文档）。
> **设计母型**：对标 **Jellyfin / Audiobookshelf** 的成熟分体模型 —— **一个单端口主控服务端（内置管理员控制台） + 多端纯净阅读/学习 Client（按账户拉取与回传） + 物理独立的制片备料端（Windows GPU / Colab）**。
> **网络前提**：全节点运行在 **Tailscale 内网**（本机、`13` 服务器、手机、平板全内网直通），暂不暴露公网。（香港节点仅存历史同步 KV，待退役，不在主链路上。）

---

## 一、架构总纲：三大物理边界，职责零交叉

旧版混乱的根源，是把「制片备料」「书库与账户管理」「日常精读」「跨端背单词」全塞进同一个单体壳里靠开关东藏西露，同时又把背单词单独拆去香港 CF Worker，导致**两套数据库、两套同步、无真实账户隔离**。

2.0 版本彻底拆为以下三个独立边界：

```mermaid
flowchart TB
    subgraph STUDIO["① 独立制片端 Prep Studio（纯生产 · 不存任何个人阅读与生词数据）"]
        WIN_GPU["Windows 本机制片台 (3060 GPU)<br/>拖入原书 → S1-S6 体检 → 跑书包 → 试听预览"]
        COLAB["Colab 云端制片器<br/>无本地 GPU 时跑同一套 prep 流水线"]
    end

    subgraph HUB["② 主控服务端 aidulc-server（部署于 13 或香港节点 · 单端口 :8115 · 唯一主库）"]
        DB[("SQLite 唯一真相源 (/data/data.db)<br/>账户与权限 · 书目元数据 · 阅读状态 · 词汇 SRS · 精读笔记 · 同步墓碑")]
        PACKS[("成品书包仓 (/data/books → 13:/mnt/14t)<br/>bookpack.json + Opus + iOS AAC 缓存")]
        DASH["主控管理面板 (#/dashboard · 仅 admin 账户可见)<br/>书库与语言标签 · 用户账户 · 制片密钥 · 全局 AI 与词典 · 热备与迁移"]
        API["统一网关 (/api/v1/*)<br/>账户会话鉴权 · 按语言下发书单 · 流式/整包下载 · 增量同步 · AI 代调"]
        DASH <--> DB & PACKS
        API <--> DB & PACKS
    end

    subgraph CLIENT["③ 多端纯净 Client（电脑 / 平板 / 手机 Web & PWA · 13 默认前端）"]
        AUTH["账户登录页 (#/login)<br/>Jellyfin 式头像选人 + 密码/PIN"]
        READ_MOD["阅读域（读归读）<br/>纯净书架（拉书单/按需缓存整本） → 三模式精读与跟读"]
        STUDY_MOD["独立学习域（学归学 · #/study）<br/>词汇 SRS 复习 + 跨书语料笔记库（短语俚语 / 金句 / 语法 / 母语用法）"]
        LOCAL_CACHE["设备本地存储 (IndexedDB)<br/>学习库全量常驻离线 + 选定书包离线包 + 待回传 Outbox 队列<br/>注: 内网 plain http 不是安全上下文, 不用 SW/Cache Storage"]
        AUTH --> READ_MOD & STUDY_MOD
        READ_MOD -.->|"划句/查词一键沉淀"| STUDY_MOD
        READ_MOD & STUDY_MOD <--> LOCAL_CACHE
    end

    WIN_GPU -- "PUT /api/v1/books/:origin (Ingest Key)" --> API
    COLAB -- "PUT /api/v1/books/:origin (Ingest Key)" --> API
    API <==>|"拉取书单/离线包 · 回传进度/SRS/笔记"| CLIENT
```

### 一句话职责铁律
- **主控（Server + `#/dashboard`）**：管**人**（账户/密码/语言标签权限）、管**书**（入库/标签/删改/音频转码）、管**全局底座**（在线 AI Key 代调、基础词典、备份）。
- **客户端（Client）**：只认**当前登录账户**。前半场**「读」**（拉书单 → 在线流式或下载离线包精读），后半场**「学」**（独立学习模块复习生词、短语俚语、金句与语法笔记，离线可用、联网回传），**界面里零备料、零服务器管理概念**。
- **制片端（Prep Studio / Colab）**：只管把 EPUB/PDF/TXT 炼成标准 `.zip` 书包推上主控，**绝不产生个人阅读进度或生词本**。

---

## 二、深度代码审查：补齐的 14 项逻辑缺失与隐蔽盲区

对照现有 `src-tauri/src/` 与 `reader/` 源码逐文件核查后，初版构想存在以下 **14 处真实逻辑漏洞或未考虑到的工程盲区**，已全部纳入本规范根治：

### A. 多账户隔离与权限串号类（4 项）

| # | 现有源码真实病灶 | 不修会导致什么后果 | 2.0 根治方案 |
|---|---|---|---|
| **G1** | `dispatch_read.rs:123` 打开书时直接写全局 `editions.last_opened_at`，书架「继续阅读」按它排序 | **全家串书**：A 账号刚点开某本书，B 账号刷新书架「继续阅读」顺序跟着变 | 阅读行为严禁写 `editions` 表；在 `reading_state` 补 `last_opened_at`，每个账户只排自己读过的书 |
| **G2** | 服务端 25 处命令均写 `arg_opt_str(args, "userId").unwrap_or("me")`；`transfer_service.rs:42` 备份硬编码 `'me'` | 前端漏传或篡改 `userId` 即读写他人数据；给非 `'me'` 账号导词库会全部错灌进 `'me'` | 服务端所有个人接口**强制忽略请求参数里的 `userId`**，统一从登录态 `Session` 取 `user_id`；导入导出函数显式收 `target_user_id` |
| **G3** | `acl.rs:87` 允许任何阅读端修改全局 `timing_offsets` 时间轴表（无 `user_id`） | 某人在延迟大的蓝牙耳机上调了 `+1.5s`，家里其他人用有线耳机看同一章全部音画错位 | 拆成两层：**书包内在偏差**仅管理员可存服务端；**当前设备/耳机蓝牙延迟**存客户端本机 `localStorage`，互不干扰 |
| **G4** | `acl.rs:205` 禁止推书密钥读取任何书目列表 | 制片台/Colab 变“瞎子”，跑完几小时才发现服务器上早就有这本书的同译本 | `ingest` 制片密钥开放只读 `GET /api/v1/books/manifest`（仅含书名/语种/标签/sha256，**不含任何用户学习数据**），制片前即可查重 |

### B. 多语种（语言标签）断链类（3 项）

| # | 现有源码真实病灶 | 不修会导致什么后果 | 2.0 根治方案 |
|---|---|---|---|
| **G5** | `vocab_repo.rs:40` 与 `dict_repo.rs:35` 主键为 `{user}:default:{lemma}`，无语种列；`bridge.js:123` 发音写死 `en-US` | 学多门外语时同形异义词（如法语 `chat`=猫 vs 英语 `chat`=聊天）**直接撞键覆盖**；复习队列多语种混杂，发音全念成美式英语 | `vocab`、`dictionary`、`highlights` 全部补齐 `lang` 列（存量回填 `'en'`），主键升级为 `{user}:{lang}:{lemma}`；学习中心支持按账户语言标签一键切轨，TTS 按 `lang` 选语音 |
| **G6** | `dispatch_dict.rs:47` 查词无条件先查英文 ECDICT；`online_client.rs:51` 硬编码 `"你是英语精读词典"` | 看法语/西语书查 `pain`（面包）或 `sin`（没有），直接命中英文 ECDICT 返回“疼痛/罪恶”误人子弟 | 查词接口必传书籍 `source_lang` 与用户 `target_lang`；`dict_base` 按 `lang` 匹配词典源，在线 AI 提示词按 `(source_lang, target_lang)` 动态生成 |
| **G7** | `v1_books.rs:312` 推书入库硬编码 `"en".into(), "zh-CN".into()`，且无分类标签通道 | 制片台跑出非英语书推上去全变英语，分级/少儿标签每次重推丢失 | `bookpack.json`（可选字段兼容 v1）与推书头支持 `sourceLanguage / targetLanguage / tags`；服务端优先取包内声明，管理台手工打的标签在同书重推时自动保留合并 |

### C. 多设备离线「拉取 ↔ 回传」一致性类（4 项）

| # | 现有源码真实病灶 | 不修会导致什么后果 | 2.0 根治方案 |
|---|---|---|---|
| **G8** | `reading_repo.rs` 整行覆盖，结构体无 `updated_at`；时长靠 `新总计 - 旧总计` 算增量 | 平板离线读 20 分钟、手机在线读 30 分钟后平板回传：**要么覆盖丢掉手机进度与跨章书签，要么时长差为负导致离线 20 分钟归零** | 拆解合并粒度：① **阅读位置**按客户端实际翻页时间 `position_updated_at` 取最新；② **书签与已核对句**按章做集合合并；③ **阅读时长**改为上报幂等增量账单 `(session_id, day, book_key, delta_ms)` 累加 |
| **G9** | `vocab_repo::remove` 与 `highlights_repo::remove` 均为物理 `DELETE`，无删除记录 | 手机删掉简单词或剔除 200 个高频词后，离线 iPad 联网同步既删不掉本地词，还可能把旧词重新推回服务器“诈尸” | 新增轻量墓碑表 `sync_tombstones (user_id, entity_type, entity_key, deleted_at)`；`/api/v1/sync` 下发墓碑清本地缓存，且拒绝早于 `deleted_at` 的旧离线写入 |
| **G10** | 书包重推替换后客户端不知道本地离线包已过期；重跑分词若句序微调，旧笔记 `sentence_index` 错位 | 离线端一直播旧音频；点笔记跳回原书跳到错误句子 | 书单带 `content_sha256`，不一致时书架提示「译本已更新 · 点此刷新离线包」；笔记回跳采用**先在章内精确匹配 `selected_text`，未命中再回退 `sentence_index`** |
| **G11** | 未区分「学习数据」与「大体积音频书包」的离线策略；iOS Safari < 18.4 不支持 `.opus` | 全量自动下书会撑爆手机浏览器配额；iOS 若离线拉了 `.opus` 飞行模式下静音 | **分级离线策略**：① 生词+笔记体积小（~MB），登录后**默认全量静默缓存至 IndexedDB**，断网随时背词刷笔记；② 书包（~45MB/本）在书架点「离线下载」按需缓存，且根据客户端解码探测自动拉 `.opus` 或服务端转好的 `.m4a`（AAC），读完可一键「仅清本机缓存」 |

### D. 学习闭环、存储与 Tailscale 运维防呆类（3 项）

| # | 现有源码真实病灶 | 不修会导致什么后果 | 2.0 根治方案 |
|---|---|---|---|
| **G12** | `library_asset_service::delete_edition` 删书时在同一事务里 `DELETE FROM highlights` | **灾难级误删**：管理员从书架撤下一本读完的旧书，所有成员在这本书里整理进【学习中心】的金句、短语、语法笔记瞬间被清空 | **彻底解除删书对 `highlights`（学习笔记）和 `vocab` 的级联删除**！笔记表冗余保存 `book_title`、`selected_text`、`translation` 快照，原书删除后学习卡片依然完整可用 |
| **G13** | 现摘录只有 `selected_text + note`，阅读时手机打字极痛苦，且 `online_client.rs:73` 单句精讲未接线 | 用户懒得手敲语法/俚语总结，【学习】模块沦为空壳收藏夹 | 阅读器选词/选句提供**一键分类入库**（`短语俚语` / `金句表达` / `语法用法` / `笔记`），自动带入原句、译文与备料讲解；可选点「AI 深挖母语用法」由服务端代调生成结构化卡片；学习页内置**遮盖自测/看中回译模式** |
| **G14** | `docker-compose.yml` 把书包全放系统盘 `/opt`；内网 HTTP 下 Cookie 易踩 `Secure` 坑；无管理员忘密码自救口 | `13` 的 65GB 系统盘装满而 13TB `/mnt/14t` 闲置；iOS PWA 常掉登录；忘密码只能删库 | ① 双卷挂载：`/data`（SSD 存 `data.db`）+ `/books`（挂 `/mnt/14t` 存书包与转码）；② 登录同时支持 Cookie 与 `Bearer` 持久化令牌；③ 全部媒体走相对路径（兼容局域网 IP 与 Tailscale IP 混用）；④ 提供 `aidulc-server reset-admin` CLI 应急重置口令与 SQLite `VACUUM INTO` 在线热备 |

---

## 三、代码与目录结构划分（物理清晰，单文件守规模门禁）

严格遵守仓库既有约束（未豁免文件 ≤ 600 行、单函数 ≤ 150 行、每张表唯一 Repo 写者、`contracts/` 唯一契约源）：

```text
aidulc/
├── contracts/                      # 跨端唯一权威 Schema
│   ├── bookpack.schema.json        # 成品书包契约（补可选 sourceLanguage/targetLanguage/tags）
│   ├── api_v2_sync.schema.json     # 新增：Client 书单、离线包清单与增量同步契约
│   ├── job_request.schema.json     # 制片任务契约
│   └── progress.schema.json
│
├── src-tauri/                      # Rust 核心（编译产物一分为二，共享纯业务层）
│   └── src/
│       ├── bin/aidulc_server.rs    # 【主控服务端入口】(:8115 + reset-admin 等运维子命令)
│       ├── main.rs                 # 【Windows 独立制片台入口】(Prep Studio Tauri 壳)
│       ├── domain/                 # 纯逻辑无 IO：srs / sync_merge(新增多端合并) / bookpack / auth_hash
│       ├── store/                  # SQLite 存储层（严守每表唯一写者）
│       │   ├── users_repo.rs       # 真实账户 (username/password_hash/role/languages/allowed_tags)
│       │   ├── sessions_repo.rs    # 新增：用户登录会话与制片 Ingest Key (取代模糊的 api_tokens)
│       │   ├── sync_tombstones_repo.rs # 新增：删除墓碑唯一写者
│       │   ├── reading_sessions_repo.rs # 新增：离线阅读时长幂等账本唯一写者
│       │   ├── editions_repo.rs    # 书包元数据 + 语言与分类 tags
│       │   ├── reading_repo.rs     # 按账户阅读位置(含 position_updated_at/last_opened_at)/书签/核对
│       │   ├── vocab_repo.rs       # 生词 SRS（主键含 lang 语种隔离）
│       │   ├── highlights_repo.rs  # 跨书语料笔记（category: idiom/quote/grammar/note + 快照）
│       │   └── ...                 # 其余既有单表 repo
│       ├── application/            # 用例编排：sync_v2_service / catalog_service / study_service / ...
│       ├── server/                 # 主控 HTTP 网关（不再信任任何客户端传入的 userId）
│       │   ├── auth_session.rs     # 账户登录/登出/首次建管/Ingest Key 中间件
│       │   ├── v1_catalog.rs       # 书单拉取（按账户语言与标签过滤）+ 整书离线包清单
│       │   ├── v1_sync.rs          # 统一增量拉取与回传（进度 + 生词 SRS + 语料笔记 + 墓碑）
│       │   ├── v1_study.rs         # 在线查词（多语种感知）+ 单句/短语 AI 精析入库
│       │   ├── v1_admin.rs         # #/dashboard 专属管理 API（账户/书库标签/密钥/词典/热备/迁移）
│       │   └── v1_books.rs         # 制片端幂等推书与公开查重摘要
│       └── commands/               # 仅服务 Windows 本机制片台 IPC
│
├── reader/                         # Web 前端（按角色清晰拆包，按需懒加载）
│   ├── core/                       # 零 DOM 纯逻辑（含 sync_outbox_core.js / study_filter.js，配 vitest）
│   ├── services/
│   │   ├── auth_client.js          # 登录态、Bearer/Cookie 管理、当前账户上下文
│   │   ├── offline_store.js        # IndexedDB (学习库常驻 + Outbox 队列 + 离线书包与音频; 不用 SW/Cache)
│   │   └── sync_engine.js          # 自动/手动拉取与回传调度器
│   └── views/
│       ├── auth/                   # 登录页（Jellyfin 头像卡 + PIN/密码）& 空库管理员初始化页
│       ├── bookshelf_view.js       # 【Client】纯净书架（语种筛选 + 离线缓存下载/清理 + 继续阅读）
│       ├── reader/                 # 【Client】三模式阅读器（新增选句一键存短语/金句/语法笔记）
│       ├── study/                  # 【Client】独立「学习」模块 (#/study)
│       │   ├── study_view.js       # 顶层容器（语种切换胶囊 + 「词汇复习」/「语料笔记」双分栏）
│       │   ├── vocab_panel.js      # SM-2 队列、背词专注模式、词频剔除/打散、Anki 导出
│       │   └── notes_panel.js      # 短语俚语/金句/语法/笔记卡片流、遮盖回译自测、一键回跳原书
│       ├── dashboard/              # 【主控面板】(#/dashboard · 仅 admin 角色加载)
│       │   ├── dashboard_view.js   # 独立管理壳（左上角「返回阅读器」）
│       │   ├── books_mgr.js        # 书包上传、语种与分级标签编辑、音频状态、安全删除
│       │   ├── users_mgr.js        # 账户增删改、重置密码/PIN、分配语言标签与书库白名单
│       │   ├── ingest_mgr.js       # 制片台/Colab 推书密钥签发与吊销
│       │   ├── ai_dict_mgr.js      # 全局在线 AI 配置、ECDICT/多语种词典源管理
│       │   └── backup_mgr.js       # SQLite 在线热备下载、旧 .aidu-data / 旧云端词库迁入指定账户
│       └── prep/                   # 【仅 Windows 制片台挂载】原书体检、GPU 队列、预览、带标签推书
│
├── prep/                           # Python 离线制片流水线（保持纯文件契约，零数据库耦合）
└── colab/aidulc_prep_colab.ipynb   # Colab 云端制片脚本（对齐查重与带语种/标签推书）
```

---

## 四、数据模型与 Schema `v41` 精确定义

延续 `CLAUDE.md` 铁律：**每张表仅允许唯一 Repo 写入**；所有存量数据在 `v41` 迁移中自动无损平滑升级。

### 1. `users`（真实账户表 · 唯一写者 `users_repo.rs`）
| 字段 | 类型 | 说明 |
|---|---|---|
| `id` | `TEXT PK` | 稳定内部 ID（存量 `'me'` 原样保留，历史数据零搬移） |
| `username` | `TEXT UNIQUE` | 登录账号名（存量 `'me'` 默认初始化为 `'admin'`，可在后台改） |
| `name` | `TEXT` | 界面显示昵称（如“我”、“宝贝”） |
| `password_hash` | `TEXT` | `pbkdf2/sha256 + 随机盐`；空串仅在首次启动尚未完成管理员设密时短暂存在（内网亦允许管理员显式为幼儿账号开启“点击头像免输 PIN”开关 `pin_less = 1`） |
| `role` | `TEXT` | `'admin'`（可进 `#/dashboard`）\| `'user'`（仅纯净 Client） |
| `languages` | `TEXT(JSON)` | 该账户学习的源语言列表，默认 `["en"]`（如 `["en","ja"]`） |
| `target_lang` | `TEXT` | 释义/翻译母语，默认 `'zh-CN'` |
| `allowed_tags` | `TEXT(JSON)` | 书库可见标签白名单：`[]` 表示可见该语种全部书；非空如 `["儿童","分级A1"]` 则只下发命中标签的书包 |

### 2. `editions`（成品书包表扩展 · 唯一写者 `editions_repo.rs`）
- 新增 `tags TEXT NOT NULL DEFAULT '[]'`：分类/分级标签 JSON 数组。
- 新增 `author TEXT NOT NULL DEFAULT ''` 与 `pack_size_bytes INTEGER NOT NULL DEFAULT 0`（供客户端下载离线包前预知体积）。
- 废弃在阅读行为中修改 `editions.last_opened_at` 的做法，确保书库表只由主控和推书流写入。

### 3. `highlights` 升级为跨书精读语料笔记（唯一写者 `highlights_repo.rs`）
在保留原有 `id, user_id, book_key, chapter, sentence_index, selected_text, note, start_seg, end_seg, kind, created_at, updated_at` 基础上扩展：
| 新增字段 | 类型 | 说明 |
|---|---|---|
| `lang` | `TEXT` | 语种代码（如 `'en'`），默认从所属书 `source_language` 继承 |
| `category` | `TEXT` | `'idiom'`（短语/俚语）\| `'quote'`（金句/地道表达）\| `'grammar'`（语法/母语用法）\| `'note'`（普通摘录笔记） |
| `context_sentence` | `TEXT` | 所在完整原句快照（选词/选短语时保留整句语境） |
| `translation` | `TEXT` | 原句参考译文快照 |
| `explanation` | `TEXT` | 语法/短语用法解析（可一键带入书包已有讲解，或服务端 AI 精析结果，用户可二次编辑） |
| `book_title` | `TEXT` | 书名快照（即使未来书包从服务器删除，学习卡片依然完整显示出处） |
| `srs_stage` / `next_review` | `TEXT / INT` | 可选：把高价值短语/语法卡加入复习轮询（默认 `'none'` 不强制进队列，点「加入复习」即激活） |

### 4. 多语种词汇与同步支撑表
- **`vocab` & `dictionary`**：新增 `lang TEXT NOT NULL DEFAULT 'en'`，主键格式规范为 `{user_id}:{lang}:{lemma}`（迁移自动把旧 `me:default:word` 转为 `me:en:word`；兼容读取）。
- **`reading_state`**：新增 `position_updated_at INTEGER` 与 `last_opened_at INTEGER`。
- **`reading_sessions`（新增 · 唯一写者 `reading_sessions_repo.rs`）**：`(session_id TEXT PK, user_id TEXT, book_key TEXT, day INTEGER, delta_ms INTEGER, created_at INTEGER)` —— 幂等接收多设备离线阅读时长账单并累加进 `reading_daily`。
- **`sync_tombstones`（新增 · 唯一写者 `sync_tombstones_repo.rs`）**：`(user_id TEXT, entity_type TEXT, entity_key TEXT, deleted_at INTEGER, PRIMARY KEY(user_id, entity_type, entity_key))` —— 记录生词与语料笔记删除墓碑，保留 90 天定期清理。

---

## 五、多设备「拉取 → 离线使用 → 回传」状态机与冲突裁决

这是保证你在电脑、平板、手机任意切换、甚至断网背完单词再连回内网时**绝不丢数据、绝不乱进度**的核心机制：

```mermaid
sequenceDiagram
    participant C as 设备 Client (手机/平板/电脑)
    participant L as 本地存储 (IndexedDB + Outbox)
    participant S as 主控服务端 (13 / 香港节点)

    Note over C,S: 1. 登录与日常启动
    C->>S: GET /api/v1/catalog & GET /api/v1/sync?since=last_cursor
    S-->>C: 返回过滤后的书单 + 增量变更(进度/生词/笔记/删除墓碑) + server_time
    C->>L: 合并写入本地 IndexedDB，推进 last_cursor = server_time

    Note over C,L: 2. 阅读或背单词（在线 / 断网离线完全同构）
    C->>L: 翻页/打分/收短语/删词 → 立即更新本地视图并追加 Outbox 队列
    alt 当前内网可达
        L->>S: POST /api/v1/sync (批量提交 Outbox)
        S-->>L: 按字段级规则幂等合并，返回确认与最新增量
        L->>L: 清空已确认 Outbox
    else 地铁 / 飞机离线
        L-->>C: 顶栏显示低调「离线 · N 项待回传」，继续流畅看缓存书、背单词
        Note over L,S: 回到内网 / 打开页面自动唤醒重传
        L->>S: POST /api/v1/sync
    end
```

### 字段级冲突合并规则（杜绝粗暴整包覆盖）
1. **阅读位置（`chapter, position_ms`）**：比较客户端记录的 `position_updated_at`，谁是最后一次真实阅读操作就停在哪；若换设备打开某书发现云端位置比本机缓存新，自动跳至最新句并轻提示。
2. **书签与已核对句（`bookmarks, verified`）**：按章内句号集合做合并；新增取并集，显式删除带时间戳移除。
3. **阅读时长（`reading_sessions`）**：每段阅读生成唯一 `session_id` 上报增量毫秒数，`INSERT OR IGNORE` 幂等入账，多设备同时离线阅读时长精确相加。
4. **生词 SRS（`vocab`）**：比较 `updated_at`；时间戳更新者胜出（同毫秒极端情况取 `reviews` 次数大者）；若存在晚于 `updated_at` 的 `sync_tombstones` 墓碑，则忽略旧写入。
5. **语料笔记（`highlights`）**：每条笔记独立 UUID，按 `updated_at` LWW 合并；删除写入 `sync_tombstones` 通知全端同步移除。

---

## 六、独立「学习（Study）」模块产品与交互闭环

彻底践行 **「读归读，学归学」**：

1. **阅读中零打断采集（Reader → Study）**：
   - **查词即收生词**：点词查释义（本地个人缓存 → 同语种基础词典 → 服务端在线 AI 代调），一键加入当前语种生词本，自动附带原句与精确位置。
   - **划句/点讲解一键收语料**：选中短语或打开句子支撑卡时，弹出轻量四分类快捷条：**`收短语/俚语` · `收金句` · `记语法/母语用法` · `写批注`**。自动填入原句、中文译文与该句已有的备料讲解；若遇到备料没讲透的俚语，点 **「✨ AI 精析用法」** 由服务端实时剖析地道语感并写入卡片。
2. **独立学习中心（`#/study`）双引擎**：
   - **顶部**：若当前账户配置了多门语言（如 `EN / JA`），显示语种切换胶囊；只有一门语言时自动隐藏，保持极致清爽。
   - **Tab 1 — 词汇复习（SRS）**：今日待背队列卡（一键进全屏专注翻卡复习）+ 全词表检索、掌握度四阶段分布、一键剔除高频简单词、积压打散、导出 Anki CSV。
   - **Tab 2 — 语料与笔记库（Idioms · Quotes · Grammar · Notes）**：
     - 顶部按 `全部 | 短语俚语 | 金句表达 | 语法母语 | 随笔` + 按来源书籍/自定义标签秒级过滤。
     - **主动回忆模式（防吃灰设计）**：除列表浏览外，支持点「卡片自测」——先只看**中文意思或挖空后的原句**，脑中造句/回忆地道表达后再翻开核对原文与语法解析，真正把读过的书变成自己的表达能力；任何卡片点出处一键跳回原书原章原句（原书若已删仍可正常复习卡片）。

---

## 七、统一 HTTP API 契约清单（`/api/v1/*`）

| 路由 | 权限 | 用途 |
|---|---|---|
| `GET /api/v1/bootstrap` | 公开 | 返回服务器状态：`initialized`(是否已建管理员)、可选登录成员公开列表（头像/昵称/是否免PIN，供 Jellyfin 式选人登录页渲染） |
| `POST /api/v1/auth/setup` | 仅未初始化时 | 首次启动创建首个 `admin` 管理员账户（一旦存在管理员即永久关闭返回 403） |
| `POST /api/v1/auth/login` / `logout` | 公开 / 登录态 | 账号 + 密码/PIN 登录，签发长期 Session（同时返回 Cookie 与 Bearer Token） |
| `GET /api/v1/me` / `PATCH /api/v1/me` | 登录用户 | 获取当前账户信息、语言标签与阅读器外观设置；修改个人密码/PIN 或阅读偏好 |
| `GET /api/v1/catalog` | 登录用户 | 拉取经当前账户 `languages` + `allowed_tags` 过滤后的书单（含封面、体积、`content_sha256`、`aac_status` 及该账户阅读进度） |
| `GET /api/v1/books/:id/bundle` | 登录用户 | 获取整本书离线缓存清单（`bookpack.json` + 适配当前设备的音频文件 URL 列表；含根封面 / `audio_aac` / 每项 `required`） |
| `GET /api/v1/books/:id` | 登录用户 | 单书详情（显式 DTO，不含 `pack_dir` 等内部字段；不可见统一 404） |
| `GET /api/v1/sync` / `POST /api/v1/sync` | 登录用户 | 多设备统一增量拉取（`?since=`）与离线 Outbox 批量回传（进度 + 时长账单 + 生词 + 语料笔记 + 墓碑） |
| `POST /api/v1/dict/lookup` | 登录用户 | 多语种感知查词（个人词典 → 同语种基底词典 → 服务端在线 AI 代调） |
| `POST /api/v1/study/analyze` | 登录用户 | 阅读中对选中短语/句子调服务端 AI 深挖俚语、语法或母语用法 |
| `GET /api/v1/books/manifest` | `ingest` / `admin` | 供 Windows 制片台与 Colab 查重已存在书目摘要（不含任何用户个人数据） |
| `PUT /api/v1/books/:origin_id` | `ingest` / `admin` | 幂等上传/更新成品书包（支持携带 `sourceLanguage`、`targetLanguage`、`tags`） |
| `/api/v1/admin/*` | **仅 `admin`** | `#/dashboard` 专用：用户 CRUD 与重置 PIN、书库标签编辑/删除、`book-tags` 词表与 `books/batch-tags` 批量标签、`admin/storage` 存储用量、制片密钥、AI 与词典源配置、SQLite 热备下载、旧数据导入指定账户 |

---

## 八、Tailscale 全内网安全、存储与部署设计

1. **安全模型恰到好处（不冗余、不裸奔）**：
   - **网络层**：`13` 或香港服务器仅在 Tailscale 内网（及家庭局域网）监听访问，不做公网暴露，省去反向代理 IP 猜测、图形验证码等公网包袱。
   - **应用层**：
     - 账户间严格靠服务端 `Session -> user_id` 隔离，孩子号改不了大人的生词和进度，也进不去 `#/dashboard`。
     - 在线 AI API Key 仅存服务端 `0600` 凭据文件，客户端与制片台永不接触明文 Key。
     - 应急防锁死：容器内执行 `aidulc-server reset-admin <new_password>` 即可本地重置管理员口令。
2. **`13` 服务器推荐挂载结构（SSD 跑库 + 14T 大盘存书）**：
   ```yaml
   volumes:
     - /opt/aidulc/data:/data              # SSD：data.db + secrets.json + 日志（随机读写极快）
     - /mnt/14t/aidulc/books:/data/books    # 大容量盘：成品书包与 AAC 转码缓存
   environment:
     - AIDULC_DATA_DIR=/data
     - AIDULC_OUT=/data/books
   ```
3. **无损数据继承与旧 `cloud/worker` 退役路径**：
   - 现有 `data.db` 打开自动升 `v41`：原默认 `'me'` 账户的所有阅读进度、生词、摘录、个人词典 **100% 原地保留**并成为首个管理员账户。
   - `#/dashboard → 备份与迁移` 内置「导入 `.aidu-data` / 从旧同步地址拉回词库」工具，可选择导入到任意指定账户名下，一次性收编历史资产后即可关停旧香港 KV 服务。

---

## 九、四阶段实施路线图与验收标准（DoD）

> 本节是开工前的计划，已全部落地，逐项见 [V2_EXECUTION_LOG.md](V2_EXECUTION_LOG.md)；
> 后续工作见 [V2_EVOLUTION_PLAN.md](V2_EVOLUTION_PLAN.md)（P0–P3）。正文保留不动以备追溯。

### 阶段 1：数据库 `v41` 与主控服务端核心重构（已落地）
- [x] 完成 `v41` 迁移（`users` 账户化、`editions.tags`、`highlights` 语料字段、`vocab/dictionary` 补 `lang`、`reading_sessions`、`sync_tombstones`），存量库升级单测全绿。
- [x] 落地 `server/auth.rs` + `auth_http.rs`、`v1_catalog.rs`、`v1_sync.rs`、`v1_study.rs`、`v1_admin.rs`；清除服务端信任客户端 `userId` 的旧逻辑与删书级联删笔记的危险路径。
- [x] 补齐多账户隔离、多端离线时长累加、删除墓碑不复活、多语种查词不串英文 ECDICT 的服务端集成测试。

### 阶段 2：多端纯净 Client 与独立「学习（Study）」模块落地（已落地）
- [x] 实现 Jellyfin 式 `#/login` 选人登录页与首次空库建管理员引导；移除顶栏旧成员增删下拉框。
- [x] 重构 Client 导航为 **`书架 · 学习 · 个人菜单`**；书架支持语种自动匹配与单本书「离线下载 / 更新提示 / 释放本机缓存」（自动适配 Opus / iOS AAC）。
- [x] 阅读器支持选句/选短语一键归入「短语俚语 / 金句 / 语法用法 / 笔记」并可选调服务端 AI 精析；设备音频延迟独立存本地。
- [x] 完成 `#/study`（词汇 SRS + 跨书语料笔记筛选、卡片遮盖自测、一键回跳原书）及 IndexedDB Outbox 离线同步引擎。

### 阶段 3：管理员控制台（`#/dashboard`）与独立制片台（`Prep Studio`）定型（已落地）
- [x] 完成 `#/dashboard` 管理面板（书库与标签、账户与语言权限、制片密钥、全局 AI 与词典、热备与指定账户导入），非 `admin` 访问后端 403 + 前端重定向。
- [x] Windows Tauri 桌面端收敛为 `Prep Studio`（原书体检 → GPU 备料 → 预览 → 查重并带语种/标签一键推书），剥离桌面个人生词本挂载与旧同步页概念；Colab 对齐见进化计划 P0。

### 阶段 4：全量门禁、文档归档与部署验收（已落地）
- [x] 更新 `contracts/` 并通过 `.\scripts\sync_schema.ps1 -Verify` 与 `.\scripts\check.ps1` 全套门禁。
- [x] 将过渡期旧文档归入 `docs/archive/`，同步更新 `CLAUDE.md`（存储所有权表）与 `README.md`。
- [x] 13 实机部署验证（2026-12-01：schema **v42**、账户隔离、离线回传、真机书架/我的/阅读器），见执行记录与 [DEPLOY_13.md](DEPLOY_13.md)。

### 明确「本轮不做」的边界
1. **不做公网暴露防护体系**（图形验证码、邮件找回密码、公网 WAF/反代 IP 封禁）：依托 Tailscale 全内网天然加密隔离，忘密码走管理员控制台或容器 CLI 重置。
2. **不拆多端口或多容器微服务**：主控与内置 Web Client 共用单二进制单端口，运维备份极简。
3. **不新开原生 iOS 壳仓库**：iOS 走 Safari/PWA（矩阵按用户决定暂缓）；Android 已有 `android/` 薄壳（WebView 只加载主库 `reader/`，不复制业务代码），`/api/v1/*` 标准接口随时可供未来原生客户端直接接入。
