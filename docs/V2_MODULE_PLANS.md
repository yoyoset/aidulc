# Aidulc 2.0 模块实施计划：P0–P3 审计拆解

> 审计日期：2026-11-30。状态：**待实施**。
>
> 文档分工不变：[ARCH_V2_JELLYFIN.md](ARCH_V2_JELLYFIN.md) 是冻结蓝图，
> [V2_EXECUTION_LOG.md](V2_EXECUTION_LOG.md) 只追加真实实施结果，
> [V2_EVOLUTION_PLAN.md](V2_EVOLUTION_PLAN.md) 是活跃总览与清单，本文件是模块级实施卡。
>
> 模块拆解依据是**静态代码/文档审计**；未运行浏览器或真机。下文“现状”均指代码事实，
> 不冒充运行时验收；各模块 DoD 中的实测必须在上线前补做。文档收尾的门禁结果见执行记录。

## 一、拆分原则

1. **一个模块可独立验收、部署、回滚**；内部按逻辑拆分提交，不把 P0–P3 当四个大爆炸阶段。
2. **安全与数据丢失阻断项先于新 UI**：可见性越权、`.aidu-data` 串号、Outbox 丢项、离线假完成必须先修。
3. API 先做**向后兼容的增量**；旧接口只有在替代 UI 上线且调用方归零后才删除。
4. 每张表仍只有唯一 Repo 写者；跨表事务沿用现有例外，不制造第二个写者。
5. 不调高 clippy / 文件行数 / 函数行数基线；删除代码后按实测值下调。
6. 模块完成时更新活跃清单；真实结果、偏离和截图路径追加到执行记录，不改写历史。

## 二、审计后建议默认值

这些默认值用于拆卡，不阻塞开工；如用户改口，只改对应卡片，不改变整体依赖。

| 议题 | 建议默认 | 理由 |
|---|---|---|
| 六位配对码 | **P0 全部移除**（旧 CF 配对与新建服设备配对）；保留账户口令/PIN、既有会话、设备吊销、Ingest Key | 官方 2.0 登录页从未接通新配对码；删掉可收敛成唯一“地址 + 账户”心智模型 |
| `AIDULC_AUTH_TOKEN` | **保留**，但只作为应急引导/容器内恢复手段，不再当普通同步凭据或推荐登录方式 | 它与 `ROOT_SECRET` 不是同一机制；首启建管和 `reset-admin` 仍需要兜底 |
| 睡眠定时“到本章末” | **保留为第四档**：15 / 30 / 60 分钟 / 本章末 | 复用 P1 章末事件，增量小，符合听书场景 |
| 淡出 | 只做前台短淡出增强，**不作为 DoD** | 后台 JS 定时器会被浏览器节流，不能承诺熄屏淡出 |
| 书详情操作 | 普通用户只读；导出、删除、改标签、存储管理留在 `#/dashboard`；**不做重跑备料/转码入口** | 守住“一主多薄”边界，避免薄客户端变成第二个管理台 |
| 进度筛选 | `unread / started / last-chapter`，**不新增“已完成”语义** | 现有数据只有章节位置；不能把“最后一章”擅自等同于“读完” |
| 13 书包路径 | 统一为嵌套挂载 `/mnt/14t/aidulc/books:/data/books`，`AIDULC_OUT=/data/books` | 与已部署 DB 中 `pack_dir=/data/books/*` 一致，零数据迁移；冻结蓝图中的 `/books` 作为历史设计保留 |
| P3 E2E | 沿用零依赖 CDP 方案，**不引入 Playwright** | 与现有 ADR D6 一致；P0-5 先从旧截图脚本提取通用 CDP helper，P3-1 复用 |
| P3 横屏 | 浏览器 844×390 必须可操作；PWA 暂保持 `portrait-primary`，安装态横屏解锁不在本轮 | 避免“宽度 >768 就退回桌面小控件”，同时不扩大本轮产品范围 |

## 三、原计划需要修正的地方

| 严重度 | 原计划缺口 | 修正 |
|---|---|---|
| 阻断 | P0 只写“删旧同步”，没有迁移前安全检查 | 先修 `.aidu-data` 跨账户摘录泄漏/导入错账户；新同步实际只有 highlights 接入 Outbox，reading/vocab/SRS 仍直连 invoke，必须全链路接线；再修 HTTP 200 部分失败清整批 |
| 高 | “全站搜不到同步地址 / ROOT_SECRET”与“归档旧实现”自相矛盾 | 门禁只扫活跃运行时代码、活跃测试和当前用户/运维文档；`docs/archive/**`、执行历史、明确标记的 legacy 自托管文档豁免 |
| 高 | 把旧 CF 配对、新服设备配对、Ingest Key、`AIDULC_AUTH_TOKEN` 混成一类 | 逐类定性：旧 CF 删除；新配对按默认删除；会话/吊销和 Ingest Key 保留；应急引导口令保留 |
| 中 | P0 要删“热备与迁移”整页 | 只删旧同步控件；SQLite 热备、`.aidu-data`、快照、指定账户导入保留，pane ID `sync` 可继续兼容深链接 |
| 阻断 | P2 被写成纯 UI 缺口 | 活跃 `library_list`、`/api/v1/books`、开书/章节/媒体读取未统一执行账户可见性；媒体和网页上传还缺角色检查，必须先收口 |
| 高 | 书架被认为已消费 `/api/v1/catalog` | 当前 `LibraryService.list` 仍走 `/api/invoke/library_list`；P2 要显式切到过滤后的 v1 catalog |
| 高 | 离线状态被认为可信 | 部分下载失败也会写“已缓存”；离线 bookpack 返回形状与阅读器不一致；AAC 离线包可能没有可播放音频 |
| 中 | 删除提示说会删摘录/词汇来源 | 实际保留 `highlights` 和 `vocab`；提示必须说清保留，并显示保留条数 |
| 高 | P1 假设断点续播已走新合并 | 当前 `ReadingService.save` 仍直连 `reading_save`，未入 Outbox；P1 必须依赖 P0-2，否则离线/跨设备续播不可信 |
| 高 | P1 承诺“熄屏 30 分钟不断 + 到点淡出” | 改为目标设备真机矩阵；播放不依赖 JS 定时器，睡眠定时接受后台延迟并明确提示，淡出不做硬性 DoD |
| 中 | P1 把倍速/延迟当已解决 | 速度当前是用户级设置，离线音频仅断网读取，校准仍写服务端全局；P1-3 要拆成设备偏好与新鲜音频缓存 |
| 阻断 | P3 只要求截图和修溢出 | 触控不能翻复习卡、编辑模态输入不挂载、阅读器隐藏核心操作且无触控替代、 body 浮层退出不清理，均是功能阻断 |
| 中 | 390 验收只验宽度 | 还要验 44×44 触控、软键盘/动态视口、安全区、底栏/ toast /播放键重叠、浮层生命周期和真实触控事件 |
| 高 | reader 角色没有可达的“我的” | `admin` 模块被移除后，账户/数据/偏好页也不可达；P3-3 要补独立 me 路由与真实模块测试 |
| 中 | 横屏 >768 会退回桌面式小控件 | 浏览器 844×390 增加 coarse-pointer 分支；PWA 暂保持 portrait-primary，明确安装态横屏非目标 |
| 低 | 旧 `cloud/mobile` 截图可当 P3 证据 | 旧 PWA 是 420×860 的另一套界面，不能替代当前 `reader/` 的 390×844 验收 |
| 中 | 仓库 compose 与 13 实机路径不一致 | 仓库 `/books`，实机 `/data/books`；按“保留现有 pack_dir”原则统一，不临时改库 |

### 关键审计证据（静态代码基线）

