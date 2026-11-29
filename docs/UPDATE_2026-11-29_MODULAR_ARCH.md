# aidulc 模块化架构升级方案（2026-11-29 过渡版 · 已被 2.0 定案取代）

> **⚠ 归档提示（2026-11-29 下午）**：本方案（“单前端特性开关 + 设备配对码 + 顶栏切成员 + 保留外部 CF 同步”）经复盘仍存在职责混杂与逻辑缺口，**已被正式定案 [ARCH_V2_JELLYFIN.md](ARCH_V2_JELLYFIN.md)（Jellyfin 模式：单中枢服务端 + `#/dashboard` 控制台 + 多端纯净阅读/学习 Client + 独立制片台）取代**。本文仅保留供追溯 Phase 1–4 既有提交记录，后续开发一律以 `ARCH_V2_JELLYFIN.md` 为准。

> 原状态：承接 [EVALUATION_2026-11-28_DECOUPLE.md](EVALUATION_2026-11-28_DECOUPLE.md) Phase 1–3 产物。
> Rev.1（初稿）经 2026-11-29 代码级审查，发现 4 处与代码现状不符的事实错误、3 处安全缺口、5 处工程性缺失，已在本版逐条修正（审查记录见 §〇；Rev.1 未入库，被本版直接覆盖）。
>
> 核心目标：结束“把桌面单体外壳硬塞进 Docker”的补丁式适配，拆为**独立备料台 / 书包与账号中枢 / 多端轻量阅读端 / 管理中心**四模块；无 GPU 的服务端零向导零报错、手机端可用、API Key 一处配置全端复用且**明文 Key 永不下发客户端**、备料台一键幂等推书。

---

## 执行进度（按阶段更新）

| 阶段 | 状态 | 落地提交 / 验证 |
|---|---|---|
| Phase 1a 服务端模块化与纯净界面 | ✅ 已完成 (2026-11-29) | `runtime_profile.rs` + `runtime_capabilities`、`runtime_modules.js` + `main.js` 状态机、`bookshelf_view.js`、`admin_view.js`；门禁 + 视图冒烟 17 条 |
| Phase 1b 安全与稳健基线 | ✅ 已完成 (2026-11-29) | `api_tokens` v39 + `server/acl.rs` + 配对/限流/Cookie、`ServeFile` 流式媒体、流式上传 + staging；server 集成测试 17 条 |
| Phase 2 移动端与 PWA | 🟡 代码已落地 (2026-11-29)，实机验收待做 | `audio_format.js`/AAC 转码/`mobile.css`/底部 Tab/Media Session/manifest 已提交; **§八第 0 步 (iPhone iOS 版本/Opus 可播性/AAC 句首偏差) 还没做**, DoD 暂不勾 |
| Phase 3 一键幂等推书 | 🟡 代码已落地 (2026-11-29)，手机端待走查 | `PUT/GET/DELETE /api/v1/books` + v40 迁移 + 桌面推送面板/菜单; 本机实测 45.6 MB 首推 5.5 s、重推 unchanged; \"手机书架自动出现并播放\" 未在真机验证 |
| Phase 4 v1 收敛 / 纯备料台 / Colab | 🟡 大部分已落地 (2026-11-29) | v1 reading/vocab/dict/ai.chat、纯备料台切换、Colab Notebook 已完成; **分片续传、备料端直出 AAC 按触发条件不做** |

> 1b 备注: 「媒体播放内存不随文件增长」由 `ServeFile` + 206 集成测试保证; 100 MB 实机监控数据仍待上线前按 DoD 记录一次。


---

## 〇、Rev.1 审查记录（2026-11-29，均已对照代码核实）

| # | 级别 | 问题 | 证据（实测/读码） | 本版处理 |
|---|---|---|---|---|
| R1 | 🔴 安全 | `GET /api/v1/ai/credentials` 向客户端下发明文 Key，与原则 4“不落明文 Key 到客户端”自相矛盾；且全站只有一个共享口令，任何持口令的手机都能拉走 Key | `server/auth.rs` 只有单一 `AIDULC_AUTH_TOKEN` | 删除该接口；改为**服务端代调**（§3.4），引入作用域令牌（§四） |
| R2 | 🔴 安全 | 登录 Cookie 直接存原始口令；口令比较非恒定时间；登录无限流；鉴权开启与否全站同权（任何设备都能改 Key、删书、导入覆盖数据） | `auth.rs:105` `aidulc_token={expected}`；`auth.rs:38` `b == expected` | §四 鉴权与信任模型 |
| R3 | 🔴 稳健 | 书包上传标称“流式”，实为整包读入内存（上限 512 MB）；媒体直出对 `Range: bytes=0-`（浏览器播放音频的默认请求）会把整个文件读进内存，且在 async 线程里做阻塞 IO | `media.rs:128` `field.bytes()`；`media.rs:90` `vec![0u8; len]`、`media.rs:104` `std::fs::read` | §3.4 / §五 改为落盘流式 + `ServeFile` |
| R4 | 🟠 事实 | “扩展桌面端 `runtime_capabilities`”——桌面端**没有**此命令，只有返回模型路径的 `runtime_config` | `commands/misc.rs:13`；`ipc/registry.rs:550` | 桌面端**新增**命令，与服务端共用同一个纯函数（§3.1） |
| R5 | 🟠 事实 | `POST /api/v1/books/import-zip`“已存在”——实际只有 `/api/books/import-zip`，无任何 `/api/v1` 路由 | `server/mod.rs:70-93` | 推书协议在 Phase 3 直接落 v1（§3.5） |
| R6 | 🟠 事实 | Phase 1 引用 `/api/v1/dict/lookup`，但 v1 排在 Phase 4，阶段依赖倒置 | 原文 §2 原则 4 vs §四 Phase 4 | Phase 1 查词走现有 invoke `word_lookup`；v1 按阶段落地 |
| R7 | 🟠 事实 | 把 `models` 当成路由级模块——前端 `#/models` 只是重定向到设置页的 tab | `reader/main.js:179-182` | 模块表区分“路由模块”与“设置分区”（§3.1） |
| R8 | 🟠 设计 | 重复推送同一本书会产生 `xxx_2`、`xxx_3` 副本（书 ID 取自上传文件名），重推后阅读进度挂在旧副本上 | `media.rs:173-191` | 推书幂等协议（§3.5） |
| R9 | 🟠 设计 | 纯备料台模式不含 `reader`，备料完成后**无法预览校对就推送** | 原文 §3.1 `prep-workbench` | 加入 `reader`（预览用） |
| R10 | 🟠 兼容 | 书包音频为 Ogg Opus，**iOS/Safari < 18.4 的 `<audio>` 不支持**，iPhone 上会静默无声 | Safari 18.4 起才支持 Ogg 容器（WebKit 发布说明 / caniuse，需实机复核） | 三档兼容：原生 Opus / AAC（服务端转码或书包自带）/ 显式提示（§3.2-3', §3.4-6） |
| R11 | 🟡 工程 | “断点也用 `tokens.css` 变量”不可行：CSS 自定义属性不能用于 `@media` 条件 | CSS 规范限制 | 断点字面量集中在 `mobile.css` 一处 + JS 常量单源（§3.2） |
| R12 | 🟡 门禁 | `check.ps1` 不编译 `--features server`，服务端代码在 Windows 开发机上会静默腐烂 | `scripts/check.ps1` 无 server/features 项 | 门禁新增 server 编译与集成测试（§六） |
| R13 | 🟡 设计 | `mode`/`modules`/`features` 三者语义重叠，前后端都可推导 → 两个真相源 | 原文 §3.1 | 后端单点推导，前端只消费 `modules`（§3.1） |
| R14 | 🟡 体系 | 缺：错误码模型、API 版本与兼容策略、备份/升级/回滚、非功能指标、风险登记、阶段完成定义（DoD） | — | §五～§九 补齐 |

