<!-- 由 aidulc-v2.1.4-docs 设计包 (docx) 原样转换, 是 2.1 的权威规范。
     改动规则见 docs/05_IMPLEMENTATION_WBS_V2_1.md; 视觉稿在 design/mockups/。 -->

# Aidulc 2.1 架构总蓝图与 2.0 成熟度诊断
版本：v2.1.4（2026-12-01 终版定稿 · 纯词库 + 暖纸陶土五色系） 替代关系：本套 2.1 文档体系（01～07）在保留 ARCH_V2_JELLYFIN.md 物理分体底座的基础上，正式升级为 Aidulc 2.1 唯一权威架构与设计规范；原 V2_MODULE_PLANS.md 与 V2_EVOLUTION_PLAN.md 归档至 docs/archive/v2.0/。 文档体系全景（全套 7 份，除代码外全部就绪，可供小模型直接按图施工）：
01_ARCH_V2_1_BLUEPRINT.md（本文件）—— 2.0 诊断、2.1 四域总架构、Schema v43 完整 SQL DDL 与导航重构
02_MODULES_IO_AND_API_V2_1.md —— 全系统 12 个模块的职责、进口、出口、单写者表与完整 HTTP/IPC API 契约
03_WORD_LIBRARY_AND_STATS_V2_1.md —— 纯词库设计、阅读点击事件账本、背词优先级排序公式与频次统计口径
04_UI_RESPONSIVE_AND_PREP_ENTRY_V2_1.md —— iPhone/iPad/窄屏 4 档断点、8 层 Z-Index 防错层协议与备料中心统一入口
05_IMPLEMENTATION_WBS_V2_1.md —— 小模型零猜测执行级 WBS（4 里程碑 / 18 个原子 WP）、精确文件清单与验收命令
06_FRONTEND_UI_DESIGN_SPEC_V2_1.md —— 全套前端界面设计档（Design Tokens、6 大页面多端布局图、组件树、DOM/CSS 契约与状态矩阵）
07_ARCH_AND_UX_REVIEW_V2_1.md —— 技术角度 + 用户角度双维度全面审查报告（架构完整性、单一功能原则、易用性闭环）
## 一、Aidulc 2.0 架构成熟度客观诊断
### 1.1 已经成熟且应当保留的底座（无需推翻重写）

| 维度 | 2.0 现状（截至 schema v42） | 成熟度结论 |
|---|---|---|
| 物理部署拓扑 | 一台内网主控服务端（13:8115，SQLite + /mnt/14t 书包仓）+ 多端瘦客户端 + 独立制片端 | 成熟稳定。单二进制单端口，运维和热备极简。 |
| 多账户与权限隔离 | 服务端 Session -> user_id 铁律、忽略请求体 userId、隐藏书统一 404、catalog_service 统一可见性 | 成熟稳定。36 项 server 集成测试通过，无跨账户串号风险。 |
| 离线同步机制 | IndexedDB v2（按 uid 命名空间）+ Outbox 逐项 results[] + entity_cursors 分页 + sync_tombstones 墓碑 + reading_sessions 幂等时长账本 | 底座成熟。核心合并模型稳健，仅需扩展 word_events 事件流。 |
| 工程质量门禁 | 单表唯一 Repo 写者、contracts/ 契约校验、397 桌面测试 + 36 服务端测试 + 269 Vitest | 成熟稳定。是 2.1 演进的可靠安全网。 |

### 1.2 导致当前“混乱、难用、落不了地”的五大结构性病灶