| 问题 | 代码证据 |
|---|---|
| 新同步只有 highlights 入 Outbox；HTTP 200 会清整批 | `reader/services/sync_engine.js:109-123`、`reader/views/reader/highlights.js:244,312` |
| reading 仍直连旧 invoke，未走新合并 | `reader/services/reading_service.js:13-18`、`reader/ipc/bridge.js:300-309` |
| `.aidu-data` 导出/导入摘录串账户 | `application/transfer_service.rs:65-76,181-199`、`server/dispatch_system.rs:221-236` |
| 实际书架/媒体/章节未统一按书鉴权 | `server/dispatch_read.rs:68-127,175-231`、`server/media.rs:53-67,147-150` |
| 离线部分下载假报 ready，bookpack 形状不一致 | `reader/services/offline_store.js:162-228`、`reader/ipc/bridge.js:170-179` |
| 阅读器没有章末连续播放队列 | `reader/views/reader/player.js:220-224`、`reader/views/reader_view.js:779-787` |
| 复习卡仅键盘翻面；编辑模态输入未挂载 | `reader/views/review_view.js:115-176,398-413`、`reader/components/modal.js:62-95` |
| reader 浮层退出不清理 | `reader/views/reader_view.js:1356-1379` |
| reader 角色没有可达“我的” | `domain/runtime_profile.rs:124-131`、`reader/views/shell_view.js:352-370` |

## 四、依赖与推荐顺序

| 模块 | 硬依赖 | 说明 |
|---|---|---|
| P0-1 | 无 | 迁移安全前置；P0-6 前必须完成 |
| P0-2 | 无 | 新同步接线前置；P0-6、P1-1 前必须完成 |
| P0-3 | P0-2 | 状态面板要显示真实 Outbox 状态 |
| P0-4 | P0-3 | 先移除 UI 调用，再原子删旧命令 |
| P0-5 | P0-4 | 先删活跃引用，再移动 cloud/脚本 |
| P0-6 | P0-1、P0-2、P0-5 | 外部停服前还要观察期与备份签字 |
| P1-1 | P0-2 | 续播位置/时长必须走新 Outbox |
| P1-2 | P1-1 | “本章末”复用章末事件；锁屏切章语义也在本模块收口 |
| P1-3 | P1-1 | 预取下一章依赖队列；与 P2-5 协调 IndexedDB |
| P2-1 | 无 | 所有书库读路径的安全前置 |
| P2-2 | P2-1、P2-3 | 统一可见性与入库元数据后再开放查询/详情 |
| P2-3 | P2-1 | 上传/推书先有角色边界 |
| P2-4 | P2-2 | 书架消费 v1 catalog |
| P2-5 | P2-2、P1-3 | 详情 API 前置；先完成 P1-3 的缓存键/设备偏好，再升级 IndexedDB v2，避免迁移冲突 |
| P2-6 | P2-1、P2-2 | 标签影响可见性，必须基于统一策略 |
| P2-7 | P2-1、P2-2、P2-3 | 管理操作依赖权限、元数据与入库收口 |
| P3-1 | P0-5 | P0-5 先提取 CDP helper；fixture 与断言设计可并行准备 |
| P3-2 | P3-1 | 用真实触控/布局基线锁定阻断项 |
| P3-3 | P3-1、P3-2、P0-3 | 复用连接面板；最终签字还需 P2-5～P2-7 的新 UI 稳定 |
| P3-4 | P3-1、P3-2、P1-2、P1-3 | 阅读器最终签字依赖听书/定时 UI 与离线缓存状态 |

> P2-4 的筛选/排序是纯前端逻辑，P2-2 不新增服务端分页/搜索协议；P2-6/P2-7 各自使用同一份 `api_v2_library.schema.json` 的不同 `$defs`，避免契约漂移。

```mermaid
flowchart LR
  P0A[P0-1 .aidu-data 隔离] --> P0F[P0-6 外部退役]
  P0B[P0-2 新同步接线/部分失败] --> P0F
  P0B --> P0C[P0-3 连接状态面板]
  P0C --> P0D[P0-4 旧运行时删除]
  P0D --> P0E[P0-5 归档/门禁/部署收口]
  P0E --> P0F

  P0B --> P1A[P1-1 连续播放队列]
  P1A --> P1B[P1-2 睡眠定时/锁屏]
  P1A --> P1C[P1-3 音频缓存/设备偏好]

  P2A[P2-1 可见性与媒体权限] --> P2B[P2-2 Catalog/详情 API]
  P2A --> P2C[P2-3 上传推书元数据]
  P2C --> P2B
  P2B --> P2D[P2-4 书架筛选排序]
  P2B --> P2E[P2-5 详情/离线可靠性]
  P1C --> P2E
  P2A --> P2F[P2-6 批量标签]
  P2B --> P2F
  P2A --> P2G[P2-7 存储/导出/删除]
  P2B --> P2G
  P2C --> P2G

  P0E --> P3A[P3-1 390 验收基线]
  P3A --> P3B[P3-2 触控/浮层]
  P3A --> P3C[P3-3 Client 页面适配]
  P3A --> P3D[P3-4 阅读器适配]
  P3B --> P3C
  P3B --> P3D
  P0C --> P3C
  P2E -.-> P3C
  P2F -.-> P3C
  P2G -.-> P3C
  P1B --> P3D
  P1C --> P3D
```

> 实线表示硬依赖；虚线表示最终验收依赖（可并行开发，但签字前必须稳定）。

推荐执行顺序：

1. **先 P0-1 / P0-2**：迁移安全没修好，不能撤掉旧同步兜底。
2. **P0-3 → P0-4 → P0-5**：先上替代面板，再原子删旧运行时，最后归档与部署收口；P0-6 在观察期后做。
3. **P1-1 → P1-2** 先交付连续播放和定时；**P1-3 完成后做 P2-5**，避免 IndexedDB v2 与缓存键迁移冲突。
4. **P2-1 → P2-2/P2-3 → P2-4～P2-7**：先授权和契约，再 UI。
5. **P3-1 的 fixture/断言可与 P0-5 并行准备**，CDP helper 提取后再跑正式 baseline；P3-2～P3-4 在对应新 UI 落地后收口，最终用真机签字。
6. **P0-6 最后执行**：外部停服前必须完成迁移核对、备份恢复抽测与观察期签字。

---

# 五、P0：退役香港/CF 同步概念

<a id="p0-1"></a>
## P0-1 · `.aidu-data` 账户隔离与导入合并修复

- **目标**：保留人工搬运能力，但消除跨账户摘录泄漏、导入错账户和旧备份回滚新进度。
- **范围**：`application/transfer_service.rs::{export,import}`、`store/highlights_repo.rs` 的按用户读取、
  `server/dispatch_system.rs::transfer_import`、`server/media.rs::{export_transfer,import_transfer}`、
  `reader/views/admin/data_section.js`、现有 transfer 测试与新增服务端集成测试。
- **非目标**：不改 `.aidu-data` 文件版本，不把旧 Worker payload 直接当 `.aidu-data` 导入。
- **实施要点**：
  1. 导出只取当前会话用户；禁止 `list_all()` 把全库摘录打进单用户包。
  2. 导入显式使用服务端确认的目标账户，把所有摘录的 `user_id` 改写为目标账户；请求里的 `userId` 不可信。
  3. 阅读位置/书签按现有字段级规则合并，旧时间戳不得覆盖新状态。
  4. 历史混合备份无法可靠推断原用户时，UI 明确“全部导入所选账户”，不静默分派。
- **测试**：双账户导出无串号；invoke 与直连 HTTP 行为一致；旧备份不回滚； Highlights/Vocab/Reading 数量与抽样字段一致。
- **风险/回滚**：历史混合包内容不可逆；先备份原包与 DB。语义修复不改 schema，可单独回退代码。
- **DoD**：两个账户的导出/导入闭环通过，服务端忽略客户端伪造身份，旧备份不会覆盖更新状态。
- **发布顺序**：先加双账户隔离测试与导入确认，再切导出/导入实现；旧混合包先备份，迁移演练通过后才用于 P0-6。