### 用户拍板（2026-11-29）

| 待决项 | 决定 | 落点 |
|---|---|---|
| 新增 `api_tokens` 表 | ✅ 同意 | §四 |
| iOS 音频兼容 | ✅ **三档全部支持**：原生 Opus → 服务端 AAC 转码 → 备料端可选直出 AAC，升级系统只作最后提示 | §3.2-3、§3.4-6 |
| 公网接入 | ✅ **自有服务器策略**：公网流量经自有 VPS 反代 + 私有隧道到 13，不走 Cloudflare 边缘，不受其 100 MB 请求体限制 | §3.5-3、§七-1 |

> 原 §一 所述 5 个现状问题经核实均成立（如 `wizard_service::get_state` 新库返回 `(0,"not_started")` 而 `dispatch_system.rs:152` 只判 `"pending"`；`@media` 全站仅 `app.css` 2 处 + `settings.css` 1 处；`dictionary_panel.js:116` 仍有“重置本地模型并重试”）。本版不再复述，直接进入设计。

---

## 一、新架构总览：四模块解耦体系

```mermaid
flowchart LR
    subgraph PREP["A 独立备料台 (GPU 电脑 / Colab)"]
        P1["原书导入与体检"] --> P2["本地 LLM/TTS 备料队列"] --> P3["预览校对"] --> P4["瘦身打包 + 幂等推送"]
    end
    subgraph HUB["B 书包与账号中枢 (13 Docker aidulc-server)"]
        H1["书包仓库 (落盘流式接收 / Range 直出)"]
        H2["作用域令牌 + AI 代调 (Key 只在服务端)"]
        H3["唯一阅读数据主库 (进度/书签/摘录/生词/词典缓存)"]
        H4["API: /api/invoke (内部) + /api/v1 (对外稳定契约)"]
    end
    subgraph READER["C 多端阅读端 (手机/平板/电脑浏览器, 未来 App)"]
        R1["纯净书架"] --> R2["三模式精读与跟读"] --> R3["生词本与 SRS"]
    end
    subgraph ADMIN["D 管理中心 (admin 作用域)"]
        A1["AI 查词服务"]
        A2["书包与设备令牌"]
        A3["成员 / 同步 / 备份"]
    end
    P4 -- "PUT /api/v1/books/{origin} (push 令牌)" --> H1
    H1 --> H4
    H2 --> H4
    H3 --> H4
    H4 <--> READER
    H4 <--> ADMIN
```

### 六条硬设计原则

1. **单点推导，前端只消费结果**：运行形态由后端纯函数 `features → mode → modules` 一次推导；前端只按 `modules` 挂载路由与导航，不读 `features` 做页面级特判（组件内细粒度开关除外，如查词面板是否显示本地模型按钮）。
2. **服务端是“部署形态”不是“硬件探测”**：Docker 镜像不含 Python/CUDA，服务端恒为 `reader-server`，不做 GPU 探测，不出现任何模型/硬件/数据目录入口。“无 GPU 自动降级”只对**桌面端**有意义（见 §3.6）。
3. **生产态与消费态分离**：服务端/手机只有「书架 · 阅读器 · 生词本 · 我的」；备料台专注「原书 · 备料 · 预览 · 推送」。
4. **密钥不出服务端**：在线 API Key 只存服务端 `secrets.json`（0600）；所有客户端（Web、手机、备料台）需要 AI 能力时一律走服务端代调，**任何接口都不返回明文 Key**。
5. **最小权限**：令牌分 `admin` / `reader` / `push` 三种作用域，改配置、删数据、发令牌只认 `admin`（§四）。
6. **移动优先 + 失败可见**：`< 768px` 切移动 Shell；任何“能力不支持”（如 iOS 不能播 Opus、AI 未配置）都显式告诉用户原因与出路，杜绝“后台失败用户以为成功”。

---

## 二、数据所有权与真相源（新增）

