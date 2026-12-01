# 去本机依赖架构定案与实施计划 (2026-11-28)

> 状态: **Phase 1–3 已落地并部署到 13 (`http://10.1.1.13:8115`，实测 healthy)**；Phase 4（Colab Notebook）待按需补充。
> 实测基准（2026-11-28 本机与 13 实测）：
> - 单本成品书总占 792 MB，其中 `audio_raw` 742.6 MB 为中间文件，**纯阅读产物（`bookpack.json` + `audio/*.opus` + 封面/插图）仅约 45 MB**。
> - `13`（`10.1.1.13`）：Linux x86_64，4 核 / 12 GB 内存 / **无 GPU**，`/` 剩 65 GB，`/mnt/14t` 剩 13 TB。
> - 现有 `src-tauri/` 含 155 个 `#[tauri::command]`、5 个事件 `emit` 文件；Windows 专属耦合仅 3 处（`win32job`、`keyring windows-native`、`rfd`）。
> - 前端 `reader/` 严守单一 IPC 出口 `reader/ipc/bridge.js`。

---

## 一、目标架构总览（13 做唯一主库，备料算力解耦）

```
                   ┌────────── 13 (Docker, 常开, 唯一数据真相源) ──────────┐
                   │ aidulc-server (Rust axum, 复用 store/domain/app)      │
                   │  ├ Web 阅读器 (电脑 / iPad / 手机浏览器直接访问)       │
                   │  ├ 书库 + 阅读进度 + 摘录 + 生词本 + 词典缓存 (单库)   │
                   │  ├ 查词: 内置 ECDICT → 个人缓存 → 在线 API Key         │
                   │  └ 同步客户端 → 现有 cloud/worker (手机背单词照旧)     │
                   └────────────▲──────────────────────────────▲───────────┘
         上传瘦身书包 .zip       │                              │ HTTP/HTTPS
         (~45 MB/本)            │                              │ (内网直连 / 外网 CF Tunnel)
     ┌──────────────────────────┴──────────┐           ┌───────┴───────────┐
     │ 无状态备料算力节点（按需使用，不存库） │           │ 任何设备浏览器阅读 │
     │  · Colab Pro (T4/L4/A100, 主力)     │           │ + 手机 PWA 背单词  │
     │  · 本机 3060 (备用)                 │           └───────────────────┘
     └─────────────────────────────────────┘
```

### 核心设计原则
1. **单代码库，不维护分叉**：Windows 桌面端（Tauri）和 13 Docker 版（`aidulc-server`）共用同一份 Rust 业务层与 `reader/` 前端；桌面端 `scripts/check.ps1` 门禁继续全绿。
2. **13 是唯一读写主库**：所有日常阅读、查词、生词、摘录都在 13 上发生；备料节点（Colab / 本机 3060）只产出标准书包 `.zip`，不参与数据读写。
3. **能力声明驱动差异（`runtime_capabilities`）**：前后端靠能力标志区分桌面与 Docker，不做硬编码特判。

---

## 二、版本差异设计：13 Docker 版 vs Windows 桌面版

后端新增只读接口/命令 `runtime_capabilities`：

```json
{
  "runtime": "server",
  "local_gpu_prep": false,
  "local_llm_dict": false,
  "local_tts_daemon": false,
  "book_upload_import": true,
  "auth_required": true
}
```

| 模块 | Windows 桌面版 (`desktop`) | 13 Docker 版 (`server`) | 说明 |
|---|---|---|---|
| 书库 / 三模式阅读 / 跟读 / 校准 | ✅ 全功能 | ✅ **完全一致** | 音频读取由 IPC base64 升级为 HTTP Range 直出 |
| 书签 / 摘录 / 自定义标签 / 多成员 / 主题 | ✅ 全功能 | ✅ **完全一致** | 复用全部 `store/*_repo.rs` |
| 生词本 / SRS 复习 | ✅ 全功能 | ✅ **完全一致** | 复用全部 `domain/srs.rs` |
| 生词本发音 | 本地 Kokoro `tts_server` | 浏览器 Web Speech API（降级） | `local_tts_daemon=false` 时自动切换 |
| 查词 | ECDICT → 缓存 → 本地 LLM → 在线 API | ECDICT → 缓存 → **在线 API Key** | `local_llm_dict=false` 时隐藏本地模型选项，查词直走在线 API |
| 备料 / 模型中心 | 本地 GPU `prep/` + 模型下载 | **隐藏本地备料与模型下载**，改为「上传书包 `.zip`」入口 | 备料由 Colab Pro 或本机 3060 完成后上传 |
| 首次启动向导 | 引导下载本地模型 | 跳过本地模型步骤，可选引导填在线 API Key | `wizard_service` 按 `runtime` 分支 |
| 文件选择 / 数据目录 | `rfd` 原生弹窗 + `data_root.txt` | 浏览器 `<input type="file">` 上传/下载 + Docker 卷固定路径 | 屏蔽 `pick_files` / `open_path` / `data_root_move` |
| 凭据存储（API Key / 同步 Token） | Windows Credential Manager (`keyring`) | 容器卷内受限文件（`0600`，`/data/secrets.json`）或环境变量 | 经 `#[cfg(target_os)]` 隔离 |
| 访问安全 | 本机进程，无需登录 | 环境变量 `AIDULC_AUTH_TOKEN` 控制登录鉴权（Cookie/Bearer） | **上公网（CF Tunnel）前必开** |