| 病灶编号 | 真实问题 | 根因分析 | 2.1 根治方向 |
|---|---|---|---|
| D1 · 词库与阅读脱节 | 词库仍是传统静态 SRS 刷卡附录，无法反映「我当前在读哪本书、刚点了哪些词、哪些词总在点」 | 2.0 vocab 表只存 SM-2 状态，不记录阅读中的查词/点击/发音事件，背单词顺序和当下阅读场景割裂 | 坚持单一功能原则：不造歌单概念，只做纯净词库。引入 word_events 事件账本，直接根据当前在读书与阅读点击频次/近因自动排布背单词顺序 |
| D2 · 备料台入口失踪 | 用户打开 Web 后不知道备料台从哪进、怎么连、现在有没有在跑 | 2.0 物理拆分了 Windows 制片台与 Colab，但 Web 管理台零入口、零节点状态 | 算力物理分离，但入口逻辑收口：Web 管理台 #/dashboard 设立一级 「备料中心（Prep Hub）」（一键唤起本地协议 + Colab 直达 + 拖拽直传 + 节点实时心跳与入库流水） |
| D3 · 窄屏/iPad/iPhone 弱且错层 | 手机/iPad 布局拥挤、浮层互相遮挡（错层）、软键盘顶乱页面 | 2.0 暂缓了 iPhone Safari/PWA 且漏掉 iPad（768–1023px）断点；各组件 CSS 手写 z-index 且无互斥管理 | 建立 8 层全局 --z-* 分层协议、OverlayManager 浮层互斥管理器、4 档全设备响应式断点（含 iPad 竖屏/分屏与 iPhone Safari 100dvh/visualViewport） |
| D4 · 展示与管理心智混杂 | bookshelf、study、vocab、review、me、dashboard 入口重叠 | 增量补丁未重排顶层信息架构 | 收敛为 「书库 + 词库」双资产 + 「听/跟读/看译/背词」纯净展示端 + 独立「管理中枢」 |
| D5 · 文档不够细、缺设计档 | 旧文档缺少模块进口/出口、完整 JSON 契约、精确排序公式和前端界面设计稿，小模型无法直接施工 | 停留在概念蓝图与过时的迁移补丁卡 | 建立本套 7 份零歧义工程规范与完整前端设计档，所有表结构、公式、API、DOM/CSS 契约全部写死 |

## 二、Aidulc 2.1 产品与架构总模型
### 2.1 一句话产品定位
备料归外部制片台，中枢管「书库 + 词库」双资产，前台做极致纯净的「听 · 跟读 · 看译 · 按阅读点击排序背词」展示端。
### 2.2 四大逻辑域与物理边界
flowchart TB
subgraph PROD["① 外部生产域 · Prep Production（纯离线算力 · 零个人数据）"]
P1["Windows 本地备料台 (Prep Studio)<br/>原书 S1-S6 体检 · GPU 对齐/翻译/合成 · 试听 · 一键推书"]
P2["Colab 云端制片器<br/>无本地 GPU 时的云端同构流水线"]
P3["Web 成品包直传<br/>已有 .bookpack.zip 拖入管理台"]
end
subgraph HUB["② 主控管理中枢 · Aidulc Hub Server (:8115 · 单端口 · SQLite 唯一真相源)"]
direction TB
M1["M1 认证与账户域<br/>会话鉴权 · 成员/角色 · 语言与标签权限"]
M2["M2 书库资产与目录域<br/>书目元数据 · 标签 · 音频转码 · 流式媒体"]
M3["M3 纯词库与点击排序统计域（2.1 核心）<br/>个人词库 · 阅读点击事件账本 · 频次统计 · 点击驱动背词排序 · SRS"]
M4["M4 阅读与同步引擎域<br/>进度/书签 · 时长账本 · Outbox 字段级合并 · 墓碑"]
M5["M5 在线 AI 与多语种词典域<br/>多语种基底查词 · 服务端 AI 代调 · 单句精析"]
M6["M6 备料接入与运维管理域（2.1 新增入口）<br/>制片节点心跳 · 入库流水 · 密钥签发 · 存储与热备"]
DB[("SQLite v43 (/data/data.db)")]
FS[("书包仓 (/data/books -> /mnt/14t)")]
M1 & M2 & M3 & M4 & M5 & M6 <--> DB
M2 & M6 <--> FS
end
subgraph DISPLAY["③ 纯净展示与播放端 · Thin Display Client（iPhone / iPad / Android / Desktop）"]
F1["F1 响应式壳层与防错层引擎<br/>4 档断点 · 8 层 Z-Index 协议 · OverlayManager"]
F2["F2 书库与精读/听书播放器<br/>听音频 · 跟读 · 看翻译 · 点词自动记入 word_events · 划句收语料"]
F3["F3 纯词库与背词台（无歌单）<br/>按当前阅读点击自动排序 · 频次统计 · 按日查看 · 一键翻卡/连播 · 语料笔记"]
F4["F4 管理中枢与备料中心 (#/dashboard · 仅 admin)<br/>书库管理 · 备料中心(一键唤起/Colab/流水) · 成员 · 系统运维"]
IDB[("IndexedDB v3<br/>离线书包 · 词库镜像 · 事件/同步 Outbox")]
F1 --> F2 & F3 & F4
F2 -.->|"阅读中点词/听发音 自动记入 word_events"| F3
F2 & F3 <--> IDB
end
P1 -- "PUT /api/v1/books/:origin + 心跳" --> M6
P2 -- "PUT /api/v1/books/:origin" --> M6
P3 -- "POST /api/v1/admin/books/import-zip" --> M6
F4 -.->|"aidulc-prep:// 一键唤起 / Colab 跳转"| P1 & P2
HUB <==>|"/api/v1/* + SSE 事件流"| DISPLAY
### 2.3 前台一级导航重构（单一职责、零重复入口）

