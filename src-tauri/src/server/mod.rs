//! server/mod.rs —— Web 模式 HTTP/SSE 网关 (无 Tauri 依赖)

pub mod auth;
pub mod dispatch_dict;
pub mod dispatch_read;
pub mod dispatch_sync;
pub mod dispatch_system;
pub mod dispatch_vocab;
pub mod media;

use axum::{
    extract::{DefaultBodyLimit, Path as AxumPath, State},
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

use crate::{infrastructure, AppServices, DataPaths, PrepConfig};

#[derive(Clone, Debug)]
pub struct ServerEvent {
    pub name: String,
    pub payload: Value,
}

pub struct ServerState {
    pub db: crate::store::Db,
    pub paths: DataPaths,
    pub cfg: PrepConfig,
    pub svc: AppServices,
    pub bookpack_cache: infrastructure::bookpack_cache::BookpackCache,
    pub auth_token: Option<String>,
    pub events_tx: broadcast::Sender<ServerEvent>,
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
    crate::domain::runtime_profile::capabilities(
        crate::domain::runtime_profile::Mode::ReaderServer,
        scope,
        &crate::domain::runtime_profile::Features::server(auth_required, false),
        key_configured,
        cfg.online_lookup_enabled && key_configured,
        &cfg.online_model,
    )
}

fn auth_required(state: &ServerState) -> bool {
    state.auth_token.as_deref().is_some_and(|t| !t.is_empty())
}

pub fn build_router(state: Arc<ServerState>, reader_dir: PathBuf) -> Router {
    let api_routes = Router::new()
        .route("/api/health", get(handle_health))
        .route("/api/capabilities", get(handle_capabilities))
        .route("/api/auth/login", post(auth::handle_login))
        .route("/api/auth/logout", post(auth::handle_logout))
        .route("/api/events", get(handle_events))
        .route("/api/invoke/:cmd", post(handle_invoke))
        .route(
            "/api/books/:edition_id/media/*rel_path",
            get(media::serve_book_media),
        )
        .route(
            "/api/books/import-zip",
            post(media::import_book_zip).layer(DefaultBodyLimit::max(512 * 1024 * 1024)),
        )
        .route("/api/transfer/export", get(media::export_transfer))
        .route(
            "/api/transfer/import",
            post(media::import_transfer).layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::auth_middleware,
        ));

    Router::new()
        .merge(api_routes)
        .fallback_service(ServeDir::new(reader_dir).append_index_html_on_directories(true))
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
    AxumPath(cmd): AxumPath<String>,
    body: Option<Json<Value>>,
) -> impl IntoResponse {
    let args = body.map(|b| b.0).unwrap_or_else(|| json!({}));
    let state_clone = state.clone();
    let cmd_clone = cmd.clone();

    let res =
        tokio::task::spawn_blocking(move || dispatch_command(&state_clone, &cmd_clone, &args))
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

fn dispatch_command(state: &ServerState, cmd: &str, args: &Value) -> CmdResult {
    if let Some(r) = dispatch_read::try_dispatch(state, cmd, args) {
        return r.map_err(CmdError::from);
    }
    if let Some(r) = dispatch_dict::try_dispatch(state, cmd, args) {
        return r;
    }
    if let Some(r) = dispatch_vocab::try_dispatch(state, cmd, args) {
        return r.map_err(CmdError::from);
    }
    if let Some(r) = dispatch_system::try_dispatch(state, cmd, args) {
        return r.map_err(CmdError::from);
    }
    if let Some(r) = dispatch_sync::try_dispatch(state, cmd, args) {
        return r.map_err(CmdError::from);
    }
    match cmd {
        // Phase 1b 会把这里换成鉴权中间件解析出的 Principal 作用域; 当前仍是
        // 单口令模型, 能通过鉴权的设备即等同管理员。
        "runtime_capabilities" => Ok(runtime_capabilities(state, Some("admin"))),
        "runtime_config" => Ok(json!({
            "runtime": "server",
            "capabilities": runtime_capabilities(state, Some("admin"))
        })),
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