---

## 三、同步规则评估与定案

### 1. 结论：**不需要改写现有同步协议，也不需要做“子母双库词典同步”**
- **现有协议 v1（`cloud/worker`）现状**：只同步 `srs:{user}:{word}` 和 `deck:{user}:index`（生词复习状态），用于桌面端 ↔ 手机背单词 PWA。
- **为什么不需要“字典缓存同步”**：
  - 只要 **13 作为唯一主库**，无论你在电脑浏览器、平板还是手机浏览器里读书查词，**查词缓存（`dictionary`）全部直接写入 13 的同一个 SQLite 数据库**，天然共享、零冲突。
  - 备料节点（Colab / 本机）只管跑书包，不产生词典/阅读状态。
- **如果偶尔在电脑离线桌面版查了词怎么办**：
  - 不必为此引入复杂的双向同步协议；直接用现有的 `.aidu-data` 导出 → 上传导入到 13 即可（`transfer_service.rs` 已实现按 `updatedAt` 新者胜合并 `vocab` + `dictionary` + `highlights`）。

### 2. 两条保留/小改的同步链路
1. **13 ↔ `cloud/worker` ↔ 手机背单词 PWA**：
   - 保持现有协议 v1 一行不改。13 上的 `aidulc-server` 复用 `sync_service.rs`，作为客户端与现有香港 VPS（`sync.viiyd.com`）或搬到 13 的 worker 同步生词复习进度。
   - 手机 PWA 依然可以完全离线背单词，13 停机也不影响。
2. **备料节点（Colab / 本机）→ 13（单向推送成品书）**：
   - 仅传输瘦身后的书包 `.zip`（`bookpack.json` + `audio/*.opus` + `images/` + `cover*`，排除 `audio_raw` 和 `checkpoints`，约 45 MB/本）。
   - 方式：网页手动上传 `.zip`，或用 Token 调 `POST /api/books/import-zip` 一键推送。

---

## 四、分阶段实施计划（供后续执行窗口直接按序落地）

### Phase 1：Rust 后端跨平台化 + `aidulc-server`（核心大头）
1. **抽取可复用库边界**：确保 `store/`、`domain/`、`application/`、`infrastructure/`、`services/` 可脱离 `tauri::AppHandle` 编译（把 `tauri::Emitter` 抽象为轻量的 `EventSink` trait：桌面实现调 `AppHandle::emit`，Web 实现写 `tokio::sync::broadcast` 推给 SSE）。
2. **Windows 耦合条件编译隔离**：
   - `Cargo.toml`：`win32job`、`rfd`、`keyring` 移入 `[target.'cfg(windows)'.dependencies]`；`tauri` 作为可选 feature（`default = ["desktop"]`，新增 `server = ["axum", "tokio", "tower-http"]`）。
   - `services/credentials.rs`：非 Windows 下实现基于 `/data/secrets.json`（权限 `0600`）+ 环境变量兜底的读写，保持对外函数签名不变。
   - `jobs/job_guard.rs`：非 Windows 提供空实现/进程组管理。
3. **新增 `src-tauri/src/bin/aidulc-server.rs`**：
   - 静态托管 `reader/` 目录。
   - `GET /api/capabilities`：返回 `server` 能力声明。
   - `POST /api/invoke/:cmd`：统一路由阅读/书库/查词/生词/SRS/设置/用户/档案/摘录/同步命令（复用现有业务逻辑，对本地备料/弹窗类命令返回清晰的人话错误）。
   - `GET /api/events`：SSE 事件流（供同步状态、导入进度推送）。
   - `GET /api/books/:edition_id/media/*path`：带 `Range` 支持的音频/图片直出（替代 2MB base64 IPC，防路径穿越）。
   - `POST /api/books/import-zip`：流式接收上传的 `.zip` 书包，调用 `book_transfer_service::import_book_zip` 解压校验并入库 `books`/`editions`。
   - `GET /api/transfer/export` & `POST /api/transfer/import`：浏览器直接下载/上传 `.aidu-data`。
   - 鉴权中间件：当环境变量 `AIDULC_AUTH_TOKEN` 非空时，校验登录 Cookie 或 `Authorization: Bearer <token>`（未登录跳简易登录页）。
