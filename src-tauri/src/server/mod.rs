//! server/mod.rs —— Web 模式 HTTP/SSE 网关 (无 Tauri 依赖)

pub mod acl;
pub mod audio;
pub mod auth;
pub mod auth_http;
pub mod dispatch_dict;
pub mod dispatch_read;
pub mod dispatch_system;
pub mod dispatch_vocab;
pub mod media;
pub mod v1_admin;
pub mod v1_admin_books;
pub mod v1_books;
pub mod v1_catalog;
pub mod v1_data;
pub mod v1_prep_hub;
pub mod v1_study;
pub mod v1_sync;
pub mod v1_words;

use axum::{
    extract::{DefaultBodyLimit, Extension, Path as AxumPath, State},
    http::StatusCode,
    middleware,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse,
    },
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;
use tower_http::services::ServeDir;

use crate::{infrastructure, DataPaths, PrepConfig};

#[derive(Clone, Debug)]
pub struct ServerEvent {
    pub name: String,
    pub payload: Value,
}

pub struct ServerState {
    pub db: crate::store::Db,
    pub paths: DataPaths,
    pub cfg: PrepConfig,
    pub bookpack_cache: infrastructure::bookpack_cache::BookpackCache,
    pub auth_token: Option<String>,
    pub events_tx: broadcast::Sender<ServerEvent>,
    /// `AIDULC_TRUST_PROXY=1` 时信任 X-Forwarded-For 最右一跳 (VPS 反代场景)
    pub trust_proxy: bool,
    pub login_limiter: std::sync::Mutex<auth::RateLimiter>,
    /// AI 代调限流 (push 令牌可能被脚本高频调用; 60 次/分钟)
    pub ai_limiter: std::sync::Mutex<auth::RateLimiter>,
    /// ffmpeg 可用时才有 AAC 转码能力 (启动时探测一次)
    pub audio_aac: bool,
    /// 单并发转码 (Rev.2 §3.4-6: 低优先级, 不跟阅读抢资源)
    pub transcode_sem: Arc<tokio::sync::Semaphore>,
    pub transcode_inflight: std::sync::Mutex<std::collections::HashSet<String>>,
}

/// 带错误码的命令错误 (Rev.2 §五): invoke 面仍是 HTTP 200 + `ok:false` 以兼容前端,
/// 但多带一个 `error_code` 字段给需要分支的地方 (如查词未配置 AI 时引导去管理页)。
/// v1 路由直接按 code 映射状态码, 不复用这条字符串通道。
#[derive(Debug, Clone)]
pub struct CmdError {
    pub code: Option<&'static str>,
    pub message: String,
}

impl CmdError {
    pub fn coded(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code: Some(code),
            message: message.into(),
        }
    }
}

impl From<String> for CmdError {
    fn from(message: String) -> Self {
        Self {
            code: None,
            message,
        }
    }
}

impl From<&str> for CmdError {
    fn from(message: &str) -> Self {
        Self {
            code: None,
            message: message.to_string(),
        }
    }
}

pub type CmdResult = Result<Value, CmdError>;

impl ServerState {
    pub fn emit(&self, name: &str, payload: Value) {
        let _ = self.events_tx.send(ServerEvent {
            name: name.to_string(),
            payload,
        });
    }
}

pub fn runtime_capabilities(state: &ServerState, scope: Option<&str>) -> Value {
    let auth_required = state.auth_token.as_deref().is_some_and(|t| !t.is_empty());
    let cfg = crate::services::config::Config::load(&state.paths.data_dir);
    let key_configured = crate::services::credentials::get_online_key()
        .map(|k| !k.is_empty())
        .unwrap_or(false);
    let mut caps = crate::domain::runtime_profile::capabilities(
        crate::domain::runtime_profile::Mode::ReaderServer,
        scope,
        &crate::domain::runtime_profile::Features::server(auth_required, state.audio_aac),
        key_configured,
        cfg.online_lookup_enabled && key_configured,
        &cfg.online_model,
    );
    // 2.0: 模块清单按角色收敛 —— 阅读者拿不到 `admin`(管理面板) 的声明, 前端因此
    // 根本不会挂载它 (不是靠 CSS 藏按钮)。后端权限校验仍然是最后一道闸。
    if !scope.is_some_and(|s| s == "admin") {
        if let Some(arr) = caps.get_mut("modules").and_then(|m| m.as_array_mut()) {
            arr.retain(|m| m.as_str() != Some("admin"));
        }
    }
    caps
}

fn auth_required(state: &ServerState) -> bool {
    state.auth_token.as_deref().is_some_and(|t| !t.is_empty())
}