| 数据 | 真相源 | 其他端的角色 |
|---|---|---|
| 进度 / 书签 / 摘录 / 生词 SRS / 个人词典缓存 | **13 服务端 SQLite（唯一主库）** | Web/手机只读写服务端；手机背单词 PWA 经现有 `cloud/worker` 协议 v1 同步（一行不改） |
| 成品书包文件 | 13 `out_dir`（建议挂 `/mnt/14t`） | 备料台只推不读 |
| 原书、备料中间产物（`audio_raw/`、`checkpoints/`）、本地模型 | 备料台本机 | 永不上传 |
| 在线 AI Endpoint/Model/Key | 13 `config.toml` + `secrets.json` | 备料台默认仍可保留本机 Key（现状兼容），Phase 4 起可改为代调 |

- **桌面 `desktop-full` 模式是独立的离线单机**，其阅读数据**不会**自动并入 13；需要时用现有 `.aidu-data` 导出 → 13 管理页导入（`transfer_service` 按 `updatedAt` 新者胜合并）。`prep-workbench` 模式不产生阅读数据，从根上避免双主库。
- **成员（`users`）不是安全边界**：同一家庭信任域内的“身份切换”，`userId` 由客户端传入。需要隔离的场景请用不同部署，本方案不做（§十）。

---

## 三、模块详细设计

### 3.1 运行形态与模块声明协议

#### 1) 推导链（后端唯一实现）

新增纯逻辑 `src-tauri/src/domain/runtime_profile.rs`（零 IO，单测覆盖三种形态 × 关键特性组合），桌面命令与服务端接口**共用**：

```rust
pub fn derive(mode: Mode, f: &Features) -> Vec<&'static str>  // 返回 modules
```

- 服务端：`mode = reader-server`（编译期 feature `server` 决定）。
- 桌面端：`mode` 来自 `config.toml` 的 `app_mode`（`desktop-full` 默认 / `prep-workbench`）；`features` 由运行时探测（侧车可用、GPU 可用等）。
- **新增**桌面命令 `runtime_capabilities`（`commands/misc.rs` + `ipc/registry.rs` + `main.rs`，注意 registry `path` 字段同步），与服务端返回同一结构。

#### 2) 模块注册表（唯一权威，前端路由与导航据此生成）

| 模块 id | 路由 | desktop-full | prep-workbench | reader-server | 说明 |
|---|---|:-:|:-:|:-:|---|
| `library` | `#/library` | ✅ | ✅ | — | 原书 → 译本两层，生产态 |
| `bookshelf` | `#/bookshelf` | — | — | ✅ | 只平铺可读成品 |
| `reader` | `#/reader` | ✅ | ✅（预览校对） | ✅ | |
| `vocab` | `#/vocab`（含 `#/review` 重定向） | ✅ | — | ✅ | |
| `prep` | `#/prep` | ✅ | ✅ | — | |
| `settings` | `#/settings`（含 `#/models` 重定向） | ✅ | ✅ | — | 内部 tab 由 `features` 控制：`local_models=false` 不渲染「模型与依赖」 |
| `admin` | `#/admin` | — | — | ✅ | 分区按令牌作用域显示（§3.3） |
| `wizard` | `#/wizard` | ✅ | ✅ | — | |

#### 3) 接口结构

`GET /api/capabilities`（**公开**，未登录可访问，只给启动必需信息，不泄露配置）：

```json
{ "ok": true, "data": {
  "runtime": "server", "mode": "reader-server",
  "api_version": "1", "server_version": "0.x.y",
  "auth_required": true
}}
```

`runtime_capabilities`（invoke / 桌面命令，**登录后**）：

```json
{
  "runtime": "server", "mode": "reader-server", "api_version": "1",
  "scope": "reader",
  "modules": ["bookshelf", "reader", "vocab", "admin"],
  "features": {
    "local_gpu_prep": false, "local_llm_dict": false, "local_tts_daemon": false,
    "local_models": false, "native_file_dialog": false, "data_root_management": false,
    "book_upload_import": true, "remote_push": false, "auth_required": true,
    "audio_aac": true
  },
  "bookpack_schema": { "min": 1, "max": 1 },
  "ai_lookup": { "configured": true, "enabled": true, "model": "deepseek-chat" }
}
```

- 字段一律**只增不改不删**（Rev.1 的 `local_gpu_prep` 等保留兼容现有 `main.js`）。
- `bookpack_schema` 供备料台推送前做兼容预检，避免传完 45 MB 才被拒。

#### 4) 前端启动状态机（`reader/main.js` 重构）

```mermaid
stateDiagram-v2
    [*] --> Probe: 拉公开 capabilities
    Probe --> Login: auth_required 且无有效会话
    Probe --> Caps: 无需鉴权或已登录
    Login --> Caps: 登录或配对成功
    Caps --> Mount: 拉 runtime_capabilities 并只注册启用模块
    Mount --> DesktopChecks: 含 wizard 模块
    Mount --> Route: 不含 wizard
    DesktopChecks --> Route: 数据根检查 / 向导 / 迁移提示
    Route --> [*]: 进入 defaultRoute
    Probe --> Fatal: Web 环境拉取失败
    Fatal --> Probe: 用户点重试
```

- 新增零 DOM 纯逻辑 `reader/core/runtime_modules.js`（+ `reader/tests/runtime_modules.test.js`）：`hasModule()` / `defaultRoute()` / `guardRoute(route)`（未启用模块静默重定向到 `defaultRoute`）。
- **失败兜底规则**：桌面端（`__TAURI__` 存在）拉取失败 → 回退 `desktop-full`（保持现状可用）；Web 端拉取失败 → 显示错误与重试，**绝不回退成完整桌面界面**。
- `main.js` 改为路由表驱动 `{ module, route, create }`，**只实例化启用模块的视图**（现状是 7 个视图全部预先 new 出来）。

### 3.2 模块 C：多端阅读端（`reader/`）

#### 1) Shell 双形态
- **≥ 768px**：保留顶部横向导航；`reader-server` 下为 `[品牌][成员] | 书架 · 生词本 | 同步状态 · 我的`。
- **< 768px**：顶栏 48px 单行（标题/返回 + 成员与同步点）；底部 Tab 栏 `56px + env(safe-area-inset-bottom)`：**书架 / 生词本 / 我的**；进入阅读器或专注复习时隐藏 Tab 栏。
- **断点单源**：CSS 自定义属性不能用于 `@media`，因此断点字面量只允许出现在 `reader/styles/mobile.css`；JS 侧统一用 `reader/core/viewport.js` 导出的同值常量 `matchMedia('(max-width: 767.98px)')`。触控行为另用 `(hover: none) and (pointer: coarse)` 判定，不与宽度耦合（横屏平板 ≥768 但仍是触控）。
- 高度用 `100dvh`（规避 iOS 地址栏伸缩），底部抽屉弹出时用 `visualViewport` 处理软键盘遮挡。