<a id="p0-2"></a>
## P0-2 · 新同步全链路接线与部分失败确认

- **目标**：让 `/api/v1/sync + IndexedDB Outbox` 真正承载 reading / reading_sessions / vocab / deletes / highlights，并杜绝 HTTP 200 部分失败丢项。
- **范围**：`reader/services/{sync_engine,reading_service,dictionary_service}.js`、`reader/core/{sync_outbox_core,reading_session}.js`、
  `reader/services/offline_store.js`、`reader/views/reader_view.js`、`reader/views/review_view.js`、`reader/views/vocab_view.js`、
  `reader/views/study/vocab_panel.js`、`reader/components/dictionary_panel.js`、`application/sync_v2_service.rs`、
  `server/v1_sync.rs`、`contracts/api_v2_sync.schema.json` 及测试。
- **非目标**：不改字段级 LWW/墓碑规则，不引入第二套同步协议；桌面单机路径可保留 invoke。
- **实施要点**：
  1. 现状只有 highlights 调用了 `AiduSyncEngine.enqueue`；reading/vocab/SRS 仍直连 `/api/invoke/*`。Web 端统一为“先写镜像 + Outbox，再回传”；同一同步实体不在 Outbox 外再直写，避免双重计时/覆盖，在线只改变发送时机。
  2. reading 保存生成稳定 `session_id`，按本地已记账游标上报 `delta_ms`；切章/暂停/离开只记一次增量，重放幂等。
  3. vocab 新增/恢复/评分更新、单词与批量删除都规范化成 `vocab` 或 `vocab_delete`；删除带 `lang + lemma + deleted_at`。
  4. 请求项增加稳定 `client_id`；响应增量返回逐项 `accepted / rejected / reason`。客户端只移除已接受项；墓碑/过期拒绝项确认丢弃；临时错误保留重试。
  5. 老服务端无逐项结果时保守不清整批；pending、上次成功、错误摘要来自真实结果。
- **测试**：离线阅读跨章/暂停/重开、离线加词/评分/删除/批量删除后重连；vocab 成功 + highlight 失败；整批网络失败；重复重放；墓碑拒绝；游标推进失败。
- **风险/回滚**：契约加法兼容；先保证“部分失败不清整批”，再逐域接线。每个域可单独提交，但全部完成前不得撤旧同步兜底。
- **DoD**：所有纳入 `/api/v1/sync` 的个人学习写入都有 Outbox 去向，断网操作重连后不丢不重；任何部分失败都有逐项结果与用户可见状态。
- **发布顺序**：先上服务端逐项结果与 reading_sessions 幂等，再切 reading，再切 vocab/SRS，最后统一 highlights 的本地优先与错误展示；每切一个域都跑离线重连测试，未全部完成前保留旧同步兜底。

<a id="p0-3"></a>
## P0-3 · 连接状态面板替换旧同步 UI

- **目标**：新用户只用“打开服务器地址 + 账户登录”即可理解连接状态。
- **范围**：新增 `reader/core/connection_status.js`、共享组件 `reader/components/connection_panel.js`；
  改 `reader/views/shell_view.js`、`reader/views/admin_view.js`、`reader/views/settings_view.js`、`reader/index.html`。
- **非目标**：不做多服务器漫游，不复用 Prep Studio 的 `remote_server_url`，不删除热备/`.aidu-data`。
- **实施要点**：
  1. 地址显示 `window.location.origin`（只读）；显示当前账户、在线状态、Outbox pending、上次成功、最后错误。
  2. 顶栏状态灯改订阅 `AiduSyncEngine` 的 `aidulc:sync-state`，不再轮询 `AiduSyncService.status()`。
  3. 上次成功时间从持久化 cursor/同步元数据恢复，不依赖内存 `lastSync`。
  4. 桌面 Prep Studio 删除“同步与数据”tab，保留“服务器推送”；服务端 Admin 的 `sync` pane 保留深链接 ID，改名“连接与备份”。
  5. 按默认值移除配对码入口；既有设备会话与吊销列表保留。
- **测试**：当前 origin、账户、pending/last success/error 渲染；无 Worker URL/ROOT_SECRET/多后端/拉取合并控件；断网与 401 状态可区分。
- **风险/回滚**：纯前端替换可先于旧后端删除；旧代码暂留但不再被调用。
- **DoD**：新用户从地址登录后能看到真实状态并完成备份/导入；活跃 UI 不再表达旧同步模型。
- **发布顺序**：先上共享连接面板与顶栏状态灯，观察 pending/last success/error 真实后再隐藏旧控件；旧后端保留到 P0-4。

<a id="p0-4"></a>
## P0-4 · 原子删除旧同步运行时与命令

- **目标**：旧 CF/HK 同步不再可被调用，同时不误删新同步、账户会话或人工搬运。
- **范围**：
  - 前端删除 `views/settings/{sync_tab,sync_connect}.js`、`core/sync_credential.js`、`services/sync_service.js` 及 `index.html` 引用；
  - Rust 删除 `commands/sync_backend.rs`、`server/dispatch_sync.rs`、`application/sync_service.rs`、
    `infrastructure/sync_v1_client.rs`、`domain/sync.rs`、`store/sync_state_repo.rs`；
  - 清理 `main.rs`、`ipc/registry.rs`、`lib.rs`、`server/mod.rs`、`server/acl.rs`、`app_state.rs`、
    `ServerState.svc`、`services/config.rs` 的 legacy 字段、`services/credentials.rs` 的 CF 凭据函数、`qrcode` 依赖；
  - 同步改 `_smoke_views.mjs`、`_smoke_no_silent.mjs`、server ACL/fixture 测试。
- **保留**：`/api/v1/sync`、`sync_v2_service`、IndexedDB Outbox、`sessions`、设备列表/吊销、Ingest Key、
  `.aidu-data`/热备/快照、`remote_server_url`、`AIDULC_AUTH_TOKEN` 应急引导。
- **非目标**：不 drop 物理 `sync_state` 表或历史迁移；不批量吊销既有设备会话；不删除在线 AI/推书凭据。
- **API/契约**：删除 legacy invoke 命令与旧配对入口；新 `/api/v1/sync` 契约不变。
- **实施要点**：
  1. 先确认旧命令调用方与 F29 registry 全部归零，再一次性删注册与实现，避免半注册状态。
  2. 新六位配对按默认删 create/redeem 分支和管理 UI；不为删配对批量吊销既有会话。
  3. 物理 `sync_state` 表与历史迁移暂不 drop；从 `users_service::DATA_TABLES` 移除，避免阻挡空用户删除。
  4. 旧 `config.toml` 的未知字段由 serde default 忽略；测试确保 `remote_server_url` 不受影响。
  5. 只靶向清理 `cf-worker-token*` / `cf-server-user-*`，不删整个凭据文件。
  6. 重新测量并下调文件/函数/clippy 基线，禁止调高。
- **测试**：desktop + server 两个 feature 编译；F29 registry；旧命令不可用且不静默成功；新同步账户隔离/墓碑/时长测试全绿；旧配置可读。
- **风险/回滚**：无 schema 迁移，回滚镜像即可恢复代码；旧凭据清理前必须完成备份与迁移核对。
- **DoD**：活跃代码无 legacy 命令/服务符号，`/api/v1/sync` 与 `.aidu-data` 回归通过，基线只降不升。
- **发布顺序**：同一提交删 UI 引用、命令注册、dispatch、实现与测试，避免半注册；先临时数据目录跑 desktop/server 双 feature，再替换 13 应用镜像。