| 路由 | 一级名称 | 单一职责 | 可见角色 |
|---|---|---|---|
| #/books | 书库 | 找书、看书详情、下载/清理离线包、点书进入播放器 | 全员 |
| #/words | 词库 | 纯词库管理（无歌单）：默认按「当前阅读点击优先级」排序、查看点击频次统计、按日/按书筛选、一键按当前排序进入「背词翻卡 / 听词连播」、查看跨书语料笔记 | 全员 |
| #/reader/:bookId | 播放器/阅读器 | 沉浸式消费：听（连播/定时）· 跟读（逐句/影子）· 看翻译（双语/讲解）；阅读中每次点击查词自动写入 word_events | 全员 |
| #/me | 我的 | 个人账户、学习语种、同步连接状态面板、设备本地偏好（倍速/蓝牙延迟）、退出登录 | 全员 |
| #/dashboard | 管理中枢 | 独立后台，固定 5 分区：书库管理 · 备料中心（Prep Hub）· 成员与权限 · AI 与词典 · 存储与热备 | 仅 admin |

兼容重定向：#/bookshelf -> #/books、#/study -> #/words、#/vocab -> #/words、#/review -> #/words?mode=review。
## 三、Schema v42 → v43 精确 SQL DDL（小模型可直接照抄）
严格遵循每张表唯一 Repo 写者铁律。v43 迁移完全幂等，对 v42 零数据破坏。
### 3.1 vocab 表增量扩展（唯一写者：vocab_repo.rs）
-- 幂等执行：通过 pragma_table_info 检查列不存在后执行
ALTER TABLE vocab ADD COLUMN click_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE vocab ADD COLUMN play_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE vocab ADD COLUMN last_clicked_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE vocab ADD COLUMN added_day INTEGER NOT NULL DEFAULT 0;
-- 存量数据一次性回填 added_day（从 created_at 毫秒时间戳转换，兼容秒级旧数据）
UPDATE vocab
SET added_day = CAST(strftime('%Y%m%d', CASE WHEN created_at > 100000000000 THEN created_at / 1000 ELSE created_at END, 'unixepoch', 'localtime') AS INTEGER)
WHERE added_day = 0 AND created_at > 0;
-- reading_sessions 区分阅读模式（支撑精读 / 跟读 / 听书分列时长统计）
ALTER TABLE reading_sessions ADD COLUMN mode TEXT NOT NULL DEFAULT 'read'; -- 'read' | 'shadow' | 'listen'
### 3.2 v43 新增 3 张表（精简克制，无歌单冗余表）
-- 1. 词库点击与学习行为事件账本（唯一写者：store/word_events_repo.rs）
CREATE TABLE IF NOT EXISTS word_events (
event_id   TEXT PRIMARY KEY,
user_id    TEXT NOT NULL,
lang       TEXT NOT NULL,
lemma      TEXT NOT NULL,
event_type       TEXT NOT NULL, -- 'lookup' | 'audio_play' | 'shadow_read' | 'manual_add' | 'review_again' | 'review_hard' | 'review_good' | 'review_easy'
surface_form     TEXT NOT NULL DEFAULT '', -- 触发时原文词形（支撑词形还原与熟词僻义）
context_sentence TEXT NOT NULL DEFAULT '', -- 触发时完整原句快照
book_key         TEXT NOT NULL DEFAULT '',
chapter    INTEGER NOT NULL DEFAULT -1,
day        INTEGER NOT NULL, -- YYYYMMDD
created_at INTEGER NOT NULL  -- 毫秒时间戳
);
CREATE INDEX IF NOT EXISTS idx_word_events_user_lang_lemma
ON word_events (user_id, lang, lemma, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_word_events_user_lang_day
ON word_events (user_id, lang, day DESC);
CREATE INDEX IF NOT EXISTS idx_word_events_user_book
ON word_events (user_id, lang, book_key, created_at DESC);
-- 2. 备料节点在线状态表（唯一写者：store/prep_ops_repo.rs）
CREATE TABLE IF NOT EXISTS prep_nodes (
node_id           TEXT PRIMARY KEY,
name              TEXT NOT NULL,
platform          TEXT NOT NULL, -- 'windows_gpu' | 'colab' | 'cli'
host_hint         TEXT NOT NULL DEFAULT '',
status            TEXT NOT NULL DEFAULT 'idle', -- 'idle' | 'busy' | 'offline'
current_job_title TEXT NOT NULL DEFAULT '',
current_stage     TEXT NOT NULL DEFAULT '',
progress_pct      INTEGER NOT NULL DEFAULT 0,
last_heartbeat_at INTEGER NOT NULL
);
-- 3. 书包入库流水表（唯一写者：store/prep_ops_repo.rs）
CREATE TABLE IF NOT EXISTS ingest_logs (
id          TEXT PRIMARY KEY,
node_id     TEXT NOT NULL DEFAULT '',
source      TEXT NOT NULL, -- 'prep_push' | 'colab_push' | 'web_upload'
origin_id   TEXT NOT NULL,
book_title  TEXT NOT NULL,
status      TEXT NOT NULL, -- 'success' | 'failed'
detail_json TEXT NOT NULL DEFAULT '{}',
created_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ingest_logs_created
ON ingest_logs (created_at DESC);
### 3.3 全库表所有权总表（v43）

| 表名 | 唯一写者 Repo | 说明 |
|---|---|---|
| users | users_repo.rs | 账户、口令哈希、角色、语种与标签权限 |
| sessions | sessions_repo.rs | 用户登录会话与 ingest 制片密钥 |
| editions | editions_repo.rs | 成品书包元数据与 v42 物化列 |
| reading_state | reading_repo.rs | 分账户阅读位置、last_opened_at、书签 |
| reading_sessions | reading_sessions_repo.rs | 幂等阅读时长账本 |
| vocab | vocab_repo.rs | 个人词库 + SRS 状态 + 4 个点击物化列 |
| word_events | word_events_repo.rs | v43 新增：Append-Only 点击/听读/复习事件账本 |
| highlights | highlights_repo.rs | 跨书语料笔记（脱离原书存活） |
| dictionary | dict_repo.rs | 个人与 AI 查词缓存 |
| sync_tombstones | sync_tombstones_repo.rs | 删除墓碑 |
| prep_nodes / ingest_logs | prep_ops_repo.rs | v43 新增：备料节点心跳与入库流水 |

### 3.4 IndexedDB v2 → v3 无损升级与随手精读原则
IndexedDB v2 → v3 增量升级（严禁清书包）：升级回调仅新增 word_events_mirror Object Store（keyPath: event_id，索引 by_uid_lang_day: [user_id, lang, day]），绝对不得清空 v2 已下载的离线书包与音频缓存。离线下载新书前调用 navigator.storage.estimate()，若可用空间 < 200MB，弹窗拦截并引导释放已读旧书缓存。
随手精读（短文）统一架构：粘贴英文短文快速导入时，由 M6 生成标准单章 bookpack 并打标 ["短文"] 入库，100% 复用同一书库、三模式播放器与词库统计；无预合成音频时自动降级浏览器 Web Speech TTS 朗读。
