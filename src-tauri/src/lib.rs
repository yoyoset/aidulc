//! lib.rs —— 桌面端 (desktop) 与服务端 (server) 共享的核心库

pub mod app_state;

pub mod application {
    pub mod article_import_service;
    pub mod audio_transcode_service;
    pub mod book_ingest_service;
    pub mod book_push_service;
    #[cfg(feature = "desktop")]
    pub mod book_retry;
    pub mod book_transfer_service;
    pub mod catalog_service;
    pub mod dictionary_service;
    #[cfg(feature = "desktop")]
    pub mod job_orchestrator;
    pub mod library_asset_service;
    pub mod library_service;
    pub mod model_service;
    pub mod prep_hub_service;
    pub mod quality_notice;
    #[cfg(feature = "desktop")]
    pub mod sample_book;
    #[cfg(feature = "desktop")]
    pub mod standardize_task;
    pub mod sync_v2_service;
    pub mod transfer_service;
    pub mod users_service;
    #[cfg(feature = "desktop")]
    pub mod vocab_audio_task;
    pub mod wizard_service;
    pub mod word_library_service;
    pub mod word_stats_service;
}

#[cfg(feature = "desktop")]
pub mod commands {
    pub mod app_mode;
    pub mod book_assets;
    pub mod book_audit;
    pub mod book_transfer;
    pub mod bookpack;
    pub mod data_root;
    pub mod dictionary;
    pub mod jobs;
    pub mod library;
    pub mod log;
    pub mod misc;
    pub mod models;
    pub mod online_config;
    pub mod reader;
    pub mod remote_push;
    pub mod server_only;
    pub mod snapshot;
    pub mod srs;
    pub mod timing;
    pub mod update;
    pub mod vocab;
    pub mod vocab_audio;
}

pub mod domain {
    pub mod auth_hash;
    pub mod bookpack;
    pub mod runtime_profile;
    pub mod srs;
    pub mod vocab;
}

pub mod services {
    pub mod components;
    pub mod config;
    pub mod credentials;
    pub mod prep_protocol;
    pub mod process;
    pub mod remote_push;
}

pub mod store {
    pub mod batches_repo;
    pub mod books_repo;
    pub mod dict_base_repo;
    pub mod dict_base_sources_repo;
    pub mod dict_repo;
    pub mod editions_repo;
    pub mod highlight_tags_repo;
    pub mod highlights_repo;
    pub mod jobs_repo;
    pub mod migrations;
    pub mod model_repo;
    pub mod prep_ops_repo;
    pub mod profile_repo;
    pub mod reading_repo;
    pub mod reading_sessions_repo;
    pub mod sessions_repo;
    pub mod settings_repo;
    pub mod store_mod;
    pub mod sync_tombstones_repo;
    pub mod timing_repo;
    pub mod users_repo;
    pub mod vocab_repo;
    pub mod word_events_repo;
    pub use store_mod::{now_ms_for_store, Db};
}

#[cfg(feature = "desktop")]
pub mod jobs {
    pub mod job_guard;
    pub mod progress;
    pub mod spawn;
}

pub mod infrastructure {
    pub mod bookpack_cache;
    pub mod data_migration;
    pub mod dict_daemon;
    pub mod downloader;
    pub mod frequency;
    pub mod gpu_check;
    pub mod lock;
    pub mod log;
    pub mod online_client;
    pub mod snapshot;
    pub mod startup_log;
    pub mod model_store {
        pub mod scan;
    }
    pub mod tts_daemon;
    pub mod update_check;
}

#[cfg(feature = "desktop")]
pub mod ipc {
    pub mod commands;
    pub mod registry;
}

#[cfg(feature = "server")]
pub mod server;

pub use app_state::{DataPaths, PrepConfig, PrepState};