#### 2) 纯净书架（`views/bookshelf_view.js`，新文件，< 600 行）
- 平铺全部可读成品，无“原书 / 创建译本 / 重跑”；顶部「最近阅读」+ 搜索。
- 空书架两步引导：① 上传书包（admin 作用域可见）；② “如何从备料台一键推送”（跳管理页推送说明）。
- 订阅 SSE `library-changed`，推书完成后已打开的书架**自动刷新**，不依赖用户手动刷新。

#### 3) 阅读器移动端
- **不往 `reader_view.js`（1191 行，豁免文件）里堆移动端逻辑**：新增 `views/reader/mobile_toolbar.js` 等子模块，`reader_view.js` 只做装配。
- 窄屏顶栏：返回 · 章节标题（点开目录）· 播放 · 更多（三模式/字号/摘录）。
- 查词面板（`dictionary_panel.js`）：窄屏变 Bottom Sheet（≤ 65vh，点遮罩关闭）；`features.local_llm_dict=false` 时**不渲染** 111–146 行的本地模型重置/显存提示，AI 未配置时给“去 我的 → AI 查词”单步链接（reader 作用域显示“请联系管理员配置”）。
- 跟读条贴底大按钮；接入 **Media Session API**（锁屏/耳机线控的播放、上一句、下一句）。

#### 3') 音频三档兼容（用户定案：全部支持）

| 档 | 条件 | 来源 |
|---|---|---|
| ① 原生 Opus | `canPlayType('audio/ogg; codecs=opus')` 非空（Android、桌面、iOS ≥ 18.4） | 书包 `audio/*.opus`，零额外开销 |
| ② AAC | ① 不支持（iOS < 18.4 等） | 优先用书包自带 `audio_aac/*.m4a`（备料端可选直出）；没有则用服务端转码缓存（§3.4-6） |
| ③ 提示 | ①② 都不可用（转码失败/进行中） | 明确提示“朗读正在转换，约 N 秒”或“转换失败，可升级 iOS 至 18.4+”，绝不静默无声 |

- 前端新增零 DOM 纯逻辑 `reader/core/audio_format.js`：输入 `canPlayType` 结果与书包/服务端声明的可用格式，输出选用格式与 URL（`?fmt=aac`）；Vitest 覆盖三档。
- `bookpack.readAudio` 统一经它取地址，阅读器与生词本发音共用，不在各视图里判断。
- **时间轴对齐风险**：AAC 编码器有约 2112 采样（48 kHz 下 ≈ 44 ms）的前置延迟，m4a 靠 edit list 抵消。句级高亮/跟读依赖精确时间轴，**必须实测** iPhone 上 AAC 与 Opus 同一句的起点偏差；若 > 30 ms，由转码侧写入固定补偿并在 `audio_format.js` 输出 `offset_ms` 交给现有 `timing_offsets.js`。

#### 4) 生词本与复习
- 卡片单列；复习三栏在窄屏堆叠为闪卡 + 底部四个评分大按钮（忘 / 模糊 / 记得 / 秒懂）。

#### 5) PWA（Phase 2 只做 manifest，不做 Service Worker）
- 新增 `reader/manifest.webmanifest` + `apple-mobile-web-app-*` meta，支持“添加到主屏幕”全屏运行。
- **暂不引入 Service Worker**：SW 缓存是部署后“前端不更新”的经典坑，且离线阅读不在本期范围；如后续引入，缓存名必须绑 `app_version`，且永不缓存 `/api/*`。
- 注意：iOS 主屏幕模式与 Safari 的 Cookie 存储隔离，首次打开需重新登录 → 用设备配对链接/二维码解决（§四）。

### 3.3 模块 D：管理中心（`views/admin_view.js`，替代服务端下的 `SettingsView`）

`SettingsView` 继续完整服务桌面端，零破坏。`AdminView` 分区**按作用域渲染**，前端隐藏只是体验，**后端按作用域强制校验**：

| 分区 | 内容 | reader | admin |
|---|---|:-:|:-:|
| 阅读偏好 | 主题/强调色/字号/行距（复用 `SettingsReadingTab`） | ✅ | ✅ |
| 成员 | 切换（reader）/ 增删（admin） | 切换 | ✅ |
| 账户 | 当前设备名、退出登录 | ✅ | ✅ |
| AI 查词服务 | Endpoint、Model、Key（只显示“已配置/末 4 位”）、开关、测试连接 | 只读状态 | ✅ |
| 书包管理 | 上传 .zip、清单（书名/体积/章句数/来源/推送时间）、删除 | — | ✅ |
| 设备与令牌 | 添加设备（生成配对链接/二维码）、列出设备（名称/作用域/最近使用）、吊销；备料台推送令牌 | — | ✅ |
| 同步与备份 | CF Worker 同步（复用 `SettingsSyncTab`）、`.aidu-data` 导出/导入 | 导出 | ✅ |

手机端 Tab 名为「我的」，不叫「管理」（reader 设备不应看到管理语义）。

### 3.4 模块 B：书包与账号中枢（`src-tauri/src/server/`）

