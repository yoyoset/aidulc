<!-- 由 aidulc-v2.1.4-docs 设计包 (docx) 原样转换, 是 2.1 的权威规范。
     改动规则见 docs/05_IMPLEMENTATION_WBS_V2_1.md; 视觉稿在 design/mockups/。 -->

# Aidulc 2.1 技术与用户架构审查报告（Google Engineering Design Doc & CR/LRR 标准版）
Doc ID：AIDULC-DD-REV-2.1.4 审查基准：Google Engineering Design Doc Standard · Critique (CR/CL) Code Review Standard · Launch Readiness Review (LRR) 目标版本：Aidulc v2.1.4（Schema v43 · 纯词库版） 审查日期：2026-12-01 审查对象：01_ARCH_V2_1_BLUEPRINT.md ～ 06_FRONTEND_UI_DESIGN_SPEC_V2_1.md 及全套 8 组高保真 UI 视觉稿（UI-01～UI-08） 最终裁决：LGTM — APPROVED FOR IMPLEMENTATION（准予按 05_IMPLEMENTATION_WBS_V2_1.md 分 WP 实施）
## 1. Context, Scope, Goals & Non-Goals（Google Design Doc 强制开篇）
### 1.1 Context & Problem Statement
Aidulc 2.0 完成了物理分体底座（单端口主控 13:8115 + 多账户隔离 + Schema v42 + IndexedDB Outbox），但存在五大阻断体验的架构债：词库未记录阅读点击行为、备料台剥离后 Web 端无入口无状态、iPad/iPhone 响应式缺失且浮层错层、前台概念重叠、旧文档颗粒度不足以指导小模型实施。
### 1.2 Goals（必须达成）
G1 · 纯词库与点击驱动排序：零歌单、零手动分类；记录阅读中每一次查词/发音/跟读事件，按确定性整数公式将「当前在读书 + 高频点击词」自动置顶用于背词。
G2 · 备料入口可见化：保持算力物理分离，但在 Web 管理中枢设立一级「备料中心（Prep Hub）」，实现本地协议唤起、Colab 跳转、zip 直传与节点实时心跳。
G3 · 全端零错层：建立 8 层 --z-* Token、全局 OverlayManager 互斥管理器与 4 档响应式断点（补齐 iPad 768–1023px 与 iPhone Safari 动态视口）。
G4 · 小模型零猜测可执行：全部 SQL DDL、API JSON、排序公式、CSS Tokens、DOM 契约、禁止事项与验收命令写死，形成全套文档与高保真界面视觉稿。
### 1.3 Non-Goals（明确不做，防止范围蔓延）
NG1：不做词库「歌单 / 文件夹 / 专辑」体系（已于 v2.1.1 彻底删除）。
NG2：不在主控服务端运行 Python/GPU 备料算力。
NG3：不做公网暴露 WAF/图形验证码/多服务器漫游（依托 Tailscale 内网隔离）。
NG4：不新开原生 iOS App 仓库（iPhone/iPad 走 Safari/PWA 规范，Android 维持现有薄 WebView APK）。
## 2. Alternatives Considered & Trade-Offs（备选方案与权衡）

| 决策议题 | 备选方案（Rejected） | 最终采纳方案（Accepted） | 权衡理由（Trade-Off） |
|---|---|---|---|
| 词库组织形态 | 方案 A：音乐软件式「智能歌单 + 自建歌单」（需新增 word_playlists、word_playlist_items 2 张表与 5 个接口） | 方案 B：纯词库 + 阅读点击动态排序（仅新增 word_events 1 张事件表，通过 4 排序 × 4 筛选直接驱动背词队列） | 方案 A 增加维护负担且违背单一功能原则；方案 B 零手动整理、直接联动当前阅读上下文，复杂度降低 60%。 |
| 备料台入口 | 方案 A：把备料算力塞回主控 Docker 容器；方案 B：保持完全隔离仅靠桌面手动找 .exe | 方案 C：算力物理分离 + Web 管理台「备料中心」+ aidulc-prep:// 协议唤起与心跳看板 | 兼顾主控轻量稳定与用户“一眼找到入口、实时看到进度”的闭环体验。 |
| 防错层治理 | 方案 A：逐页手工修补各 CSS 的 z-index 数值 | 方案 B：8 层 --z-* 唯一 Token + check.ps1 静态正则门禁 + OverlayManager 互斥挂载点 #overlay-root | 方案 A 随后续迭代必复发；方案 B 从编译/门禁层根治魔数 z-index 与幽灵浮层。 |
| 排序计算一致性 | 方案 A：仅后端按浮点衰减公式算分，前端离线按字母序降级 | 方案 B：前后端共享纯整数 priority_score 公式与 4 级 Tie-Breaker | 避免断网/连网切换时词表顺序跳动，且小模型实现无浮点精度差异。 |