/// Rev.2 §3.5-2: 清掉上次异常退出留下的上传临时文件 / 解压 staging / 替换中的 .trash。
/// 服务启动时调用一次 (此时还没有请求, 不会误删正在用的文件)。
pub fn sweep_upload_artifacts(data_dir: &std::path::Path, out_dir: &std::path::Path) {
    let tmp_dir = data_dir.join("tmp");
    if let Ok(rd) = std::fs::read_dir(&tmp_dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("upload-") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(out_dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(".staging-") || name.starts_with(".trash-") {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// 静态资源 (前端 HTML/CSS/JS) 一律 no-cache: 升级服务端后浏览器必须重新校验,
/// 否则用户会拿到旧 CSS/JS 渲染出新页面 (实测: 旧 app.css 让登录页完全无样式)。
async fn no_cache_static(
    req: axum::extract::Request,
    next: middleware::Next,
) -> axum::response::Response {
    let path = req.uri().path().to_string();
    let mut res = next.run(req).await;
    if !path.starts_with("/api/") {
        res.headers_mut().insert(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-cache"),
        );
    }
    res
}

pub fn build_router(state: Arc<ServerState>, reader_dir: PathBuf) -> Router {
    let api_routes = Router::new()
        .merge(auth_http::router())
        .route("/api/health", get(handle_health))
        .route("/api/capabilities", get(handle_capabilities))
        .route("/api/events", get(handle_events))
        .route("/api/invoke/:cmd", post(handle_invoke))
        .route(
            "/api/books/:edition_id/media/*rel_path",
            get(media::serve_book_media),
        )
        .route(
            "/api/books/import-zip",
            post(media::import_book_zip).layer(DefaultBodyLimit::max(1024 * 1024 * 1024)),
        )
        .route("/api/transfer/export", get(media::export_transfer))
        .route(
            "/api/transfer/import",
            post(media::import_transfer).layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        // ---- Aidulc 2.0 主控网关 (/api/v1) ----
        // 书单 (按账户 languages/allowed_tags 过滤) + 整书离线包清单
        .route("/api/v1/catalog", get(v1_catalog::get_catalog))
        .route("/api/v1/books/:id/bundle", get(v1_catalog::get_bundle))
        // 多设备增量同步 (拉取 / Outbox 回传)
        .route("/api/v1/sync", get(v1_sync::pull).post(v1_sync::push))
        // v43 纯词库: 列表/增删改 + 点击事件账本 + 频次统计 + Anki 导出
        .route(
            "/api/v1/words",
            get(v1_words::list_words).post(v1_words::add_word),
        )
        .route("/api/v1/words/export.csv", get(v1_words::export_csv))
        .route(
            "/api/v1/words/:lang/:lemma",
            axum::routing::patch(v1_words::patch_word).delete(v1_words::delete_word),
        )
        .route(
            "/api/v1/words/:lang/:lemma/occurrences",
            get(v1_words::occurrences),
        )
        .route(
            "/api/v1/word-events",
            post(v1_words::post_events).layer(DefaultBodyLimit::max(4 * 1024 * 1024)),
        )
        .route("/api/v1/word-stats/overview", get(v1_words::stats_overview))
        // v43 备料中心: 心跳 / 概览 / 制片密钥 / 随手精读
        .route("/api/v1/prep/heartbeat", post(v1_prep_hub::post_heartbeat))
        .route(
            "/api/v1/admin/prep/overview",
            get(v1_prep_hub::get_overview),
        )
        .route(
            "/api/v1/admin/ingest-keys",
            get(v1_prep_hub::list_ingest_keys).post(v1_prep_hub::create_ingest_key),
        )
        .route(
            "/api/v1/admin/ingest-keys/:id",
            axum::routing::delete(v1_prep_hub::delete_ingest_key),
        )
        .route(
            "/api/v1/admin/articles/quick-import",
            post(v1_prep_hub::quick_import_article).layer(DefaultBodyLimit::max(4 * 1024 * 1024)),
        )
        // 多语种查词 (个人词典 → 同语种基底 → 在线 AI 代调)
        .route("/api/v1/dict/lookup", post(v1_study::lookup))
        // 阅读中一键 AI 精析 (俚语/语法/母语用法)
        .route(
            "/api/v1/study/analyze",
            post(v1_study::analyze).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        // 制片端查重摘要 (只含书名/语种/标签/sha256, 不含任何个人数据)
        .route("/api/v1/books/manifest", get(v1_books::manifest))
        // 管理面板 (#/dashboard)
        .route(
            "/api/v1/admin/users",
            get(v1_admin::list_users).post(v1_admin::create_user),
        )
        .route(
            "/api/v1/admin/users/:id",
            axum::routing::patch(v1_admin::update_user).delete(v1_admin::delete_user),
        )
        .route(
            "/api/v1/admin/keys",
            get(v1_admin::list_keys).post(v1_admin::create_key),
        )
        .route(
            "/api/v1/admin/keys/:id",
            axum::routing::delete(v1_admin::revoke_key),
        )
        .route(
            "/api/v1/admin/books/:id",
            axum::routing::get(v1_admin_books::get_book_admin).patch(v1_admin_books::update_book),
        )
        .route(
            "/api/v1/admin/book-tags",
            get(v1_admin_books::list_book_tags),
        )
        .route(
            "/api/v1/admin/books/batch-tags",
            post(v1_admin_books::batch_book_tags),
        )
        .route(
            "/api/v1/admin/books/import-zip",
            post(media::import_book_zip).layer(DefaultBodyLimit::max(1024 * 1024 * 1024)),
        )
        .route("/api/v1/admin/backup", get(v1_admin::backup))
        .route("/api/v1/admin/storage", get(v1_admin_books::storage))
        .route(
            "/api/v1/admin/books/:id/export",
            get(v1_admin_books::export_book),
        )
        // Rev.2 §3.5 / §五: 外部客户端稳定契约 (备料台推书 / App 读清单)
        .route("/api/v1/books", get(v1_books::list_books))
        .route(
            "/api/v1/books/:id",
            get(v1_books::get_book)
                .put(v1_books::put_book)
                .delete(v1_books::delete_book)
                .layer(DefaultBodyLimit::max(1024 * 1024 * 1024)),
        )
        // Phase 4: 外部客户端阅读数据 / 生词 / AI 代调
        .route(
            "/api/v1/reading/:id",
            get(v1_data::get_reading).put(v1_data::put_reading),
        )
        .route(
            "/api/v1/vocab",
            get(v1_data::get_vocab).post(v1_data::post_vocab),
        )
        .route(
            "/api/v1/ai/chat",
            post(v1_data::ai_chat).layer(DefaultBodyLimit::max(4 * 1024 * 1024)),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::auth_middleware,
        ));

    Router::new()
        .merge(api_routes)
        .fallback_service(ServeDir::new(reader_dir).append_index_html_on_directories(true))
        .layer(middleware::from_fn(no_cache_static))
        .with_state(state)
}

async fn handle_health(State(state): State<Arc<ServerState>>) -> impl IntoResponse {
    Json(json!({
        "ok": true,
        "runtime": "server",
        "version": env!("CARGO_PKG_VERSION"),
        "db": "ok",
        "schema_version": state.db.schema_version(),
    }))
}

async fn handle_capabilities(State(state): State<Arc<ServerState>>) -> impl IntoResponse {
    // 公开接口只给启动必需信息 (Rev.2 §3.1-3): 不泄露模块清单/模型配置/文件能力,
    // 登录后再用 runtime_capabilities 拿完整声明。
    Json(json!({ "ok": true, "data": {
        "runtime": "server",
        "mode": crate::domain::runtime_profile::Mode::ReaderServer.as_str(),
        "api_version": crate::domain::runtime_profile::API_VERSION,
        "server_version": env!("CARGO_PKG_VERSION"),
        "auth_required": auth_required(&state),
    }}))
}

async fn handle_events(
    State(state): State<Arc<ServerState>>,
) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let rx = state.events_tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(ev) => {
            let data = json!({ "event": ev.name, "payload": ev.payload }).to_string();
            Some(Ok(Event::default().data(data)))
        }
        Err(_) => None,
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn handle_invoke(
    State(state): State<Arc<ServerState>>,
    Extension(principal): Extension<auth::Principal>,
    AxumPath(cmd): AxumPath<String>,
    body: Option<Json<Value>>,
) -> impl IntoResponse {
    // Rev.2 §四-2: 作用域校验在 dispatch 之前, 默认拒绝 (未登记命令只给 admin)。
    if !acl::is_allowed(principal.scope, &cmd) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": format!("当前设备没有执行 {cmd} 的权限"),
                "error_code": "FORBIDDEN",
            })),
        );
    }
    // 2.0: 个人数据命令必须绑定真实账户 (Ingest Key 不能读别人的进度/生词)。
    if acl::required(&cmd) == acl::Access::Reader && principal.user_id.is_none() {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "推书密钥不能读写个人阅读数据",
                "error_code": "FORBIDDEN",
            })),
        );
    }
    let args = body.map(|b| b.0).unwrap_or_else(|| json!({}));
    // 身份与语种只从会话/账户来 —— 请求参数里的 userId 被彻底忽略 (G2)。
    let ctx = auth::Ctx::for_principal(&state, &principal, &args);
    let state_clone = state.clone();
    let cmd_clone = cmd.clone();
    let scope = principal.scope.as_str();

    let res = tokio::task::spawn_blocking(move || {
        dispatch_command(&state_clone, &cmd_clone, &args, &ctx, scope)
    })
    .await
    .unwrap_or_else(|e| Err(CmdError::from(format!("命令执行异常: {e}"))));

    match res {
        Ok(data) => (StatusCode::OK, Json(json!({ "ok": true, "data": data }))),
        Err(err) => {
            let mut body = json!({ "ok": false, "error": err.message });
            if let Some(code) = err.code {
                body["error_code"] = json!(code);
            }
            (StatusCode::OK, Json(body))
        }
    }
}