1. **向导**：`handle_wizard_state` 在服务端恒返回 `{ status: "done", skipped_in_server: true }`，步数用 `wizard_service` 导出的常量，不写魔法数字（现状 `set_step(3)` 与 Rev.1 文档 `step 6` 已不一致）。前端在 `reader-server` 下根本不注册 `wizard`，此修复是双保险。
2. **查词**：`dispatch_dict.rs::handle_word_lookup` 链路 ECDICT → 个人缓存 → 服务端 Key 代调 → 写回个人缓存（不进 `dict_base`，遵守既有产品决定）；未配置时返回错误码 `AI_NOT_CONFIGURED`，文案不提本地模型。
3. **AI 代调替代 Key 下发**：删除 Rev.1 的 `GET /api/v1/ai/credentials`。备料台若需要在线整本外发能力，Phase 4 提供 `POST /api/v1/ai/chat`（push 作用域，服务端注入 Key、限速、记日志）；在此之前备料台沿用本机凭据库中的 Key（现状）。
4. **媒体直出**：改用 `tower_http::services::ServeFile`（流式、Range、`Last-Modified`/`If-Modified-Since`），替换手写的整段读入内存实现；`safe_join` 防穿越逻辑保留。媒体 URL 带书包修订号 `?v=<sha8>`，响应 `Cache-Control: private, max-age=31536000, immutable`，手机重复打开零流量。
5. **书包删除**：`DELETE /api/v1/books/{edition_id}`（admin）→ 复用 `library_asset_service::delete_edition`（已有单测锁定的级联删除，不另写 SQL）+ 删除 pack 目录（含转码缓存）。
6. **AAC 转码服务**（`application/audio_transcode_service.rs` + 服务端后台线程）：
   - 镜像加入 ffmpeg（选精简静态构建，只需 libopus 解码 + AAC 编码；镜像体积预算放宽到 ≤ 200 MB，实测后回填）。
   - **导入时预转**：书包入库后若无 `audio_aac/`，排入低优先级队列（单并发、`nice`），逐文件转 `out/<id>/.cache/aac/*.m4a`（单声道 48 kbps，先写临时名再原子 rename）；进度经 SSE `transcode-progress` 广播，书架卡片显示“iPhone 兼容音频准备中”。
   - **按需兜底**：请求 `?fmt=aac` 而该文件尚未转好时，立即插队转这一个文件并返回 `202 { retry_after_ms }`，前端显示 ③ 档提示后自动重试；不阻塞请求线程。
   - 能力声明 `runtime_capabilities.features.audio_aac = true`，书包清单返回每本 `aac_status: ready | pending | failed | bundled`。
   - 转码不写数据库表（状态由缓存文件存在性推导），**不新增存储所有权**。

### 3.5 模块 A：备料台与幂等推书

#### 1) 推送协议（Phase 3 直接落 v1）

```
PUT /api/v1/books/{origin_id}
Authorization: Bearer <push 令牌>
X-Content-SHA256: <整包 sha256>
Content-Type: application/zip      (body 即 zip 原始字节，流式)
```

| 情况 | 结果 |
|---|---|
| `origin_id` 不存在 | `201 Created`，新建 edition |
| 存在且 sha 相同 | `200 OK` `{ unchanged: true }`，零写入 |
| 存在且 sha 不同 | 原地替换 pack，**保留服务端 `edition_id`**（阅读进度/书签/生词出处不丢），`200 OK` `{ replaced: true }`；若章节/句数变化，响应附 `layout_changed: true`，前端提示“进度位置可能偏移” |
| `bookpack` 版本超出 `bookpack_schema` | `422 UNSUPPORTED_BOOKPACK_VERSION` |
| 超大小上限 | `413 PAYLOAD_TOO_LARGE` |

- `origin_id` = 备料台本机 `edition_id`（稳定）；服务端在 `editions` 记 `origin_id` 与 `content_sha256`（新增列 + 迁移，**唯一写者仍是 `editions_repo.rs`**）。
- 旧 `POST /api/books/import-zip` 保留为网页手动上传入口（无 origin，按文件名生成 id，现状行为）。

#### 2) 服务端接收流水线（同样用于网页上传）

```
流式写 data/tmp/upload-*.zip（边写边算 sha256，超上限立即中止）
 → 校验 sha → 解压到 out_dir/.staging-<id>/（enclosed_name 防穿越 + 条目数/解压总量上限防 zip 炸弹）
 → 校验 bookpack.json 版本与必需文件，丢弃 audio_raw/ checkpoints/（防备料台漏剔）
 → 原子 rename 为正式目录（替换时先 rename 旧目录为 .trash，成功后删除）
 → 写库 → SSE 广播 library-changed
任一步失败：清理 tmp/staging，返回明确错误码；服务启动时清扫遗留 tmp/staging/.trash
```

#### 3) 公网推送：自有服务器策略（用户定案）
- 公网入口走自有 VPS 反代（拓扑见 §七-1），**不经 Cloudflare 边缘**，因此不受其 100 MB 请求体限制；反代 `client_max_body_size` 与服务端上限统一设为 1 GB。
- 推送地址二选一由备料台自动探测：内网能连 `10.1.1.13:8115` 就直推（快），否则走公网域名（Colab 永远走公网）。
- 分片续传降级为**可选项**：仅当实测 VPS 线路推送 45 MB 失败率高（如 Colab → 香港 VPS 不稳）时才在 Phase 4 实现，不再预设必做。

#### 4) 桌面端
- `config.toml` 存 `remote_server_url`；推送令牌存系统凭据库（`credentials.rs`，Windows Credential Manager）。
- 「测试连接」：`GET /api/capabilities`（连通 + 版本）→ `runtime_capabilities`（令牌有效 + 作用域为 push + `bookpack_schema` 兼容）。
- `services/remote_push.rs`：复用现有瘦身打包 → 流式 PUT，进度经 `EventSink` 回传；失败分类为“网络不可达 / 令牌失效 / 版本不兼容 / 体积超限 / 服务端错误”，每类给人话出路。
- 入口：译本卡片与备料完成提示上的「推送到服务器」；推送状态（未推送 / 已是最新 / 本地有更新）显示在卡片上。

### 3.6 桌面端运行形态

- `desktop-full`（默认，现状）与 `prep-workbench`（设置里切换，重启生效）。
- 桌面端无 GPU 时**不隐藏**备料入口（CPU 也可能跑、且用户需要知道为什么慢），而是在备料台与向导里给出“未检测到可用显卡，建议使用 Colab 或推送到服务器”的说明——这是对 Rev.1 原则 2 的修正：静默隐藏只适用于服务端这种“确定不可能”的场景。