<a id="p0-5"></a>
## P0-5 · 云代码归档、门禁与部署/当前文档收口

- **目标**：仓库不再把旧 CF/mobile 当活跃交付物，部署路径与 13 实机一致。
- **范围**：`scripts/check.ps1`、`.gitignore`、`.dockerignore`、`docker-compose.yml`、`Dockerfile` 构建上下文、
  `cloud/worker`、`cloud/mobile`、legacy 部署/验证/截图脚本、README/CLAUDE/ARCHITECTURE/DESIGN_CONFORMANCE/ROADMAP/memory。
- **非目标**：不改冻结蓝图 `ARCH_V2_JELLYFIN.md`，不改写 `V2_EXECUTION_LOG.md` 历史；实施完成后只追加记录。
- **实施要点**：
  1. 先从 `check.ps1` 移除 worker/mobile/PWA 版本与生产域名扫描中的 cloud 部分，再移动目录，避免门禁先红。
  2. 只归档 tracked 源码；`node_modules`、`wrangler.toml`、`.wrangler`、部署标记、密钥、KV 数据禁止入库。
  3. 活跃文档删除 CF 同步、六位登录、多后端等现行指引；`SELFHOST_CF.md` / `SELFHOST_VPS.md` 等加 legacy 标记或移入 archive。
  4. compose 改为 `/mnt/14t/aidulc/books:/data/books` 与 `AIDULC_OUT=/data/books`；部署前校验 DB 中 `pack_dir` 全部落在配置根内且存在。
  5. 新增 scoped legacy grep 门禁：活跃路径零命中，archive/测试夹具/说明性注释走显式 allowlist；`/api/v1/sync` 不算违规。
  6. 从 `ux4/ux5_screenshots.mjs` 提取零依赖 `scripts/cdp_client.mjs`，再归档含 legacy 同步场景的旧截图脚本；保留 `sync_schema.ps1`、`import_old_aidu.mjs` 等不相关工具。
- **测试**：`scripts\check.ps1` 在无活跃 `cloud/` 目录时通过；server Docker 构建；compose 静态检查；迁移备份恢复抽测；活跃 grep 门禁。
- **风险/回滚**：目录移动影响脚本/忽略规则；先更新引用再移动。部署只换应用/配置，不移动现有书库文件。
- **DoD**：门禁、构建、部署文档一致；当前 README 不再教用户 CF 同步；archive 不含本机秘密。
- **发布顺序**：先改 check/ignore/文档引用，再移动 cloud 与脚本；先临时目录验证无活跃 cloud 也能构建，最后更新 13 compose 并校验 `pack_dir`。

<a id="p0-6"></a>
## P0-6 · 外部 CF/VPS 资源退役（运维模块）

- **目标**：代码退役并观察后，关闭旧入口，避免旧 PWA/二维码继续制造第二份数据源。
- **范围**：CF Worker `aidulc-sync`、测试/生产 KV、CF Pages `aidulc-mobile`、CF Tunnel/DNS、VPS `aidulc-sync.service` /
  `cloudflared-aidulc.service`、`/srv/aidulc/kv` 与 `/srv/aidulc/cloud-worker`。
- **非目标**：不碰香港节点上的 `sing-box`、`threadfin` 等无关服务；不在本仓库保存任何密钥。
- **实施要点**：盘点所有 backend/用户/token → 确认旧 mobile 无 pending → 导出并核对 → 吊销旧 token →
  发布退役/redirect → 停服 → 保留验证过的备份与迁移记录。
- **测试**：旧端点不可用或明确 redirect；新 13 登录/catalog/sync/推书正常；备份可恢复；无关服务健康。
- **风险/回滚**：远端 KV 删除不可逆；必须先做只读备份和逐用户计数核对。需要用户配合的云端凭证通过私密渠道获取。
- **DoD**：旧入口不再接受写入，迁移签字完成，13 主库连续观察期无丢项/串号。
- **发布顺序**：先只读盘点/备份，再吊销 token 与停止写入，最后停服/删远端资源；每步都可回退到上一阶段，删除 KV 前必须签字。

---

# 六、P1：听书模式（连播 + 睡眠定时）

<a id="p1-1"></a>
## P1-1 · 连续播放队列与跨章切换

- **目标**：新增显式“听书”模式，从当前句开始连续播放，跨章、断点、失败与竞态都有确定行为。
- **范围**：新增 `reader/core/continuous_playback.js`、`reader/views/reader/listening_mode.js`；
  改 `reader/views/reader/player.js`、`reader/views/reader/chapter_loader.js`、`reader/views/reader_view.js`；
  契约只复用 P0-2 的 reading/reading_sessions，不新增播放 API；Media Session 的实际接线归 P1-2。
- **非目标**：不做原生后台音频服务、播客/RSS、自动跳过坏章节；不改变默认精读/逐句跟读行为。
- **现状**：`player.js::loadChapter` 的 `ended` 只尝试回调句末，没有章末事件；`ReaderView._jumpChapter` 只手动切章；
  `stepSentence` 在章内边界直接 return；`_loadChapter` 未 await 音频就绪；无下一章预载。
- **实施要点**：
  1. 纯状态机输入 START / CHAPTER_ENDED / CHAPTER_LOADED / LOAD_FAILED / PAUSE / RESUME / STOP / MANUAL_JUMP / BOOK_END，输出加载、播放、保存、停止、报错动作。
  2. 听书模式强制 `pace=flow`、清除 one-shot/跟读目标，避免与影子重复冲突；关闭听书不悄悄改用户精读偏好。
  3. 章末先保存旧章最终位置，再加载下一章并 await `audioReady`，从首句播放；旧 `ended`/加载结果按 generation 丢弃。
  4. `ChapterLoader` 增加独立 prefetch 缓存，不占用当前章的 `_loadingChapter`；下一章 JSON 在章末前预载，音频预载 hook 由 P1-3 实现。无音频章节可跳过并显示状态，连续无音频/加载失败必须停止并给重试，不能无限跳。
  5. 锁屏 next/prev 在听书模式切章，精读模式保持切句；书末停止并保存最终位置。具体 Media Session 接线在 P1-2 收口。
  6. 所有进度写入复用 P0-2 的 Outbox/会话账单，不在切章时重复累计时长。
- **测试**：纯状态机全转移；fake Audio 的 ended/error/play；重复 ended；快速手动切章；旧 generation；无音频章；书末；暂停恢复；时长只记一次。
- **风险/回滚**：状态机错误会重复/跳章；功能默认关闭，可独立回退。真实后台能力不能由单测证明。
- **DoD**：支持目标设备上跨至少两章连续播放，失败可见可重试，次日同书同位置续播；单句/影子模式回归不变。
- **发布顺序**：先上线纯状态机与 fake Audio 测试，再以默认关闭的听书开关接入 ReaderView；桌面/Android 稳定后再开 iPhone 真机验证。

<a id="p1-2"></a>
## P1-2 · 睡眠定时与锁屏元数据

- **目标**：提供 15 / 30 / 60 分钟 / 本章末定时，并补齐锁屏书名、章节、封面和进度。
- **范围**：新增 `reader/core/sleep_timer.js`、`reader/views/reader/sleep_timer.js`；
  改 `reader/views/reader/listening_mode.js`、`reader/views/reader/media_session.js`、`reader/views/reader/player.js`、相关 CSS。
- **非目标**：不承诺后台 JS 精确淡出；淡出仅前台增强，不是验收条件。
- **现状**：无定时器；Media Session 只有 title/artist/album 和 play/pause/prev/next，未设置 artwork 或 position state。
- **实施要点**：
  1. 定时用绝对 deadline；前台 interval + `timeupdate/ended/visibilitychange` 补检。后台延迟时在首次可执行事件暂停，并明确提示“定时已到”。
  2. “本章末”订阅 P1-1 的章末事件，在加载下一章前停止；与手动暂停/切章/退出阅读器的竞态可取消。
  3. 顶栏显示剩余时间/“本章末”，可取消；用户暂停时倒计时继续，除非显式取消。
  4. MediaMetadata 使用书名、章节名、封面；支持时 `setPositionState`；听书模式 next/prev 切章，精读模式切句；所有能力判断失败静默降级。
