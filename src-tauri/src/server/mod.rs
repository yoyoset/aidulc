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

impl ServerState {
    pub fn emit(&self, name: &str, payload: Value) {
        let _ = self.events_tx.send(ServerEvent {
            name: name.to_string(),
            payload,
        });
    }
}

pub fn runtime_capabilities(auth_required: bool) -> Value {
    json!({
        "runtime": "server",
        "local_gpu_prep": false,
        "local_llm_dict": false,
        "local_tts_daemon": false,
        "book_upload_import": true,
        "auth_required": auth_required,
    })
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

async fn handle_health() -> impl IntoResponse {
    Json(json!({ "ok": true, "runtime": "server" }))
}

async fn handle_capabilities(State(state): State<Arc<ServerState>>) -> impl IntoResponse {
    let auth_required = state.auth_token.as_deref().is_some_and(|t| !t.is_empty());
    Json(json!({ "ok": true, "data": runtime_capabilities(auth_required) }))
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
            .unwrap_or_else(|e| Err(format!("命令执行异常: {e}")));

    match res {
        Ok(data) => (StatusCode::OK, Json(json!({ "ok": true, "data": data }))),
        Err(err) => (StatusCode::OK, Json(json!({ "ok": false, "error": err }))),
    }
}

fn dispatch_command(state: &ServerState, cmd: &str, args: &Value) -> Result<Value, String> {
    if let Some(r) = dispatch_read::try_dispatch(state, cmd, args) {
        return r;
    }
    if let Some(r) = dispatch_dict::try_dispatch(state, cmd, args) {
        return r;
    }
    if let Some(r) = dispatch_vocab::try_dispatch(state, cmd, args) {
        return r;
    }
    if let Some(r) = dispatch_system::try_dispatch(state, cmd, args) {
        return r;
    }
    if let Some(r) = dispatch_sync::try_dispatch(state, cmd, args) {
        return r;
    }
    match cmd {
        "runtime_capabilities" => Ok(runtime_capabilities(
            state.auth_token.as_deref().is_some_and(|t| !t.is_empty()),
        )),
        "runtime_config" => Ok(json!({
            "runtime": "server",
            "capabilities": runtime_capabilities(
                state.auth_token.as_deref().is_some_and(|t| !t.is_empty()),
            )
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
        _ => Err(format!("服务端模式暂不支持命令: {cmd}")),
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
