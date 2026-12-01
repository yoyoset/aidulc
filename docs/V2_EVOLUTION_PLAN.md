# Aidulc 进化计划：单主库 + 瘦客户端（活跃清单）

> 文档分工：[ARCH_V2_JELLYFIN.md](ARCH_V2_JELLYFIN.md) 是冻结蓝图，
> [V2_EXECUTION_LOG.md](V2_EXECUTION_LOG.md) 只追加实施结果，
> 本文件是下一步总览与勾选清单；详细实施卡、接口契约与 work package 见 [V2_MODULE_PLANS.md](V2_MODULE_PLANS.md)。
> 模块按 Phase → Module → Work Package 三级拆分：21 个模块、57 个可单独合并的 WP；每个 WP 必须有契约、测试与回滚。
>
> 一句话：**一台主库（13）+ N 个客户端**。书库、账户、生词、笔记全在主库；
> 备料、阅读、学习都是独立客户端连主库。香港/CF 同步服务器与 `ROOT_SECRET` 工作流退役，
> 内网客户端统一“服务器地址 + 账户登录”。

## 当前状态（2026-12-01）

- **代码侧 21 个模块/57 WP 已落地**（逐项证据见 [V2_EXECUTION_LOG.md](V2_EXECUTION_LOG.md)，
  状态表见 [V2_MODULE_PLANS.md](V2_MODULE_PLANS.md) 顶部）。
- **13 已部署**：schema `v42`、容器 healthy、新前端（`me`/书架筛选/详情/播放菜单/手机工具条）
  在 Pixel 6 真机验证；部署与回滚见 [DEPLOY_13.md](DEPLOY_13.md)。
- **门禁**：`.\scripts\check.ps1` 22 项全 PASS；桌面 397/1 ignored、server 36、vitest 269；
  P3 基线 0 阻断（登录/书架/学习/我的/阅读器/管理台四分区：溢出 0、`<44px` 目标 0）。
- **范围决定**：iPhone Safari/PWA 矩阵按用户要求**暂缓**，不影响已交付功能。
- **剩余**：P0-1c 的 13 临时环境迁移演练（需要管理员口令/临时账号；对生产库写入，未擅自执行）。

## 一、最终形态

```text
主库 (13 :8115)
  ├── data.db: 账户 / 书目元信息 / 阅读进度 / 词汇 SRS / 精读笔记 / 墓碑
  ├── 书包仓 (/data/books ← /mnt/14t/aidulc/books): bookpack + Opus/AAC + 封面
  ├── /api/v1/*: 会话鉴权 → 按账户过滤 → catalog / bundle / sync / study / admin
  └── #/dashboard: 成员 / 标签 / Ingest Key / AI / 热备与迁移 / 存储

客户端 (电脑 / 平板 / 手机 Web & PWA)
  ├── #/login      账户口令/PIN（六位配对码退役）
  ├── 书架         搜索 / 筛选 / 排序 / 书详情 / 离线下载与释放
  ├── 阅读器       精读跟读 + 听书连播 + 睡眠定时
  ├── 学习         SRS + 跨书语料笔记 + 离线 Outbox
  ├── 我的         账户 / 连接状态 / 数据导出与阅读偏好
  └── Prep Studio  只做书: 体检 → GPU 备料 → 查重 → Ingest Key 推书
```

设计铁律：

1. 个人数据只认服务端会话，不认请求参数里的 `userId`。
2. 阅读行为不写书库表；最近读来自 per-user `reading_state`。
3. 删书不删 `highlights` / `vocab`；删除提示必须如实。
4. 多端同步是字段级合并 + 幂等时长账单 + LWW/墓碑，不再整包覆盖。
5. 内网 `http://` 下离线走 IndexedDB，不使用 Service Worker / Cache Storage。
6. 薄客户端不承载备料、转码、全局删除等管理职责；管理动作留在 `#/dashboard`。
7. 模块连接走 Provider/Consumer 契约：外部 `/api/v1`，内部 application service，前端 service facade；内部模块之间不互相发 HTTP。

## 二、审计后的默认决策

| 议题 | 默认决策 |
|---|---|
| 六位配对码 | 全部移除（旧 CF 与新服设备配对）；保留账户会话、设备吊销、Ingest Key |
| `AIDULC_AUTH_TOKEN` | 保留为应急引导/恢复手段，不当普通同步凭据 |
| 睡眠定时 | 15 / 30 / 60 分钟 / 本章末 |
| 淡出 | 仅前台增强，不作为后台 DoD |
| 书详情 | 普通用户只读；导出/删除/改标签/存储管理在 dashboard；不做重跑/转码 |
| 进度筛选 | `unread / started / last-chapter`，不新增“已完成”语义 |
| 13 部署路径 | `/mnt/14t/aidulc/books:/data/books`，保持现有 `pack_dir` 零迁移 |
| P3 E2E | 零依赖 CDP，不引入 Playwright |
| P3 横屏 | 浏览器 844×390 必须可操作；PWA 暂保持 `portrait-primary`，安装态横屏解锁不在本轮 |