- **测试**：deadline 边界、取消、暂停/恢复、本章末不加载下一章、重复事件、Media Session 缺失/部分动作不支持、听书/精读 next/prev 语义。
- **风险/回滚**：iOS/Safari 后台定时器可能冻结；必须真机记录实际停止延迟，不能写“精确到点”。
- **DoD**：四档定时行为可测，锁屏显示正确章节/封面且听书 next/prev 切章；支持设备熄屏连续播放 30 分钟，iOS 限制与实测结果写入报告。
- **发布顺序**：先前台定时与 MediaMetadata，再开“本章末”；后台延迟策略与真机报告同步发布，不先承诺精确淡出。

<a id="p1-3"></a>
## P1-3 · 离线音频预取与设备播放偏好

- **目标**：已下载书在线时也优先用新鲜缓存，下一章提前准备；倍速和耳机延迟按设备记忆。
- **范围**：`reader/services/offline_store.js`、`reader/core/audio_format.js`、新增 `reader/core/playback_prefs.js`、
  `reader/views/reader/player.js`、`reader/views/reader/timing_controller.js`、`reader/views/reader_view.js`；
  只扩展现有 IndexedDB 媒体缓存，不引入新公共 API；P2-5 的 DB v2/manifest 迁移必须在本模块之后。
- **非目标**：不自动下整本 45MB 书包；只预取下一章；不把设备延迟写回全局书包时间轴。
- **现状**：`_offlineAudioUrl` 仅在 `navigator.onLine === false` 时读取 IndexedDB；速度存在用户级 reader settings；
  `TimingController` 调服务端 `timing_offset_set/reset`，不是设备本地偏好。
- **实施要点**：
  1. 缓存键含 `book_id + content_sha256 + audio_variant + path`；在线先验 SHA，新鲜则用 blob URL，过期回源并提示更新。
  2. 听书模式预取下一章选中格式（Opus/AAC），限制并发与体积；配额/下载失败可见，不影响当前章。
  3. 新设备偏好键保存 speed 与按书/章的本地 timing offset；用户设置作为默认值，设备覆盖不同步。
  4. 书包内在偏移仍仅管理员可改；读者校准只影响本设备，清理缓存/重置有明确入口。
- **测试**：在线/离线同源、stale SHA、AAC/Opus 选择、预取取消、配额失败、两设备速度/延迟隔离、重置行为。
- **风险/回滚**：本模块不升 DB_VERSION；新缓存写入 `sha + variant` 键命名空间，旧键只读兼容；P2-5 再统一升级 v2 manifest，避免两次迁移打架。
- **DoD**：飞行模式跨章播放已缓存音频；两台设备可保留不同倍速/延迟；不产生全局时间轴污染。
- **发布顺序**：先加设备偏好与新缓存键（不升 DB_VERSION），双写验证后再开在线缓存优先/下一章预取；旧缓存只读保留，P2-5 的 IndexedDB v2 必须在本模块之后。

---

# 七、P2：专业书库控制台

<a id="p2-1"></a>
## P2-1 · 统一书目可见性、媒体与上传权限

- **目标**：所有读路径执行同一账户可见性策略，媒体/上传不再只靠前端隐藏。
- **范围**：新增 `application/catalog_service.rs::can_view_book`（或等价纯策略）；
  `server/v1_catalog.rs`、`server/v1_books.rs`、`server/dispatch_read.rs`、`server/media.rs`、相关 ACL/测试；
  前端调用点改 `reader/services/library_service.js`、`reader/views/library/cover.js`、`reader/views/reader/player.js`，统一传 edition ID。
- **非目标**：不新增多租户或公网防护；不在这卡做筛选 UI。
- **实施要点**：
  1. catalog、invoke list、v1 list、open、edition lookup、load bookpack/chapter、bundle、media 全部复用同一 `can_view_book`。
  2. 账户 `languages + allowed_tags` 先过滤；管理员管理接口可显式 bypass，但不能复用 reader 策略绕过。
  3. 网页 `import-zip` 与删除/改标签/导出要求 admin；ingest key 只能按既有 manifest/push 权限工作。
  4. `read_image/read_audio` 不再信任客户端 `basePath`，改为 edition ID + 服务端 pack 根 + 规范化相对路径。
  5. 媒体 URL 带 content/pack 版本或 ETag；替换书包后不再返回一年 immutable 旧缓存。
- **测试**：单语种/标签受限账户越权 404；reader/ingest 上传拒绝；任意 `basePath` 读取拒绝；隐藏书媒体拒绝；管理端仍可管理。
- **风险/回滚**：会收紧现有 invoke 行为，可能暴露旧前端依赖；先让所有活跃调用方带 edition ID，再删 basePath 信任。
- **DoD**：同账户在所有入口看到同一书单；知道 ID 也读不到隐藏书；上传/删除/导出角色矩阵全绿。
- **发布顺序**：先加统一策略与拒绝测试，再逐个收紧 list/open/chapter/media；每收紧一个入口先确认活跃前端已带 edition ID，避免误伤现有阅读。

<a id="p2-2"></a>
## P2-2 · Catalog DTO、详情 API 与元数据物化

- **目标**：提供稳定、精简的 catalog/detail 契约，并消除列表全量解析 bookpack 与 N+1。
- **范围**：新增 `application/catalog_service.rs`、`server/v1_admin_books.rs`；
  改 `server/v1_catalog.rs`、`server/v1_books.rs`、`store/editions_repo.rs`、`store/store_mod.rs::migrate_v42_catalog`。
- **非目标**：P2 不新增服务端分页或搜索查询协议；筛选/排序由 P2-4 的纯前端逻辑完成。不把桌面 `library_view.js` 改成服务端控制台。
- **实施要点**：
  1. `GET /api/v1/catalog` 继续只负责账户 ACL 过滤；改显式 DTO，移除 `pack_dir/source_id/profile_id/模型绑定` 等内部字段，补 `created_at/asset_health/cover_url/AAC 明细`；离线体积由 bundle/detail 按音频变体返回，不在无设备上下文的 catalog 里猜。
  2. 最近读只用 per-user `reading_state.last_opened_at`，无记录统一 0/null；禁止 legacy edition 时间串号。
  3. 新增 reader 详情 `GET /api/v1/books/:id` 与 admin 详情 `GET /api/v1/admin/books/:id`，不返回完整 bookpack。
  4. v42 给 editions 增加 sentence/audio/cover/metadata 时间字段；迁移/回填幂等、可恢复，缺文件明确标记；稳态列表不再读整本 bookpack。
  5. 进度用 join 批量取；AAC 状态缓存化并覆盖 `bundled/ready/pending/failed/unavailable/not_applicable`。
  6. catalog/detail 更新 `api_v2_sync.schema.json` 与 `api_v1.schema.json`；admin 批量/存储契约在 P2-6/P2-7 新建 `api_v2_library.schema.json`。
- **测试**：显式 DTO 无内部字段；账户 ACL；legacy 时间隔离；详情正反例；v42 重放；目录请求零全量 bookpack 读取。
- **风险/回滚**：v42 是 schema 变更，升级前热备 + `.aidu-data`；回填大批书籍可能耗时，必须可恢复/可重跑。
- **DoD**：API 契约与实现一致，详情字段齐全，稳态无 N+1/整本解析；P2 不背额外分页协议。
- **发布顺序**：先加 v42 列、向后兼容 DTO 与 detail，再回填元数据；确认 catalog/detail 稳定后才让 P2-4 切数据源，最后移除内部字段与旧宽松投影。

