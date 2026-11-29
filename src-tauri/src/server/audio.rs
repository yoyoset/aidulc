//! server/audio.rs —— AAC 转码后台任务 (Rev.2 §3.4-6, 2026-11-29)
//!
//! 单并发 (Semaphore=1) + `spawn_blocking` 跑 ffmpeg; 状态只由缓存文件存在性推导,
//! 不写数据库。导入后预转一遍, 播放时 `?fmt=aac` 未命中则插队转这一个并回 202。
//!
//! 去重: `transcode_inflight` 记录正在转的目标路径, 同一文件不会因为多个请求
//! (或导入预转 + 按需请求同时发生) 跑两遍 ffmpeg。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;

use super::ServerState;
use crate::application::audio_transcode_service as ats;

pub fn spawn_file(state: Arc<ServerState>, edition_id: &str, src: PathBuf, dst: PathBuf) {
    if !state.audio_aac {
        return;
    }
    let key = dst.to_string_lossy().to_string();
    {
        let mut inflight = state
            .transcode_inflight
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if inflight.contains(&key) {
            return;
        }
        inflight.insert(key.clone());
    }
    let edition = edition_id.to_string();
    let sem = state.transcode_sem.clone();
    crate::infrastructure::log::info("transcode", &format!("排队: {key}"));
    tokio::spawn(async move {
        let _permit = match sem.acquire_owned().await {
            Ok(p) => p,
            Err(_) => return,
        };
        crate::infrastructure::log::info("transcode", &format!("开始: {key}"));
        let ffmpeg = state.cfg.ffmpeg.clone();
        let src_bg = src.clone();
        let dst_bg = dst.clone();
        let res =
            tokio::task::spawn_blocking(move || ats::transcode_to_m4a(&ffmpeg, &src_bg, &dst_bg))
                .await
                .unwrap_or_else(|e| Err(format!("转码任务异常: {e}")));
        state
            .transcode_inflight
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key);
        match res {
            Ok(()) => {
                crate::infrastructure::log::info("transcode", &format!("完成: {key}"));
                state.emit(
                    "transcode-progress",
                    json!({ "edition_id": edition, "file": key, "status": "done" }),
                );
            }
            Err(e) => {
                crate::infrastructure::log::error("transcode", &format!("失败: {key}: {e}"));
                state.emit(
                    "transcode-progress",
                    json!({ "edition_id": edition, "file": key, "status": "failed", "error": e }),
                );
            }
        }
    });
}

/// 导入后预转整本 (只排还没缓存的; 单书 20~40 章, 每章几秒)。
pub fn spawn_book(state: Arc<ServerState>, edition_id: &str, pack_dir: &Path) {
    if !state.audio_aac {
        return;
    }
    for rel in ats::list_opus_files(pack_dir) {
        let Some(dst) = ats::cache_path(&state.paths.data_dir, edition_id, &rel) else {
            continue;
        };
        if dst.is_file() {
            continue;
        }
        spawn_file(state.clone(), edition_id, pack_dir.join(&rel), dst);
    }
}