> 这些默认值用于排模块，不阻塞开工；改决策只影响对应模块。

## 三、必须记住的审计修正

1. **新同步还没全接线**：目前只有 highlights 入 Outbox，reading/vocab/SRS 仍直连 invoke；P0-2 未完成前不能撤旧同步兜底。
2. **同步游标会截断**：pull 每实体最多 2000 条但 `server_time=now`，客户端直接推进 cursor 会漏数据；P0-2a 必须改 `next_since/has_more`。
3. **阅读时长会双计**：`reading_save` 仍写 `reading_daily`，再接 `reading_sessions` 会重复；P0-2b 必须收敛为唯一记账路径。
4. **`.aidu-data` 有账户隔离缺口**：导出可能包含全库摘录，导入可能写错账户；先修再用作迁移保证。
5. **P2 是安全问题，不只是 UI 缺口**：活跃 list/open/chapter/media 未统一执行账户可见性，网页上传缺 admin 校验。
6. **离线“已缓存”不可信**：部分下载失败也会写 ready；离线 bookpack 返回形状与阅读器不一致；AAC 包可能缺音频。
7. **P3 有触控阻断**：复习卡不能触摸翻面、编辑模态输入不挂载、阅读器隐藏操作但无替代、body 浮层退出不清理；reader 角色还没有可达的“我的”页。
8. **六位配对码已退役**：新服登录第②步、`PairingStore`、读者配对 UI 已删除；push token 改为 `api_ingest_key_create`。
9. **后台播放不能靠 JS 定时器保证**：P1 必须用媒体事件 + 预载 + 真机矩阵，明确 iOS/Safari 限制。
10. **“全站搜不到旧术语”不可作为字面 DoD**：只检查活跃运行时代码、测试和当前文档；archive 与执行历史豁免。
11. **仓库 compose 与 13 实机路径不一致**：按保留 `/data/books/*` 数据路径的原则统一。

## 四、模块清单

> 状态：除 P0-1 的 13 迁移演练外全部完成（2026-12-01）。每个模块独立验收、部署、回滚；模块内按 work package 逐个合并，每个 WP 都要有契约、测试、开关和回滚。完成后在本表勾选，并向执行记录追加证据。

### P0 · 契约基线 + 退役香港/CF 同步概念