## 3. Cross-Cutting Concerns（Google LRR 生产就绪横切审查）

| 横切维度 | 审查要点 | 2.1 工程闭环与验收门禁 | 状态 |
|---|---|---|---|
| Security & Privacy | 越权访问、密钥泄漏、枚举探测 | ① 所有个人接口忽略请求体 userId，仅信 Session；② 隐藏书统一 404 NOT_FOUND；③ aidulc-prep://open?server=... 严禁携带明文 Ingest Key；④ AI Key 仅存服务端 0600 凭据文件。 | PASS |
| Reliability & Offline Consistency | 离线丢数据、重传双计、部分失败 | ① word_events.event_id 主键 + INSERT OR IGNORE，仅 rows_affected == 1 时递增 vocab.click_count；② 10s 前端防连点去重；③ Outbox 逐项 results[] 确认；④ entity_cursors 分实体分页防截断。 | PASS |
| Disaster Recovery & Migration | 迁移失败、误删资产、发版回滚 | ① v42 -> v43 纯加法幂等迁移（pragma_table_info 判列 + IF NOT EXISTS）；② 删书严禁级联删 vocab / word_events / highlights；③ 13 发版前 VACUUM INTO 热备 + aidulc:pre-v2.1 镜像标签秒级回滚。 | PASS |
| Scalability & Performance | 事件表膨胀、大包导出 OOM | ① word_events 建 3 组复合索引，日常列表读 vocab 物化列（毫秒级）；② 书包导出保持 1MB 分块流式回传；③ 备料心跳 60s TTL 自动判定离线，无后台轮询风暴。 | PASS |
| Observability & Diagnostics | 黑盒失败、排错困难 | ① 推书/上传成败全写 ingest_logs（含失败详情 JSON）；② prep_nodes 实时上报阶段与进度百分比；③ OverlayManager.activeIds() 与 CDP JSON 报告量化暴露浮层与布局回归。 | PASS |
| Accessibility (a11y) & Ergonomics | 对比度、触控误点、iOS 缩放 | ① Light/Dark 主题正文对比度 >= 4.5:1（暖纸主色 > 14:1）；② 全部交互目标 >= 44×44px；③ 移动端输入锁定 16px 防 iOS 放大；④ 100dvh + safe-area-inset-* + visualViewport 键盘避让。 | PASS |
| Backwards Compatibility | 旧路由失效、旧客户端兼容 | ① #/bookshelf -> #/books、#/study / #/vocab / #/review -> #/words 静默重定向；② /api/v1/sync 仅做加法扩展，保留既有字段。 | PASS |

## 4. User Experience & Usability Review（用户视角审查）
### 4.1 核心高频路径步数审计（Task-Efficiency Audit）

| 核心用户任务 | 2.0 步数与痛点 | 2.1 优化后路径 | 步数 |
|---|---|---|---|
| 继续读最近打开的书 | 找书架 → 找书 | 书库默认按最近读置顶 → 点击进播放器 | 1 步 |
| 阅读时查词并记录频次 | 点词（无频次、无提醒） | 点词即记 lookup 频次；累计查满 3 次温和提示一键入库 | 1 步 |
| 背当前在读书刚点过的词 | 进学习 → 找词本 → 筛选 → 进复习 | 点底栏「词库」（默认已按当前在读书+点击排好）→ 点「开始背词」 | 2 步 |
| 查看今日新加/高频点击统计 | 无法查看 | 进「词库」顶部 4 联数字卡直达；切「最近加入」按天分组 | 1–2 步 |
| 管理员找备料台加新书 | Web 端零入口，找不到 | 书库右上角「+ 备料/入库」→ 备料中心一键启动本地台 / Colab / 拖 zip | 1–2 步 |

