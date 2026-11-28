//! app_state.rs —— 桌面端与服务端共享的运行时状态结构

use std::sync::Mutex;

/// 应用级服务 (跨命令共享; I-C: 配置可运行时更新)
pub struct AppServices {
    pub cf_worker_url: Mutex<String>,
}

/// 备料台任务状态: 串行队列
pub struct PrepState {
    pub child: Mutex<Option<std::process::Child>>,
    pub running_job: Mutex<Option<String>>,
    pub queue: Mutex<Vec<String>>,
}

/// J0 (2026-08-11): 数据目录方案 —— 默认落用户数据目录, exe_dir 只在便携模式下用。
#[derive(Clone)]
pub struct DataPaths {
    pub data_dir: std::path::PathBuf,
    pub db_path: std::path::PathBuf,
    pub portable: bool,
    pub migration: Option<crate::infrastructure::data_migration::MigrationPlan>,
    pub data_root_missing: Option<std::path::PathBuf>,
}

/// prep 侧车路径 + 任务输出目录 + 工具路径
#[derive(Clone)]
pub struct PrepConfig {
    pub prep_path: std::path::PathBuf,
    pub out_dir: std::path::PathBuf,
    pub ffmpeg: std::path::PathBuf,
}