- [x] [P0-0 · 契约基线、F29 与 golden fixtures](V2_MODULE_PLANS.md#p0-0)
- [~] [P0-1 · `.aidu-data` 账户隔离与导入合并修复](V2_MODULE_PLANS.md#p0-1)
- [x] [P0-2 · 新同步全链路接线与部分失败确认](V2_MODULE_PLANS.md#p0-2)
- [x] [P0-3 · 连接状态面板替换旧同步 UI](V2_MODULE_PLANS.md#p0-3)
- [x] [P0-4 · 原子删除旧同步运行时、六位配对与命令](V2_MODULE_PLANS.md#p0-4)
- [x] [P0-5 · 云代码归档、门禁与部署/当前文档收口](V2_MODULE_PLANS.md#p0-5)
- [x] [P0-6 · 外部 CF/VPS 资源退役](V2_MODULE_PLANS.md#p0-6)

> 2026-11-30：P0-0a/0b 契约基线已落地，P0-0c 的 golden fixtures 与解析门禁已落地（服务端双向契约断言待各 API 落地时补）；P0-1a/1b 已落地（导出隔离、导入目标/LWW、服务端目标账户修正）；P0-1c 的显式目标账户 UI、混合包警告、混合包单测与演练清单已落地，真实 13 临时环境演练待走；P0-2a 的逐项结果、entity cursor、has_more 与客户端保守清 Outbox 已落地；P0-2b 的阅读位置 Outbox、阅读时长账单和 Web 双计收敛已落地；P0-2c/2d 已接线（评分/摘录走 Outbox + 镜像）。P0-3 的服务端连接面板、顶栏真实状态与 last-success 持久化已落地。P0-4 已删除旧同步 Rust 运行时、legacy 命令、前端旧同步 UI、六位配对；push token 改名 `api_ingest_key_create`。P0-6 已实测 13：无旧 CF/Worker/KV 目录，13 即主库。其余模块仍不勾选。

### P1 · 听书模式（连播 + 睡眠定时）

- [x] [P1-1 · 连续播放队列与跨章切换](V2_MODULE_PLANS.md#p1-1)
- [x] [P1-2 · 睡眠定时与锁屏元数据](V2_MODULE_PLANS.md#p1-2)
- [x] [P1-3 · 离线音频预取与设备播放偏好](V2_MODULE_PLANS.md#p1-3)

### P2 · 专业书库控制台

- [x] [P2-1 · 统一书目可见性、媒体与上传权限](V2_MODULE_PLANS.md#p2-1)
- [x] [P2-2 · Catalog DTO、详情 API 与元数据物化](V2_MODULE_PLANS.md#p2-2)
- [x] [P2-3 · 网页上传与 PUT 推书元数据收口](V2_MODULE_PLANS.md#p2-3)
- [x] [P2-4 · 书架搜索、筛选、排序与请求取消](V2_MODULE_PLANS.md#p2-4)
- [x] [P2-5 · 书详情抽屉与离线书包可靠性](V2_MODULE_PLANS.md#p2-5)
- [x] [P2-6 · 管理台批量标签](V2_MODULE_PLANS.md#p2-6)
- [x] [P2-7 · 存储用量、Web 导出与删除语义](V2_MODULE_PLANS.md#p2-7)

### P3 · 390×844 移动端走查

- [x] [P3-1 · 390×844 CDP 验收基线与截图报告](V2_MODULE_PLANS.md#p3-1)
- [x] [P3-2 · 触控语义、模态与阅读器浮层生命周期](V2_MODULE_PLANS.md#p3-2)
- [x] [P3-3 · 登录/书架/学习/管理页响应式收口与 me](V2_MODULE_PLANS.md#p3-3)
- [x] [P3-4 · 阅读器移动布局、触控入口、Android APK 与真机签字](V2_MODULE_PLANS.md#p3-4)

> 2026-11-30：Android WebView 薄客户端 APK 已产出并安装到 Pixel 6；390×844 登录页截图已归档。P3-4 的阅读器布局/触控/听书/定时真机矩阵仍未完成，模块不勾选。
>
> 2026-12-01（最终）：21 个模块/57 WP 代码侧已全部落地并勾选；P0-1 的 13 临时环境迁移演练
> 仍待管理员口令/临时账号。13 已部署 schema 42，Pixel 6 真机验证书架/我的/阅读器；
> iPhone Safari/PWA 与软键盘矩阵按用户要求暂缓。P2-2b/2c、P2-3、P2-4 请求守卫、P2-5 v2、
> P2-6/2-7 UI、P3-2/P3-3 均已完成，证据见 `V2_EXECUTION_LOG.md` 与 `V2_MODULE_PLANS.md` 总表。

## 五、推荐执行顺序

1. **P0-0 → P0-1 + P0-2**：先冻结契约/F29/golden fixtures，再修数据安全与同步接线；P0-2 先做 2a 契约与分页，再逐域接线。
2. **P0-3 → P0-4 → P0-5**：先上替代面板，再原子删旧运行时与六位配对，最后归档/部署收口；P0-6 已在 2026-11-30 审计关闭（13 即主库，无旧 CF/Worker/KV）。
3. **P1-1 → P1-2**：先连续播放与定时；**P1-3 完成后再做 P2-5**，避免 IndexedDB 迁移冲突。
4. **P2-1 → P2-2/P2-3 → P2-4～P2-7**：先授权和契约，再 UI。
5. **P3-1 的 fixture/断言可提前准备**，P0-5 提取 CDP helper 后跑正式 baseline；P3-2～P3-4 在对应新 UI 稳定后收口，最终 admin/reader 双角色真机签字。
6. **P0-6 最后执行**：旧 CF/VPS 停服前必须完成迁移核对、备份恢复抽测与观察期签字。

## 六、明确不做

- 公网暴露与完整防护体系、多服务器漫游。
- 播客 RSS、自定义转码参数、原生 iOS App 壳；Android 只保留 `android/` WebView 薄壳。
- 在薄客户端书详情放重跑备料/转码/全局删除。
- 用 `overflow-x:hidden` 或旧 `cloud/mobile` 截图制造 P3 假通过。
- 为让门禁变绿调高 clippy / 文件行数 / 函数行数基线。

## 七、验证方式

```powershell
scripts\check.ps1
cd src-tauri
cargo test --no-default-features --features server --lib -- --test-threads=1 server::
```

- 每个模块先跑临时数据目录/临时端口的真实二进制冒烟，再上 13。
- Rust 测试必须 `--test-threads=1`；schema 改动跑 `sync_schema.ps1 -Verify`；每个 WP 至少一条可执行验收命令。
- 新增/修改 API 必须验证：未登录、越权、隐藏资源、重复重放、部分失败、分页边界。
- P1 记录桌面 Chrome / Android Chrome PWA / iPhone Safari 与 standalone PWA 的后台播放结果。
- P3 记录“角色 × 页面 × 状态 × 视口”截图和 JSON 测量；headless 与真机证据分开。
- 13 部署前热备 SQLite、`.aidu-data`、书包与旧 KV；只换应用，不临时搬库。