## 5. Critique (CR / CL) Findings & Resolution Log（正式审查问题单）
按 Google Critique 严重级定义：P0（阻断发布，必须立改）、P1（高危体验/架构缺陷，须在实施前闭环）、P2（建议优化）。

| Finding ID | 严重级 | 审查视角 | 发现的问题 | 处理状态与落点 |
|---|---|---|---|---|
| CR-01 | P0 | 技术 / SRP | 初稿引入 word_playlists（2 表 + 5 接口 + 维护 UI），造成概念冗余与用户操作负担 | RESOLVED：已在 v2.1.1 全套文档彻底删除，收敛为纯词库 + 点击排序 |
| CR-02 | P0 | 技术 / 一致性 | 离线点击事件重传若直接 click_count = click_count + 1 会导致重复计数 | RESOLVED：02/03 锁定 event_id 主键 + INSERT OR IGNORE + rows_affected == 1 事务更新 |
| CR-03 | P0 | 技术 / 安全 | 若在 aidulc-prep:// URI 中透传 Ingest Key，密钥会落入浏览器历史与系统日志 | RESOLVED：04/05 设红线：URI 仅传 server，密钥走 Prep Studio 本机凭据 |
| CR-04 | P1 | 技术 / UI | 组件各自写魔数 z-index 且直接 body.appendChild，导致窄屏/iPad 错层与幽灵浮层 | RESOLVED：04/06 强制 8 层 --z-* + check.ps1 正则门禁 + OverlayManager |
| CR-05 | P1 | 用户 / 响应 | 2.0 缺失 iPad 768–1023px 断点且暂缓 iPhone Safari 软键盘与 100dvh 验收 | RESOLVED：04/06 补齐 4 档断点（含 iPad 72px Rail + 右停靠抽屉）与 viewport_guard.js |
| CR-06 | P1 | 技术 / 可执行 | 排序公式若采用模糊权重或浮点衰减，小模型易产生前后端排序不一致 | RESOLVED：03 写死纯整数 priority_score 与 4 级 Tie-Breaker |
| CR-07 | P2 | 用户 / 防误触 | 手机端误触连点同一单词会污染高频点击榜 | RESOLVED：03 规定前端 10 秒防抖合并 |
| CR-08 | P2 | 运维 / 可观测 | 备料台推书或网页上传失败缺少历史追溯，管理员排错困难 | RESOLVED：01/02 新增 ingest_logs 表并在备料中心展示最近 20 条流水 |