<a id="p2-3"></a>
## P2-3 · 网页上传与 PUT 推书元数据收口

- **目标**：两种入库路径产出相同的语言、标签、作者、SHA 与体积，不再“成功但元数据半写”。
- **范围**：新增 `application/book_ingest_service.rs`；改 `server/media.rs::register_uploaded_zip`、
  `server/v1_books.rs::apply_new_push`、相关 push/upload 测试。
- **非目标**：不改 prep 打包格式，不新增自定义转码参数。
- **实施要点**：统一解析 bookpack 声明 → 校验/规范化 language/tags/author → 计算 SHA/体积 → 原子更新 edition →
  失败返回结构化错误；重推按 G7 保留管理员手工标签并合并声明标签；最终写入重新读取/合并当前 tags，避免陈旧整行 upsert 覆盖并发修改；发 `library-changed`。
- **测试**：网页上传 vs PUT 元数据一致；非英语书不硬编码 en；SHA/体积非空；重推保留管理标签；任何一步失败不报成功。
- **风险/回滚**：历史上传书记录不全，需要 backfill 或明确显示 unknown，不能猜。
- **DoD**：新书两条路径元数据一致，旧书缺口可见，推书/上传失败不会留下半成品。
- **发布顺序**：先让 PUT 与 Web 上传共用 ingest service 并双写校验，再切 `register_uploaded_zip`；旧书回填单独跑，缺文件只标 unknown。

<a id="p2-4"></a>
## P2-4 · 书架搜索、筛选、排序与请求取消

- **目标**：书架真正消费 v1 catalog，具备专业找书体验。
- **范围**：新增 `reader/core/library_query.js`、`reader/views/bookshelf/filters.js`；
  改 `reader/services/library_service.js`、`reader/views/bookshelf_view.js` 与相关样式/测试。
- **非目标**：不在书架放管理删除/批量标签；移动视觉收口归 P3。
- **实施要点**：search（title/author/tags）/language/tag/progress/sort 状态与 URL 同步；debounce + AbortController/request generation 防旧响应覆盖；
  从已授权 catalog 数据派生 facet 与标签选项；空态/错误态/重置可用；进度角标用规范化 percent，最近读不读 legacy edition 时间。
- **测试**：纯 query 序列化；DOM 冒烟；并发搜索旧响应不覆盖；筛选结果与 catalog 数据一致；无结果可恢复。
- **风险/回滚**：v1 catalog 未上线前必须 feature flag/隐藏新控件，不能出现点了没反应的 UI。
- **DoD**：找书路径完整，筛选排序可深链接恢复，旧请求不串状态，所有按钮有反馈。
- **发布顺序**：先切 v1 catalog 与纯 query，再逐个开搜索/标签/进度/排序；未完成的筛选不显示，避免半套 UI。

<a id="p2-5"></a>
## P2-5 · 书详情抽屉与离线书包可靠性

- **目标**：详情信息完整，离线状态真实，飞行模式能重建书架并打开书。
- **范围**：新增 `reader/views/bookshelf/{book_detail_drawer,offline_controls}.js`、`reader/core/offline_download_core.js`；
  改 `reader/services/offline_store.js`、`reader/ipc/bridge.js::offlineFallback`、`server/v1_catalog.rs::get_bundle`。
- **非目标**：普通用户详情不做导出/删除/重跑/转码；只显示只读信息与离线操作，管理动作去 dashboard。
- **实施要点**：
  1. 详情显示封面、作者、语种、标签、章节/句数、时长、服务器占用、离线包估算、SHA、AAC、asset health、per-user 进度与客户端离线状态。
  2. IndexedDB v2 的 books 记录增加 `user_id`；离线书架按当前账户过滤，换账号不串缓存。
  3. 离线状态显式 `none/downloading/ready/stale/incomplete/corrupt/released`；manifest 记录 expected/missing/failed 文件，下载先 staging，全文件校验后才写 ready。
  4. IndexedDB 保存 catalog 快照供离线书架；离线 bookpack 返回 `{bookpack,basePath,bookId,offline:true}` 与阅读器契约一致。
  5. 正确枚举 bundled `audio_aac/`，按设备选择可播放 URL 和实际字节；根目录封面也纳入离线包。
  6. stale 刷新先校验新 SHA，再替换/清理旧章节与媒体；释放跨 books/chapters/media/`bookpack:<id>` KV 清理并返回 freed/errors。
  7. 区分逻辑下载字节、IndexedDB 内容估算与 `navigator.storage.estimate()` 的 origin quota，不冒充精确物理占用。
- **测试**：中断/404/配额不足不 ready；换账号不串缓存；离线书架/阅读器形状；AAC-only 离线可播；stale prune；释放失败可重试；长详情与缺封面。
- **风险/回滚**：IndexedDB 版本升级要兼容旧库；失败必须保留可用旧包，不能先删后下。
- **DoD**：飞行模式可找书、开书、听已缓存音频；任何 partial/stale/corrupt 状态如实可见，释放不留下不可见孤儿。
- **发布顺序**：先加 IndexedDB v2 兼容迁移与 manifest 校验，再开详情抽屉/离线状态；旧包保持只读，确认新下载完整后才切 ready 判定。

<a id="p2-6"></a>
## P2-6 · 管理台批量标签

- **目标**：管理员可安全地批量改书库标签，并理解可见性影响。
- **范围**：`store/editions_repo.rs::apply_tag_operation`、新 `server/v1_admin_books.rs`、
  `reader/views/admin/{books_section,book_tags_panel}.js`、契约与测试。
- **非目标**：不做全局标签重命名/删除域；不复用 highlight tags。
- **实施要点**：`GET /api/v1/admin/book-tags` 与 `POST /api/v1/admin/books/batch-tags`；
  先校验全部 ID，再事务应用 add/remove/replace；trim、大小写不敏感去重、数量/长度上限；幂等；
  发 `library-changed`；移除标签前提示可能对受限账户隐藏该书。
- **测试**：admin/reader 权限；未知 ID 全失败不部分写；重复操作幂等；字段不被误改；事件与可见性变化。
- **风险/回滚**：标签直接控制 allowed_tags 可见性，误删影响面大；确认文案必须列出影响。
- **DoD**：批量操作原子、可撤销（重新 apply），UI 显示更新数量与可见性提醒。
- **发布顺序**：先上 repo 事务/API/权限测试，再开管理台选择与标签面板；单本 PATCH 也先规范化并补 changed 返回。

<a id="p2-7"></a>
## P2-7 · 存储用量、Web 导出与删除语义

- **目标**：管理台能看到真实存储，导出不爆内存，删除不误报成功也不误删学习数据。
- **范围**：新增 `application/library_storage_service.rs`、`reader/views/admin/storage_panel.js`；
  改 `application/library_asset_service.rs`、`application/book_transfer_service.rs`、`server/v1_admin.rs`、
  `server/v1_books.rs`、`reader/views/admin/books_section.js`。