---

## 四、鉴权与信任模型（新增，Phase 1b 必须完成，公网暴露前的硬门槛）

### 1) 令牌体系

| 作用域 | 获得方式 | 能做 | 不能做 |
|---|---|---|---|
| `admin` | 环境变量 `AIDULC_AUTH_TOKEN`（引导口令，兼容现状）登录后签发 | 全部 | — |
| `reader` | admin 在「设备与令牌」生成一次性配对链接/二维码，手机打开即签发 | 读书、查词、生词、摘录、进度、切换成员、导出个人备份 | 改 AI 配置、删书、上传书包、导入覆盖、增删成员、管理令牌 |
| `push` | admin 生成后填入备料台 | `PUT /api/v1/books/*`、`runtime_capabilities`、（Phase 4）`/api/v1/ai/chat` | 读取阅读数据 |

- 设备令牌存 SHA-256 摘要于新表 `api_tokens`（名称/作用域/创建/最近使用/吊销），**唯一写者 `store/api_tokens_repo.rs`**，加迁移并更新 [CLAUDE.md](../CLAUDE.md) 存储所有权表。这推翻了 Rev.1“不新增表”的约束，理由：无表则无法逐设备吊销，丢一部手机就得全家改口令。
- Cookie 内放签发的设备令牌，**不再是引导口令本身**；`HttpOnly; SameSite=Lax`，经 HTTPS（`X-Forwarded-Proto: https` 或 `AIDULC_COOKIE_SECURE=1`）时加 `Secure`。
- 比较一律恒定时间；登录/配对失败按 IP 限流（如 10 次/10 分钟 → `429`）。
- **反代后的来源 IP**：新增 `AIDULC_TRUST_PROXY`（取值同 `cloud/worker`：不设 / `1` 信任 `X-Forwarded-For` 最右一跳）。不设时经 VPS 反代的所有请求都来自隧道地址，5 次失败会把全家锁住——这是 [SELFHOST_VPS.md](SELFHOST_VPS.md) 已实测踩过的坑，照搬结论。只信任来自隧道对端地址的转发头。
- CSRF：状态变更接口只接受 `application/json` 或带 Bearer 的请求，结合 `SameSite=Lax` 足以覆盖本场景。
- 未设置 `AIDULC_AUTH_TOKEN` = 内网信任模式：启动日志与管理页顶部红色常驻提示“未启用鉴权，切勿接入公网反代”。

### 2) 作用域在后端的落点
- 鉴权中间件解析出 `Principal { token_id, scope }` 注入请求；`dispatch_command` 前按**命令 → 所需作用域**静态表校验（表放 `server/acl.rs`，单测覆盖每条写命令），未列入表的命令默认要求 `admin`（默认拒绝，新增命令不会意外对 reader 开放）。

---

## 五、API 体系与契约（新增）

| 面 | 用途 | 兼容承诺 |
|---|---|---|
| `/api/invoke/:cmd` | 随镜像打包的 Web 阅读器内部 RPC，与前端同版本发布 | **无**对外兼容承诺，可随版本调整 |
| `/api/v1/*` | 备料台、Colab、未来手机 App 等**外部客户端** | 语义化版本；v1 内只增不破坏；破坏性变更开 `/api/v2` 并保留 v1 至少一个大版本 |
| `/api/capabilities`、`/api/health`、`/api/auth/*`、`/api/events` | 基础设施 | 字段只增 |

- **契约文件**：`contracts/api_v1.schema.json`（沿用 `contracts/` 单一契约源的仓库约定），Rust 集成测试对响应做 schema 校验。
- **错误模型**（v1 必须使用正确 HTTP 状态码；invoke 维持现有 200 + `ok:false` 以兼容前端）：

```json
{ "ok": false, "error": { "code": "AI_NOT_CONFIGURED", "message": "人话摘要", "detail": "技术细节(可选)" } }
```

  错误码最小集：`AUTH_REQUIRED`(401) / `FORBIDDEN`(403) / `NOT_FOUND`(404) / `CONFLICT`(409) / `PAYLOAD_TOO_LARGE`(413) / `UNSUPPORTED_BOOKPACK_VERSION`(422) / `RATE_LIMITED`(429) / `AI_NOT_CONFIGURED`(503) / `UPSTREAM_AI_ERROR`(502) / `INTERNAL`(500)。
- **v1 路由清单**（按阶段落地）：

| 路由 | 作用域 | 阶段 |
|---|---|---|
| `PUT /api/v1/books/{origin_id}` | push | 3 |
| `GET /api/v1/books`、`DELETE /api/v1/books/{id}` | reader / admin | 3 |
| `GET /api/v1/books/{id}/pack`、`GET /api/v1/books/{id}/media/*` | reader | 4（media 现有 `/api/books/...` 保留） |
| `GET/PUT /api/v1/reading/{id}`、`GET/POST /api/v1/vocab`、`POST /api/v1/dict/lookup` | reader | 4 |
| `POST /api/v1/ai/chat`、分片上传 `/api/v1/uploads/*` | push | 4（按需） |

所有 v1 路由复用 `store/*_repo.rs` 与 `application/*`，不绕过存储所有权。

---

## 六、质量保障与门禁（新增）

### 1) 测试分层

| 层 | 内容 | 工具 |
|---|---|---|
| 纯逻辑 | `runtime_profile::derive` 三形态矩阵；`runtime_modules.js` 路由守卫/默认路由；`viewport.js` | `cargo test` / `vitest` |
| 服务端集成 | 用 `tower::ServiceExt::oneshot` 直接驱动 `build_router`（临时数据目录，无网络）：作用域矩阵（无令牌/reader/push/admin × 每类接口）、推书幂等三分支 + 进度保留、Range（`bytes=0-`、区间、越界 416）、zip 穿越/炸弹拒绝、向导恒 done | `cargo test --features server` |
| 契约 | v1 响应对 `contracts/api_v1.schema.json` 校验 | 同上 |
| 端到端 | 扩充 [SMOKE_NEW_USER.md](SMOKE_NEW_USER.md)：服务端空卷首启、配对手机、推书、手机全流程；375×812 / 390×844 / 768×1024 三视口截图归档 | 手工 + 截图（暂不引入 Playwright，见 §九 D6） |