## 6. Small-Model CL / CR Submission Gate Checklist（每笔代码提交 CR 强制门禁）
小级别编码模型每完成 1 个 WP（对应 1 个独立 CL/PR），提交前必须逐项自检通过以下 Google Style CR 清单，任意一项未通过则判定 Request Changes（禁止合并）：
[ ] CR-G1 · 单一职责与范围守恒：本 CL 仅改动 05_IMPLEMENTATION_WBS_V2_1.md 该 WP 指定的精确文件列表，未夹带无关重构，未引入任何 playlist / 歌单 符号。
[ ] CR-G2 · 契约与单写者合规：所有新 API 均已先更新 contracts/*.schema.json 并通过 check_contracts.mjs；无跨 Repo 写表；无请求体 userId 信任。
[ ] CR-G3 · 负例测试覆盖：每个新后端 API 均包含 401 未登录、403 越权、404 隐藏资源、以及 幂等重放 至少 4 类负例单测。
[ ] CR-G4 · 零裸 Z-Index 与零 Body 浮层残留：除 tokens.css 外正则搜索 z-index\s*:\s*\d+ 命中数为 0；路由切换后 OverlayManager.activeIds().length === 0。
[ ] CR-G5 · 四档视口与触控达标：UI 改动已通过 CDP 四档视口校验（390×844、844×390、768×1024、1024×768），横向溢出 0，<44px 触控目标 0。
[ ] CR-G6 · 边界态完整：新增或修改的视图均实现了 Loading / Empty / Error / Offline 四种状态（严格对照 06 号文档第四节）。
[ ] CR-G7 · 规模基线不退化：单文件 <= 600 行、单函数 <= 150 行、scripts\check.ps1 全绿。
## 7. Launch Readiness Review (LRR) Go / No-Go Sign-Off

| 发布检查门禁 | 负责阶段 | 验收标准 | 准入判定 |
|---|---|---|---|
| 文档与高保真视觉稿齐备 | Design Freeze | 01～07 文档齐备、零歌单残留、8 组高保真 UI 图定稿（UI-01～UI-08） | GO（已达成） |
| Schema v43 迁移与热备演练 | M1-2 / M4-4 | v42->v43 重放单测全绿 + 13 停服备份 + pre-v2.1 镜像标签 | 待实施验收 |
| 纯词库点击排序前后端一致性 | M2-1 / M2-3 | 同一测试集下 Rust 与 JS 输出完全一致的 lemma 顺序 | 待实施验收 |
| iPhone / iPad Safari 真机签字 | M3-4 | 真机截图归档，软键盘、安全区、无错层 100% 通过 | 待实施验收 |
| Prep Studio 协议唤起与心跳闭环 | M4-3 | Windows 实测点击 Web 按钮拉起程序并 1 秒内点亮绿灯 | 待实施验收 |

## 8. v2.1.2 深度补盲审查记录（从英语学习者与系统工程双视角补齐 8 大逻辑缺口）
在首轮 LGTM 后，围绕「真实英语日常学习闭环（从“爱读”随手精读文章演进而来）」与「iOS 夜间听书技术边界」进行了第二轮深度追问审查，发现并闭环了 CR-09 ～ CR-16 共 8 项关键逻辑缺失：

| Finding ID | 严重级 | 审查视角 | 发现的逻辑缺口 | 闭环落点（v2.1.2 已补齐） |
|---|---|---|---|---|
| CR-09 | P0 | 用户 / 产品 | 阅读器未在视觉和交互上清晰区分「精读 / 逐句跟读 / 夜间息屏听书」三模式，夜间听书缺纯黑护眼与睡眠定时显性界面 | RESOLVED：04/06/UI-05 确立顶栏显式三态切换、跟读单句放大台与 OLED 纯黑听书页（WP M3-5） |
| CR-10 | P0 | 技术 / iOS | iOS Safari 锁屏后会挂起 JS setTimeout，导致睡眠定时失效，且锁屏跨章异步拉音频易断流 | RESOLVED：04 锁定三事件（timeupdate / ended / visibilitychange）绝对时间截止校验 + 播放至 80% 提前预载下一章 Blob（WP M3-5） |
| CR-11 | P1 | 用户 / 英语学习 | 同一词不同词形（ran/running）易分裂，且缺乏“熟词僻义”多书多句语境回溯 | RESOLVED：01/02/03 扩展 word_events(surface_form, context_sentence) 与 GET /words/:lang/:lemma/occurrences（WP M2-5） |
| CR-12 | P1 | 用户 / 英语学习 | 金句、短语俚语、语法用法只做了收藏入口，缺少「遮盖挖空回译自测」的输出闭环 | RESOLVED：03/06/UI-06 补齐语料 4 分类检索 + 遮盖回译自测全屏界面（WP M2-5） |
| CR-13 | P1 | 用户 / 英语学习 | 阅读正文无“已查生词轻标反哺”，无法在后续章节中自然强化记忆 | RESOLVED：03 新增基于本地 IndexedDB 的零网络 O(1) 琥珀虚线生词轻标，掌握后自动消标（WP M2-5） |
| CR-14 | P1 | 用户 / 英语学习 | 中英双语常驻同屏易造成眼睛依赖中文，削弱精读训练效果 | RESOLVED：04/UI-05 设定精读默认「仅英文 + 点句显译」，支持三档译文切换（WP M3-5） |
| CR-15 | P1 | 用户 / 场景还原 | 仅有整本大书 GPU 备料流程，缺少源于“爱读”初心的「随手精读一篇英文短文」轻量入口 | RESOLVED：01/02/04 新增 POST /api/v1/admin/articles/quick-import，转标准单章 bookpack 复用全套阅读与词库体系（WP M4-5） |
| CR-16 | P2 | 用户 / 反馈 | 跨设备续听静默跳转易令用户困惑，且精读/跟读/听书时长混为一谈 | RESOLVED：01/02/04 扩展 reading_sessions.mode 分列统计 + 跨设备续听 3 秒可撤销 Toast + 连续学习天数 streak_days（WP M3-5/M4-5） |

## 9. v2.1.3 视觉特色与模块深度审查补充（CR-17 ～ CR-18）

| Finding ID | 严重级 | 审查视角 | 发现的问题 | 闭环落点（v2.1.3 已补齐） |
|---|---|---|---|---|
| CR-17 | P1 | 用户 / 品牌美学 | v2.1.1 采用泛用 SaaS 靛蓝（#2B59C3）缺乏阅读产品辨识度，且深色主题与多色系未对齐原设计语言 | RESOLVED：全面回归原设计稿的暖纸陶土（clay #9c6a4a）标志色 + 五色系（clay / sage / ocean / rose / slate）+ 深色零阴影 9 明度点差（#211f1b -> #292621）+ 纸纹唯一实例 + 儿童大字 4 变量取值 + 四通道词态，并补齐高保真稿 UI-07 与 UI-08 |
| CR-18 | P1 | 技术 / 小模型执行 | 仅列出 HTTP 路由表仍不足以让小模型一次写对模块内部流转与边界用例 | RESOLVED：02 号文档第 5 节补齐全部 12 个模块的「内部执行流水线 → Rust/JS 数据结构 → 边界异常降级 → 必测用例矩阵」 |

## 10. v2.1.4 自动化交叉一致性与生产就绪终审（CR-19 ～ CR-26）
在交付小模型实施前，执行了全套 7 份文档的跨文件脚本审计与生产边界压力复审，彻底消除全部 8 项隐蔽漂移与深水区风险：

| Finding ID | 严重级 | 类别 | 发现的问题 | 闭环落点（v2.1.4 已合入） |
|---|---|---|---|---|
| CR-19 | P0 | 文档一致性 | 01 将 word_events 建表与追加列拆在两节，小模型易漏列 | RESOLVED：已合并为 01 第 3.2 节唯一完整 CREATE TABLE DDL |
| CR-20 | P0 | WBS 依赖 | 05 顶部 WP 计数停留在 15、M1-2 误写 3 个新 Repo、且 M4-4 发版排在 M4-5 短文导入之前 | RESOLVED：统一为 18 个原子 WP、修正为 2 个新 Repo、将 13 发版调为收官 M4-5 |
| CR-21 | P1 | 文档一致性 | 多份文档头部版本与视觉稿数量未同步刷新 | RESOLVED：全套 7 份文档统一升级为 v2.1.4 / 18 WP / 8 组视觉稿 |
| CR-22 | P1 | 视觉规范 | 早期 UI-01～UI-04 含旧靛蓝，易误导小模型看图取色 | RESOLVED：06 与 README.md 写入视觉权威优先级铁律，锁定色彩唯一以 06 Tokens 与 UI-07/08 为准 |
| CR-23 | P0 | 音频降级 | 随手精读短文无音频文件，切入跟读/听书模式未定义降级行为 | RESOLVED：02/04/05 明确 audio_seconds == 0 自动降级浏览器 Web Speech TTS 并标「短文 · 系统 TTS 朗读」 |
| CR-24 | P0 | 同步性能 | GET /api/v1/sync?events_since=0 全量拉取 word_events 会在重度用户新设备冷启动时卡死 IndexedDB | RESOLVED：02/03/05 锁定 /api/v1/sync 仅下发最近 30 天 word_events |
| CR-25 | P1 | 离线可靠 | IndexedDB v2 -> v3 未写明不清空书包，且缺少下载前存储配额拦截 | RESOLVED：01/04/05 锁定 v3 无损增量升级 + < 200MB 拦截引导释放旧书 |
| CR-26 | P2 | 数据一致 | 离线查词传 surface_form 与在线规范 lemma 易导致点击频次分裂 | RESOLVED：02/03/05 锁定 sync_v2_service 落库前统一执行 Lemma 归一化 |

