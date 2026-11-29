# 模块化架构 (2026-11-29 起)

方案与阶段计划见 `docs/UPDATE_2026-11-29_MODULAR_ARCH.md`; 这里只记**落地后的事实、踩过的坑和
为什么这么选**, 不重复方案本身。

## 已落地 (Phase 1a / 1b)

- 运行形态唯一真相源是 `domain/runtime_profile.rs`。`derive(mode, features)` 的返回**只由 mode
  决定**, features 只影响页面内控件 —— 有单测 `modules_depend_only_on_mode_not_features` 锁死。
  原因: Rev.1 用 `local_gpu_prep` 决定是否显示备料台, 无 GPU 桌面端会静默少掉整个入口。
- 服务端 `/api/capabilities` 只给 `runtime/mode/api_version/server_version/auth_required`;
  完整模块清单/模型配置只走登录后的 `runtime_capabilities`。前端启动顺序:
  公开探测 → (需要时)登录 → 完整能力 → 懒实例化视图。Web 端探测失败**显示错误**, 不回退桌面界面;
  桌面端失败才回退 `desktop-full` (旧后端兼容)。
- 服务端查词在未配置在线引擎时返回 `{ok:false, error_code:"AI_NOT_CONFIGURED"}`。
  不要改回"塞一条占位释义当成功" —— 那会让用户把占位文本收进生词本。
- `api_tokens` (v39) 只存 SHA-256 摘要。引导口令 `AIDULC_AUTH_TOKEN` 不落库、无法逐设备吊销;
  日常浏览器 Cookie 里放的是登录时签发的设备令牌, 不是口令本身。
- ACL (`server/acl.rs`) 默认拒绝: 没登记的命令要求 admin。新增可给 reader 用的命令时,
  必须同时加进 `Access::Reader` 表并补 `acl::tests`, 否则手机上会 403。
- F29 门禁会在桌面端 `COMMANDS` 与实际 `generate_handler!` 之间做集合比对, 所以
  **服务端专属命令也要有桌面占位** (`commands/server_only.rs`), 否则 registry 测试必红。
  占位函数名必须与前端 invoke 名一致, 参数名也要一致 (F29 按 `commands::x::fn` 反查签名)。

## 媒体 / 上传

- 媒体直出用 `tower_http::services::ServeFile` + `Body::new(body)` 转成 axum body。
  手写 Range 的老实现在 `Range: bytes=0-` 时会把整个文件读进内存 (浏览器播放音频默认这么请求)。
- 上传是 `Multipart::chunk()` 边收边落盘到 `data/tmp/upload-*.zip`, 1 GB 上限; 解压到
  `.staging-*` 校验通过后原子 rename。启动时 `sweep_upload_artifacts` 清 tmp/staging/.trash。
- `book_transfer_service::import_book_zip` 现在会**校验 schemaVersion** (缺字段也拒绝),
  并丢弃 `audio_raw/`、`checkpoints/`。手工构造老书包测试数据时必须带 `"schemaVersion":1`。
- 测试用的 `bookpack.json` 不要写 BOM (PowerShell 5.1 `Set-Content -Encoding UTF8` 会带 BOM,
  serde_json 直接报 `expected value at line 1 column 1`)。用 `[IO.File]::WriteAllText`。

## 朗读音频 (2026-11-29 Phase 2)

- Web 模式播放**不再**把整章 base64 成 Blob: `player.js` 直接 `<audio src=/api/books/{id}/media/audio/...>`
  (桌面仍走本地分块)。旧的 `read_audio_range` web 返回 `{data,total}` 与播放器期望的
  `data_b64/read/end` 根本不匹配, 已一并绕过。
- AAC 转码临时文件叫 `xxx.m4a.tmp`, ffmpeg **无法从扩展名推断容器**, 必须显式 `-f mp4`,
  否则每章都报 `Unable to choose an output format` (实测踩过, 28 章全失败才发现)。
- 转码缓存在 `data/transcode/<edition_id>/<chapter>.m4a`, 不在书包目录; 状态只由文件存在性
  推导 (`bundled`/`ready`/`pending`), 不写数据库。删除 edition 时清缓存。
- 三档选择在 `core/audio_format.js` (纯逻辑, 有 vitest); `canOggOpus` 由注入的探测结果决定,
  测试不碰真实 Audio。AAC 前置延迟 (≈44 ms) 是否需要 `offset_ms` 补偿, 必须实机测, 现在没加。

## 一键幂等推书 (2026-11-29 Phase 3)

- `export_book_zip` 必须**字节确定**: 固定条目顺序 + 固定时间戳 (2000-01-01)。否则同一本书
  每次导出 sha 都不同, 服务端 `origin_id + sha256` 幂等永远不命中, 每次都走"替换"路径。
  `export_is_byte_deterministic` 单测锁死。
- 服务端替换书包**不能原地 rename 旧目录**: Windows 上只要 ffmpeg 还在读 `audio/*.opus`,
  目录 rename 就 `拒绝访问 (os error 5)` (实测第二次推同一本在预转期间必失败)。
  实现改成版本化目录 `<id>-v<ts>` + DB 切 pack_dir + 后台线程重试清理旧目录
  (`cleanup_old_pack`, 先 rename `.trash-` 再删, 启动清扫兜底)。edition_id 不变, 进度/
  书签/媒体 URL (按 edition_id) 不受影响。
- 推送的 sha 是**整包 zip**的 sha, 不是书包目录内容摘要; 所以客户端每次都要完整上传
  45 MB 才能判断 unchanged (服务端零写入, 但网络没省)。要省流量得做分片/内容清单协议,
  当前按计划不做。
- 桌面推送令牌存系统凭据库 (`remote-push-token`), 服务器地址在 config.toml
  `remote_server_url`; 设置 → 服务器推送。
- 推送状态 (never/pushed/stale) 存 `data/remote_push_state.json`, stale 判断用书包目录最新
  mtime 比上次推送时间, 避免每次渲染重算 45 MB sha。

## Phase 4 (2026-11-29)

- v1 数据面 (`server/v1_data.rs`) 与推书共用 `Principal`/ACL; push 令牌不能读阅读数据。
- `POST /api/v1/ai/chat` 需要 push/admin + 管理页开启「整本在线外发」; 关闭时 403 而不是
  偷偷用 Key 花钱。每令牌 60 次/分钟 (`ai_limiter`), 日志不含 Key。
- 纯备料台 `prep-workbench`: config.toml `app_mode`, 设置「运行形态」切换, 重启生效;
  只影响 `runtime_profile::derive` 的 modules (不挂 vocab), 不迁移/不删数据。
- Colab notebook 在 `colab/`, 推送与桌面走同一个 `PUT /api/v1/books/{origin_id}`。
- 明确不做: 分片续传 (当前 45 MB 推送没有失败率证据)、备料端直出 audio_aac (服务端转码兜底)。

## 验证入口

- 桌面全量: `cargo test --release -p aidulc -- --test-threads=1` (405+ 条)
- 服务端: `cargo test --no-default-features --features server --lib -- --test-threads=1 server::`
- 前端: `npx vitest run` + `node tests/_smoke_views.mjs` (第 22 节是模块化专项)
- 本机起服务端: `cargo build --no-default-features --features server --bin aidulc-server`,
  设 `AIDULC_DATA_DIR/AIDULC_PORT/AIDULC_READER_DIR/AIDULC_AUTH_TOKEN` 后运行。
  用 curl 而不是 PowerShell `-Headers @{Cookie=...}` (实测后者没把 Cookie 发出去)。