### 2) `scripts/check.ps1` 新增项
- `cargo check --no-default-features --features server --bin aidulc-server`（**需先实测 Windows 上能否编过**，不能则记入坑并改在 Docker 构建中跑）。
- `cargo test --features server ...server::`（集成测试，仍 `--test-threads=1`）。
- 既有门禁（单文件 600 行 / 单函数 150 行、超标函数基线 15、clippy 基线 7、CSS 零裸 `#hex`）全部不调高。

---

## 七、部署、运维与非功能指标（新增）

### 1) 公网接入拓扑（自有服务器策略）

```mermaid
flowchart LR
    U["手机/外网浏览器/Colab"] -- "HTTPS read.viiyd.com" --> V["自有 VPS: Caddy 或 nginx (TLS 终结, 1 GB 请求体上限)"]
    V -- "WireGuard 私有隧道 (13 主动出站)" --> S["13: aidulc-server :8115"]
    L["内网设备/本机备料台"] -- "http 10.1.1.13:8115" --> S
```

- **13 主动出站建隧道**（WireGuard 首选，frp 备选），13 不开任何公网入站端口；aidulc-server 只信任隧道对端的 `X-Forwarded-*`。
- TLS 在 VPS 终结（ACME 证书），透传 `X-Forwarded-Proto: https` → Cookie 自动加 `Secure`。
- **已知坑（需先实测再定端口）**：现有香港 VPS（`149.104.29.84`）面板有独立入站防火墙，**公网 80 被劫持到服务商 lander**（2026-08-10 实测，见 [SELFHOST_VPS.md](SELFHOST_VPS.md)），所以当时同步服务才改走 CF Tunnel。上线前必须实测：443/自定义端口能否入站、ACME 用 TLS-ALPN 还是 DNS-01 签证书；若该机入站全被拦，则换一台入站干净的自有 VPS，而不是退回 CF。
- **带宽**：外网读书时音频全部经 VPS 中转；依赖 §3.4-4 的 `immutable` 缓存把重复流量压到接近零。上线后记录一本书完整听一遍的 VPS 流量。
- 现有 `sync.viiyd.com`（CF Tunnel → VPS 上的 worker）不受影响，本次不迁移。

### 1') 发布与回滚
- 镜像打标签 `aidulc:<版本>-<gitsha>`，不再只用 `aidulc:local`；13 上保留上一版镜像。
- **升级前必备份**：数据库迁移只前进不后退。回滚 = 恢复升级前备份 + 切回上一版镜像。
- 容器以非 root 用户运行（UID 与 `/opt/aidulc/data` 属主一致）。

### 2) 备份
- SQLite 在线备份必须用 `VACUUM INTO` 或 `sqlite3 .backup`，**不能直接 `cp` 运行中的 WAL 库**；连同 `secrets.json`、`config.toml` 每日一份、保留 14 天。书包目录体积大且可由备料台重推，按需单独备份。
- 首次上线后做一次**恢复演练**并记录耗时。

### 3) 可观测性
- `/api/health` 区分存活与就绪：`{ ok, version, db: "ok", schema_version }`。
- 日志带请求 ID、命令名、耗时、作用域，**永不记录 Key 与令牌**；确认日志轮转（现状需核实）。

### 4) 非功能指标（目标值，Phase 验收时实测填写）

| 指标 | 目标 |
|---|---|
| 手机 4G 首屏可交互 | ≤ 3 s |
| 内网点击播放到出声 | ≤ 1 s |
| 内网推送 45 MB 书包 | ≤ 30 s |
| 服务端空闲常驻内存 | ≤ 200 MB（上传/播放期间不随文件体积线性增长） |
| 并发 | 家庭级 ≤ 5 个同时在线设备 |

---

## 八、分阶段实施计划（每阶段独立提交，门禁全绿，附完成定义与回滚）

### Phase 1a：服务端模块化与纯净界面（P0）
- 后端：`domain/runtime_profile.rs`；服务端 `runtime_capabilities` 扩展 + 公开 capabilities 瘦身；桌面端新增 `runtime_capabilities` 命令；`handle_wizard_state` 修复；查词无 Key 错误码与文案。
- 前端：`core/runtime_modules.js` + 测试；`main.js` 状态机与路由表；`shell_view.js` 按 modules 渲染导航；`bookshelf_view.js`；`admin_view.js`（先实现阅读偏好 / AI 查词 / 书包 / 同步备份四分区）；`dictionary_panel.js` 按 `local_llm_dict` 隐藏本地模型控件。
- **DoD**：空卷启动 Docker 直接进书架，零向导零报错；全站无模型/显卡/原书/数据目录入口；手输 `#/wizard`、`#/prep`、`#/settings` 被重定向；配置 Key 后任意书内查词生效；桌面端所有既有功能与测试零回归。
- **回滚**：纯前端 + 只增字段，回退镜像即可。

### Phase 1b：安全与稳健基线（P0，接入公网反代前必须完成）
- `api_tokens` 表与 repo、配对签发、作用域 ACL、恒定时间比较、登录限流、Cookie 改造；AdminView 增「设备与令牌」分区。
- 媒体改 `ServeFile` + 缓存头；上传改落盘流式 + staging 原子落地 + 启动清扫。
- `check.ps1` 增 server 编译与集成测试。
- **DoD**：作用域矩阵集成测试全绿；`bytes=0-` 播放 100 MB 音频时服务端内存无明显增长（实测记录数值）；reader 令牌调用 `online_config_set` 得 403；吊销设备后该设备下一次请求得 401。
- **回滚**：含数据库迁移 → 按 §七 先备份再升级。