fn dispatch_command(
    state: &ServerState,
    cmd: &str,
    args: &Value,
    ctx: &auth::Ctx,
    scope: &'static str,
) -> CmdResult {
    if let Some(r) = dispatch_read::try_dispatch(state, cmd, args, ctx) {
        return r.map_err(CmdError::from);
    }
    if let Some(r) = dispatch_dict::try_dispatch(state, cmd, args, ctx) {
        return r;
    }
    if let Some(r) = dispatch_vocab::try_dispatch(state, cmd, args, ctx) {
        return r.map_err(CmdError::from);
    }
    if let Some(r) = dispatch_system::try_dispatch(state, cmd, args, ctx) {
        return r.map_err(CmdError::from);
    }
    match cmd {
        // 作用域来自鉴权中间件解析出的 Principal (Rev.2 §四)
        "runtime_capabilities" => Ok(runtime_capabilities(state, Some(scope))),
        "runtime_config" => Ok(json!({
            "runtime": "server",
            "capabilities": runtime_capabilities(state, Some(scope))
        })),
        // 设备与令牌 (admin; ACL 已在上游拦截)
        "api_token_list" => Ok(auth::api_token_list(state)),
        "api_token_revoke" => {
            auth::api_token_revoke(state, &arg_str(args, "id", "")).map_err(CmdError::from)
        }
        "api_ingest_key_create" => {
            let scope_str = arg_str(args, "scope", "reader");
            let scope = acl::Scope::parse(&scope_str)
                .ok_or_else(|| CmdError::from("未知作用域 (只支持 reader / push)"))?;
            let user_id = arg_str(args, "userId", "");
            let user_id = if user_id.is_empty() {
                ctx.user_id.clone()
            } else {
                user_id
            };
            auth::api_ingest_key_create(state, &arg_str(args, "name", ""), scope, &user_id)
                .map_err(CmdError::from)
        }
        "app_version" => Ok(json!(env!("CARGO_PKG_VERSION"))),
        "boot_ping" => Ok(json!({ "ok": true, "runtime": "server" })),
        "log_from_frontend" => {
            let level = arg_str(args, "level", "info");
            let module = arg_str(args, "module", "frontend");
            let message = arg_str(args, "message", "");
            match level.as_str() {
                "error" => infrastructure::log::error(&module, &message),
                "warn" => infrastructure::log::warn(&module, &message),
                _ => infrastructure::log::info(&module, &message),
            }
            Ok(Value::Null)
        }
        "log_path" => Ok(json!(state.paths.data_dir.join("logs").to_string_lossy())),
        // 桌面端专属命令：明确告知前端当前为服务端模式
        "pick_files"
        | "plugin:opener|open_path"
        | "library_dir_pick"
        | "library_dir_pick_and_set"
        | "start_prep_job"
        | "batch_import"
        | "batch_start"
        | "batch_start_prep" => {
            Err("当前为 13 Docker 服务端模式，请使用网页导入书包 (.zip)".into())
        }
        "hardware_detect" | "gpu_status" | "gpu_kill_process" => {
            Ok(json!({ "available": false, "runtime": "server" }))
        }
        "components_health" => Ok(json!([])),
        "batch_list" | "job_list" => Ok(json!([])),
        "models_list" | "models_recommend" => Ok(json!([])),
        "models_download_status" => Ok(json!({ "active": false })),
        _ => Err(format!("服务端模式暂不支持命令: {cmd}").into()),
    }
}

pub(crate) fn arg_str(args: &Value, key: &str, default: &str) -> String {
    args.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or(default)
        .to_string()
}

pub(crate) fn arg_opt_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

pub(crate) fn arg_bool(args: &Value, key: &str, default: bool) -> bool {
    args.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

pub(crate) fn arg_i64(args: &Value, key: &str, default: i64) -> i64 {
    args.get(key).and_then(|v| v.as_i64()).unwrap_or(default)
}

pub(crate) fn arg_u64(args: &Value, key: &str, default: u64) -> u64 {
    args.get(key).and_then(|v| v.as_u64()).unwrap_or(default)
}

#[cfg(test)]
mod tests;