- **非目标**：不在薄客户端书详情暴露全局删除；不做自定义转码。
- **实施要点**：
  1. `GET /api/v1/admin/storage?refresh=false` 按 `/data` 与书包实际卷返回 total/free/used、`capacity_known/scan_errors`，再分 pack/transcode/temp/database/orphan/每书；shared `pack_dir` 只计一次。
  2. `spawn_blocking` 扫描 + TTL 缓存，按 import/replace/delete/transcode 失效；缺文件/权限/损坏 JSON 显示 unknown/error，不伪装 0；Linux 容量不能复用当前恒返 0 的 `disk_free_bytes`。
  3. 使用实际配置路径，明确 `/data/books` 与 transcode 根；区分记录 `pack_size_bytes`、实测 pack bytes、transcode bytes 与离线包逻辑大小。
  4. Web 导出接已有 admin 端点，修掉 `LibraryService.exportBook` 调不存在的 `book_export` invoke；ZIP 构建与 HTTP 响应流式化，避免整包 `Vec` 缓冲。
  5. 删除确认显示“保留 N 条 highlights 与 vocab，删除进度/书签/日累计/文件”；返回文件清理失败，不静默成功。
  6. 删除在同一事务清 reading_sessions（与日累计语义一致）；服务端拒绝不存在 edition 的迟到会话；发 `library-changed`，客户端标记/清理离线副本。
  7. 共享 pack 目录继续保护；transcode 与正在运行任务需要防竞态；孤儿只展示，不自动删。
- **测试**：shared pack 不重复计；双卷容量/扫描错误；缺文件/权限失败可见；导出 Content-Disposition/流式响应；删除保留笔记/词汇；文件删除失败不报完成；离线副本状态更新。
- **风险/回滚**：删除是数据丢失敏感路径，先扩展现有 6 个单测再改；导出/扫描不得阻塞 axum runtime。
- **DoD**：总/每书用量可解释，导出可下载且内存有界，删除提示与实际一致，失败可见。
- **发布顺序**：先上只读 storage/流式 export，再改删除结果与文案；删除语义单测/事务测试全绿后才在管理台启用新确认流程。

---

# 八、P3：390×844 移动端走查

<a id="p3-1"></a>
## P3-1 · 390×844 CDP 验收基线与截图报告

- **目标**：先建立可重复、可量化的 P3 基线，不靠“看起来没问题”。
- **范围**：新增 `scripts/p3_mobile_acceptance.mjs`，复用 P0-5 提取的 `scripts/cdp_client.mjs`；
  新增 `docs/measurements/v2-mobile-390/` 报告与精选截图。
- **非目标**：不引入 Playwright/Service Worker/前端构建链；本卡不改 UI。
- **实施要点**：
  1. 390×844 / DPR3 / mobile+touch，加 375×812、844×390、768×1024 coarse-pointer 与 760/767.98/768/800 边界。
  2. 真实 loopback server fixture：admin/reader、多语种、长标题、ready/partial/no-audio、due vocab、notes/bookmarks、persisted bench。
  3. 断言根页面无横向溢出、可见交互目标 ≥44×44、末尾控件不被底栏挡、安全区、浮层退出、模态可滚动/焦点、关键触控流程。
  4. 截图与 JSON 报告记录 selector/rect/scrollWidth/target size/失败原因；允许显式横向滚动容器，不允许 document 溢出。
  5. 本卡脚本可非阻断运行并生成 baseline；P3 收尾后再接入 `check.ps1`，Chrome 缺失必须明确失败，不得静默跳过。
- **测试**：脚本在 fixture 上稳定产出报告；旧 `cloud/mobile` 420×860 证据不计入。
- **风险/回滚**：headless 的 safe-area 为零，不能代替真机；报告必须区分 headless 与 device。
- **DoD**：每个失败有复现步骤并映射到 P3-2/P3-3/P3-4，截图包可复查。
- **发布顺序**：先以非阻断脚本产出 baseline，修复期间持续重跑；P3 收尾后再接入 `check.ps1`，Chrome 缺失明确失败。

<a id="p3-2"></a>
## P3-2 · 触控语义、模态与阅读器浮层生命周期

- **目标**：手机能完成核心交互，退出页面不残留遮挡。
- **范围**：`reader/views/review_view.js`、`reader/components/modal.js`、`reader/views/vocab_view.js`、
  `reader/views/reader_view.js::cleanup`、`reader/views/reader/{settings_overlay,support_panel,command_palette}.js`、
  新增 `reader/views/reader/mobile_toolbar.js`、相关 smoke/CDP 测试；听书/定时按钮的最终接入由 P3-4 负责。
- **非目标**：本卡不做完整 CSS 视觉收口。
- **实施要点**：
  1. 复习卡改语义 button/role=button，支持 tap/click 翻面，保留 250ms 评分锁；输入框聚焦时禁用全局快捷键。
  2. `AiduModal.confirm` 返回稳定 `{close,box,overlay}` 或支持 body 表单，修掉 edit-meaning 输入从未挂载的问题；smoke stub 与生产 API 一致。
  3. ReaderView.cleanup 统一关闭/移除 dictionary、highlights、bookmarks、stats、command palette、chapter menu、silent card、onboard。
  4. 新移动 toolbar/more sheet 提供模式切换、书签、笔记、搜索、统计、静默卡、校准；bench 模式必须能触控退出。
  5. 所有自定义可点元素改语义按钮并补 44×44 hit area。
- **测试**：真实点击/touch 翻卡；编辑输入可见且聚焦；每个浮层打开后返回书架/学习均无残留；键盘输入不触发快捷键。
- **风险/回滚**：modal API 影响面广，先加生产 DOM 测试再改调用方；不允许 stub 掩盖真实返回形状。
- **DoD**：触控可完成复习、查词、阅读模式切换与所有 more 操作；路由退出无 body 浮层泄漏。
- **发布顺序**：先修 modal API 与复习触控，再集中清理浮层，最后加 mobile toolbar；每步都用真实 Chrome 触控回归。

<a id="p3-3"></a>
## P3-3 · 登录/书架/学习/管理页响应式收口

- **目标**：Client 壳与各页面在 390×844 下可滚动、可点、可读，底栏不遮挡。
- **范围**：`reader/styles/{app,mobile,library,settings,prep}.css`、`reader/styles/tokens.css`、
  `reader/views/{shell_view,auth/login_view,study/study_view,vocab_view,admin_view}.js`、admin sections；
  角色路由补 `src-tauri/src/domain/runtime_profile.rs`、`src-tauri/src/server/mod.rs`、
  `reader/core/runtime_modules.js`、`reader/main.js` 与 reader 可达的“我的”页面。
- **非目标**：不重做桌面视觉；不做完整屏幕阅读器认证；PWA 暂保持 `portrait-primary`，安装态横屏解锁不在本轮。
- **实施要点**：
  1. `#app` 用 `100dvh` + `100vh` fallback；auth mode 可滚动；bottom sheet 用 `visualViewport`，粗指针不自动聚焦弹键盘。
  2. 顶/左/右安全区；toast 偏移到底栏之上；隐藏底栏时移除预留 padding；补全局唯一 `.hidden` 规则，消灭“两套状态同时显示”。
  3. 长书名/用户名/URL `min-width:0` + wrap；多语种胶囊、vocab 工具栏/批量栏、modal 行/select 允许换行或内部横滚。
  4. 交互目标统一 44×44 token；移动输入/textarea ≥16px 防 iOS 自动缩放；宽屏 coarse-pointer 也保持触控尺寸。
  5. reader 角色新增可达“我的”账户/数据页，不再复用不可达的 admin 路由；后端 modules、前端守卫、底栏与测试 fixture 同步。
  6. `study → vocab → review` 共用“学习”激活态；开始复习设置 `reviewFocus`；服务端隐藏桌面备份/补发音等死路动作；深链接 tab 自动滚入可视区。
  7. 模态加 max-height/内部滚动/背景锁/焦点圈，长表单在软键盘打开时动作仍可达；native prompt 改 app modal 或明确接受。
- **测试**：CDP 各页 root overflow/target/底栏/键盘模拟；长文本 fixture；管理员与 reader 两角色；reader 访问 admin 被拒而 me 可达；桌面与 844×390 回归截图。
- **风险/回滚**：全局 CSS 容易误伤桌面，所有改动限定 mobile media/component 作用域并跑边界宽度；角色模块改动必须前后端同提交。
- **DoD**：390×844 各页无意外横滚，最后控件可达，触控目标达标，键盘打开不挡提交；reader 有可达“我的”，学习/复习导航一致。
- **发布顺序**：先补 me 路由与角色测试，再修 auth/shell，再逐页收口；P2 新 UI 稳定后才做最终 admin/reader 截图签字。