4. **验证**：本机跑 `.\scripts\check.ps1` 保持全绿；Linux（或 Docker 内）`cargo build --release --no-default-features --features server --bin aidulc-server` 编译通过。

### Phase 2：前端 `reader/` 最小适配
1. **`reader/ipc/bridge.js`（唯一通信出口）**：
   - 检测 `window.__TAURI__?.core`：存在走原 Tauri IPC；不存在自动走 `fetch('/api/invoke/' + cmd)` 与 `EventSource('/api/events')`。
   - `bookpack.readAudio` / `readImage` 在 Web 模式下直接走 `/api/books/:id/media/...`（大音频播放秒开、零 base64 内存开销）。
2. **按 `runtime_capabilities` 适配 UI**：
   - 启动时拉取 `runtime_capabilities` 存入 `store`。
   - `local_gpu_prep=false`：侧栏隐藏「备料台 / 模型中心」或显示导入提示；书库顶栏提供「导入书包 (.zip)」按钮（走 `<input type="file">` 上传）。
   - `local_llm_dict=false`：词典设置隐藏本地模型选择，查词面板在 ECDICT/缓存未命中时直接引导/触发在线 API 查词。
   - `local_tts_daemon=false`：生词本发音按钮降级为 `window.speechSynthesis`。
   - 首次向导在 `server` 模式下跳过本地模型下载。
3. **验证**：前端 `cd reader && npx vitest run` 全绿；本地启 `aidulc-server` 浏览器实测全流程。

### Phase 3：Docker 化、部署到 13 与存量迁移
1. **新增部署文件**：
   - 根目录 `Dockerfile`（多阶段构建：`rust:1.85-bookworm` 编译 `aidulc-server` → `debian:bookworm-slim` 运行时，内含 `ca-certificates`，**不含 Python/PyTorch/CUDA**，镜像控制在 ~100 MB 以内）。
   - `docker-compose.yml`（部署到 `13:/opt/aidulc/`）：
     - 端口：检查 `13` 未占用端口（如 `8115:8080`）。
     - 卷挂载：`/opt/aidulc/data:/data`（或书包大目录挂 `/mnt/14t/aidulc/books:/data/books`）。
     - 环境变量：`AIDULC_DATA_DIR=/data`、`AIDULC_AUTH_TOKEN=...`、`TZ=Asia/Shanghai`。
2. **存量数据一次性迁移**：
   - 电脑端导出 `.aidu-data` → 上传导入 13（迁生词、词典缓存、摘录）。
   - 电脑端已备好料的书包（仅打包 `bookpack.json` + `audio/` + `images/` + `cover*`）→ 上传导入 13。
   - 在 13 网页设置里填入在线 API Key（查词）与现有同步 worker 配置（连手机背单词）。
3. **备份与外网（按需）**：
   - `13` 加 cron 每日备份 `/opt/aidulc/data/data.db` 与 `secrets.json`。
   - 如需出门读书，接入 Cloudflare Tunnel（2-label 子域名如 `read.viiyd.com`）并确认 `AIDULC_AUTH_TOKEN` 已开启。

### Phase 4：Colab Pro 备料工作流
1. **新增 `colab/aidulc_prep_colab.ipynb`**（零修改 `prep/` 核心流水线）：
   - Cell 1：挂载 Google Drive（固定目录存放 `models/` 缓存与 `checkpoints/`，断线自动续跑）。
   - Cell 2：安装 `aidulc_prep` 与预编译 CUDA 依赖（`llama-cpp-python`、`kokoro`、`spacy`、`espeak-ng`、`pymupdf`）。
   - Cell 3：选择原书（EPUB/PDF/TXT）与学习档案配置 → 生成 `job_request.json` → 执行 `python -m aidulc_prep.cli --job ... --out ...`。
   - Cell 4：自动瘦身打包（仅打 `bookpack.json` + `audio/*.opus` + `images/` + `cover*`，`ZIP_STORED` 不压缩，排除 `audio_raw`），支持下载或带 Token 直推 `POST https://<13-url>/api/books/import-zip`。
2. **验证**：在 Colab Pro 拿一本短书实跑端到端：生成 `.zip` → 导入 13 → 浏览器打开精读、听音、查词、加生词 → 手机端同步看到该词。

---

## 五、本方案明确「这次不做」的边界

1. **不做多主库双向全量同步**（词典/进度/摘录双端互推）：13 做唯一主库已根除该需求；偶发本机离线数据用 `.aidu-data` 导入兜底。
2. **不在 13 上跑本地 GPU/CPU 备料**：备料交给 Colab Pro 或本机 3060，13 保持轻量稳定。
3. **不重构阅读器为独立移动端布局**：先保证平板/电脑浏览器完整可用，手机仍用现成的 `cloud/mobile` PWA 背单词；小屏精读排版视后续实测体验再立项。
