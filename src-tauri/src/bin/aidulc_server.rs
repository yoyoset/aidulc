//! bin/aidulc_server.rs —— 13 Docker 服务端入口 (无 Tauri / 无 GPU 依赖)

use aidulc::{infrastructure, server, services, store, AppServices, DataPaths, PrepConfig};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

fn env_path(key: &str, default: &str) -> PathBuf {
    std::env::var(key)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(default))
}

#[tokio::main]
async fn main() {
    let data_dir = env_path("AIDULC_DATA_DIR", "/data");
    let _ = std::fs::create_dir_all(&data_dir);

    let log_dir = env_path("AIDULC_LOG", &data_dir.join("logs").to_string_lossy());
    let _ = infrastructure::log::init(&log_dir);
    infrastructure::log::info("server", "aidulc-server 启动中...");

    let db_path = env_path("AIDULC_DB", &data_dir.join("data.db").to_string_lossy());
    let db = store::Db::open(&db_path.to_string_lossy()).expect("打开 SQLite 失败");

    {
        let conn = db.conn.lock().unwrap();
        if let Err(e) = store::dict_base_repo::seed_bundled_dict_base_if_empty(&conn) {
            infrastructure::log::error("server", &format!("词典基底种子导入失败: {e}"));
        }
    }
    let _ = store::dict_repo::DictRepo::new(&db).cleanup_failed_entries();
    let _ = store::dict_base_repo::DictBaseRepo::new(&db).cleanup_failed_entries();

    let cfg = services::config::Config::load(&data_dir);
    let out_dir = env_path("AIDULC_OUT", &data_dir.join("books").to_string_lossy());
    let _ = std::fs::create_dir_all(&out_dir);
    let ffmpeg = env_path("AIDULC_FFMPEG", "ffmpeg");
    let audio_aac = aidulc::application::audio_transcode_service::ffmpeg_available(&ffmpeg);
    infrastructure::log::info(
        "server",
        &format!(
            "AAC 转码: {} (ffmpeg={})",
            if audio_aac { "可用" } else { "不可用" },
            ffmpeg.display()
        ),
    );

    let reader_dir = env_path("AIDULC_READER_DIR", "./reader");
    let port: u16 = std::env::var("AIDULC_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(8080);
    let auth_token = std::env::var("AIDULC_AUTH_TOKEN")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let trust_proxy = matches!(std::env::var("AIDULC_TRUST_PROXY").as_deref(), Ok("1"));
    if auth_token.is_none() {
        infrastructure::log::warn(
            "server",
            "未设置 AIDULC_AUTH_TOKEN: 当前为内网信任模式, 切勿接入公网反代",
        );
    }

    let (events_tx, _) = broadcast::channel(64);
    let state = Arc::new(server::ServerState {
        db,
        paths: DataPaths {
            data_dir: data_dir.clone(),
            db_path,
            portable: false,
            migration: None,
            data_root_missing: None,
        },
        cfg: PrepConfig {
            prep_path: PathBuf::new(),
            out_dir,
            ffmpeg,
        },
        svc: AppServices {
            cf_worker_url: Mutex::new(cfg.cf_worker_url.clone()),
        },
        bookpack_cache: infrastructure::bookpack_cache::BookpackCache::new(),
        auth_token,
        events_tx,
        trust_proxy,
        login_limiter: std::sync::Mutex::new(server::auth::RateLimiter::default()),
        pairings: std::sync::Mutex::new(server::auth::PairingStore::default()),
        ai_limiter: std::sync::Mutex::new(server::auth::RateLimiter::default()),
        audio_aac,
        transcode_sem: Arc::new(tokio::sync::Semaphore::new(1)),
        transcode_inflight: std::sync::Mutex::new(std::collections::HashSet::new()),
    });

    // Rev.2 §3.5-2: 清扫上次异常退出留下的上传临时文件/staging/.trash
    server::sweep_upload_artifacts(&state.paths.data_dir, &state.cfg.out_dir);

    let app = server::build_router(state, reader_dir);
    let addr = std::net::SocketAddr::from(([0, 0, 0, 0], port));
    infrastructure::log::info("server", &format!("aidulc-server 已监听 http://{addr}"));
    println!("aidulc-server listening on http://{addr}");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("绑定端口失败");
    // ConnectInfo: 登录限流要按来源 IP 计数 (反代场景见 AIDULC_TRUST_PROXY)
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await
    .expect("HTTP 服务异常退出");
}