### Phase 2：移动端适配与 PWA（P0）
- **第 0 步（半天，先做）**：家庭各 iPhone 记录 iOS 版本与现有书包 Opus 能否播放；本机用 ffmpeg 把同一章转 AAC m4a，在 iPhone 上实测与 Opus 的句首偏差（决定是否需要 `offset_ms` 补偿），结论记入 `memory/pipeline.md`。
- 服务端：ffmpeg 入镜像、`audio_transcode_service.rs` 导入预转 + 按需兜底、`aac_status`、SSE `transcode-progress`。
- 前端：`core/audio_format.js` + 测试，阅读器与生词本发音统一接入。
- `styles/mobile.css`、`core/viewport.js`、底部 Tab、阅读器子模块、Bottom Sheet、Media Session、`canPlayType` 提示、生词本/复习单列、`manifest.webmanifest`。
- **DoD**：三视口 + 至少一台 iPhone、一台 Android 实机走通“配对 → 书架 → 精读/听/跟读 → 查词 → 收词 → 复习 → 我的”，无横向溢出、无遮挡；锁屏可控播放；**iOS < 18.4 设备经 AAC 正常听读且高亮对齐、iOS ≥ 18.4 与 Android 走原生 Opus**（服务端日志可见格式分布）；截图归档到 `docs/` 下新目录。

### Phase 3：一键幂等推书（P1）
- 服务端：`PUT /api/v1/books/{origin_id}`、`GET/DELETE /api/v1/books`、`editions` 加 `origin_id`/`content_sha256` 列、SSE `library-changed`、v1 错误模型、`contracts/api_v1.schema.json`。
- 桌面端：远程服务器配置卡、`services/remote_push.rs`、推送按钮与状态、失败分类提示。
- **DoD**：本机 3060 备料一本书 → 推送 → 手机书架**无需刷新**出现并可播放；同一本连推两次第二次返回“已是最新”；改动后重推进度保留；推送中断网后提示明确且服务端无残留文件。

### Phase 4：v1 收敛、纯备料台模式与扩展（P2，按需触发）
- v1 余下路由与契约；`prep-workbench` 模式；`POST /api/v1/ai/chat` 代调（备料台不再需要本机 Key）；分片续传（按需，触发条件见 §3.5-3）；备料端可选直出 `audio_aac/`（`prep` 加开关，书包自带后服务端跳过转码）；Colab Notebook `colab/aidulc_prep_colab.ipynb`（产出后用 push 令牌调同一推送协议）。

---

## 九、风险登记与决策记录

### 风险

| 风险 | 可能性 | 影响 | 应对 |
|---|---|---|---|
| iOS < 18.4 无法播 Ogg Opus | 中 | 高（iPhone 听书功能失效） | 三档兼容：服务端 AAC 转码兜底 + 显式提示 |
| AAC 前置延迟导致句级高亮/跟读错位 | 中 | 高 | Phase 2 第 0 步实测偏差，必要时 `offset_ms` 补偿 |
| ffmpeg 转码占用 13 的 CPU / 镜像变大 | 中 | 低 | 单并发 + nice + 导入时一次性转完；精简静态构建 |
| 现有香港 VPS 面板拦截入站（80 已实测被劫持） | 高 | 高（公网入口建不起来） | 上线前实测 443/自定义端口；不行换入站干净的自有 VPS |
| 外网听书流量全经 VPS 中转 | 中 | 中 | `immutable` 媒体缓存；上线后实测单本流量 |
| 反代后限流按隧道 IP 计，误锁全家 | 高（不配置必现） | 中 | `AIDULC_TRUST_PROXY`，照搬 worker 已验证方案 |
| 重推替换后句子索引变化导致进度/生词出处偏移 | 中 | 中 | `layout_changed` 提示；生词以“词 + 例句”为主键不受影响（需核实 `vocab` 出处字段） |
| `--features server` 在 Windows 编不过，门禁无法覆盖 | 中 | 中 | 先实测；不行则移到 Docker 构建阶段跑测试 |
| 推翻“不新增表”引入迁移 | 低 | 中 | 迁移前自动备份；迁移有单测 |
| 共享 `reader_view.js` 改动回归桌面 | 中 | 高 | 移动逻辑放子模块；桌面走查清单回归 |

### 决策（ADR 摘要）

| # | 决策 | 否决的方案与理由 |
|---|---|---|
| D1 | 明文 Key 永不下发，改服务端代调 | 否决 `ai/credentials` 拉取：持有任一设备令牌即可窃取账单级凭据 |
| D2 | 三作用域设备令牌 + `api_tokens` 表 | 否决“单口令”：无法逐设备吊销；否决完整账号注册体系：超出家庭场景 |
| D3 | 运行形态由后端纯函数单点推导 | 否决前端按 features 自行判断：两个真相源必然漂移 |
| D4 | 推书以 `origin_id + sha256` 幂等，替换时保留服务端 edition_id | 否决按文件名建新书：重推产生副本、进度断裂 |
| D5 | invoke 与 v1 双面并存，只对 v1 做兼容承诺 | 否决立刻把前端全迁 v1：工作量大且无收益；否决只有 invoke：外部客户端无稳定契约 |
| D7 | iOS 音频三档全支持，服务端转码为主、备料端直出为可选 | 否决“要求升级系统”：家里旧设备会直接失去听书；否决“备料端强制双格式”：书包体积约翻倍且存量书要重备 |
| D8 | 公网走自有 VPS 反代 + WireGuard 隧道 | 否决 CF Tunnel：100 MB 请求体上限、流量受第三方策略约束；13 仍不开公网入站 |
| D6 | 暂不引入 Playwright / Service Worker / 前端构建链 | 维持零构建静态 JS；E2E 先手工 + 截图，痛点出现再立项 |

---

## 十、明确「这次不做」

1. **不重写**底层 Rust 业务与前端引擎，不引入 React/Vite 等构建链。
2. **不做**多租户注册/计费体系；成员不是安全边界（§二）。
3. **不开发**原生 iOS/Android App；先 PWA，v1 契约为后续 App 留接口。
4. **不做**离线阅读（Service Worker 缓存书包）与多主库双向同步；桌面离线数据走 `.aidu-data` 导入。
5. **不在** 13 上跑任何备料（GPU/CPU）。
6. **不改**手机背单词 PWA 与 `cloud/worker` 同步协议 v1。