<a id="p3-4"></a>
## P3-4 · 阅读器移动布局、触控入口与真机签字

- **目标**：阅读器核心操作单手可达，长文/浮层/播放控制在窄屏不重叠。
- **范围**：`reader/styles/{reader,mobile,tokens}.css`、`reader/components/atomic_block.js`、
  `reader/views/reader/{highlights,bookmarks,settings_overlay,listening_mode,sleep_timer}.js`、`reader/views/reader_view.js`。
- **非目标**：不承诺所有浏览器熄屏后台音频；该限制在 P1 真机矩阵中明示。
- **实施要点**：
  1. 去掉移动端双层 `.reader-content` 水平 padding；长 token `overflow-wrap:anywhere`。
  2. 句子工具、设置项、章节菜单、返回/设置按钮达到 44×44；触屏不依赖 hover/double-click。
  3. 触屏隐藏/弱化 chapter ruler，章节标题菜单为主；书签/笔记/校准有触控入口。
  4. highlights/weekly panel 宽度改 viewport-relative 或 bottom sheet；selection capture toolbar 钳制在屏幕内。
  5. 全局 play 与 follow bar 错开；reader top/left/right/bottom safe-area 完整；autoscroll 用 visible viewport。
  6. 文本选择在触屏完成后也能出现捕获工具条；所有抽屉支持触摸关闭。
- **测试**：三种阅读模式、bench 进出、dict/highlights/bookmarks/stats/settings/follow 全开合；听书/睡眠定时控件不重叠；长串/27px 儿童字；CDP touch 选择；iOS Safari/PWA + Android Chrome 真机。
- **风险/回滚**：iOS 选择手柄、软键盘、安全区只能在真机确认；headless 通过不等于设备通过。
- **DoD**：390×844 阅读器无意外横滚，核心控制 44px 且单手可达，浮层不重叠；真机报告与截图归档。
- **发布顺序**：先修几何/触控尺寸，再接 P1 听书/定时/缓存状态，最后 iPhone/Android 真机签字；headless 通过不提前宣称完成。

---

# 九、API / 契约影响总表

| 模块 | 契约影响 | 兼容策略 |
|---|---|---|
| P0-1 | 无公共 HTTP API；`.aidu-data` 导入/导出语义修正 | 文件版本不变；旧混合包需显式确认目标账户 |
| P0-2 | `/api/v1/sync` 请求增加 `client_id`，响应增加逐项结果 | 加法兼容；老服务端无逐项结果时客户端保守不清批 |
| P0-4 | 删除 legacy `/api/invoke/sync_*` 与旧配对入口 | 先移除 UI 调用；旧命令返回明确不可用，不静默成功；不属于新 v1 学习同步契约 |
| P1-1～P1-3 | 无新增公共 HTTP API | 播放状态机、定时器、设备偏好均在前端；阅读数据仍走 P0-2 的 sync 契约 |
| P2-1 | 无新端点；list/open/chapter/media/upload 收紧权限 | 隐藏资源统一 404；先迁移活跃调用方，再移除 basePath 信任 |
| P2-2 | catalog 改显式 DTO；新增 reader/admin detail | 移除内部字段属于收紧；先让唯一活跃书架切到 v1，再删 invoke 宽松投影 |
| P2-3 | 无新端点；upload/PUT 元数据语义统一 | 老书缺口标 unknown；重推保留管理员标签 |
| P2-5 | bundle 增加 manifest/required/hash/真实变体字节 | 增量字段；旧客户端忽略新字段，新客户端按 manifest 校验 |
| P2-6 | 新增 admin book-tags / batch-tags | 新端点，仅 admin；原子、幂等 |
| P2-7 | 新增 admin storage；导出改流式响应；删除结果结构化 | 新端点；导出保持 admin-only 与现有 URL，删除失败不再报成功 |
| P3-1/P3-2/P3-4 | 无公共 API 变化 | 纯前端/测试工具 |
| P3-3 | runtime modules 增加 reader 可达的 `me` | 加法兼容；后端声明与前端路由同发布，避免 reader 落到不可达页面 |

# 十、发布与回滚通用流程

1. **先备份**：涉及 DB/IndexedDB/部署路径的模块，先热备 SQLite、导出 `.aidu-data`、记录书包与旧 KV 备份位置。
2. **先服务端后客户端**：API 加法模块先部署服务端并跑契约测试，再启用新 UI；删除旧接口必须等所有调用方归零。
3. **新行为默认关**：听书模式、新筛选 UI、移动 sheet 等先显式开启；失败可一键回到旧路径。
4. **临时环境实测**：先用临时数据目录/端口跑真实二进制与浏览器流程，禁止把 fixture 写进 13 生产库。
5. **小流量观察**：13 上先验证登录、catalog、sync、推书、离线与备份，再扩大使用；P0-6 停旧服务前额外观察。
6. **回滚不拆数据**：代码/镜像可回退；schema 与 IndexedDB 迁移必须向后兼容或带恢复脚本，不能靠删库回滚。

# 十一、全局风险与回滚

| 风险 | 控制 |
|---|---|
| 撤旧同步后远端孤词丢失 | 先盘点所有 backend/用户/token，逐用户计数与抽样字段核对，KV 只读备份，观察期后才停服 |
| `.aidu-data` 修复改变旧包语义 | 不猜历史混合包归属；明确目标账户并二次确认；保留原包 |
| Outbox 改契约带来兼容问题 | additive `client_id/results`；无逐项结果时保守不清批；重复重放必须幂等 |
| v42 元数据回填慢或失败 | 升级前热备；回填幂等可恢复；缺文件标记 unknown，不伪造 0/成功 |
| 连续播放与单句/影子模式打架 | 独立纯状态机 + 显式听书开关；generation 防旧 ended 事件；加载失败停止并给重试 |
| 浏览器后台定时器不可靠 | 播放不依赖 setTimeout；章末用 media ended + 预载；睡眠定时按 deadline 在可执行事件补停，真机记录限制 |
| 标签误删导致书从受限账户消失 | 批量前预览影响、确认文案、事务应用、`library-changed` 通知 |
| 存储扫描重复计共享目录/阻塞 runtime | shared dir 去重、pack/transcode 分列、`spawn_blocking`、缓存失效 |
| 移动 CSS 回归桌面 | 断点边界 + 桌面截图 + mobile 作用域；禁止裸色值和新增硬编码尺寸绕过 token |
| DOM stub 造成假通过 | 关键触控/模态/布局用真实 Chrome/CDP；smoke stub 必须复刻生产 API 形状 |

# 十二、每个模块的通用完成定义

- [ ] 代码、契约、测试、当前文档在同一模块内同步更新；按逻辑可拆提交，但每个提交不自相矛盾；没有未接线按钮或半套 API。
- [ ] `scripts\check.ps1` 全绿；Rust 测试保持 `--test-threads=1`；server feature 单独通过。
- [ ] 涉及 schema 先热备，迁移重放测试通过；不调高任何基线。
- [ ] 新增/修改 API 有权限、失败、幂等、兼容测试，不只测 happy path。
- [ ] UI 模块有 loading/empty/error/offline 状态与真实交互证据。
- [ ] 涉及 13 的模块先在临时端口/临时数据目录实测，再保留数据换应用；不把测试数据写进生产库。
- [ ] 完成后更新 `V2_EVOLUTION_PLAN.md` 勾选，并向 `V2_EXECUTION_LOG.md` 追加真实结果、偏离和截图/报告路径。
