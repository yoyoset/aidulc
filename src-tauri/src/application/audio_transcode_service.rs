//! application/audio_transcode_service.rs —— Opus → AAC 转码缓存 (Rev.2 §3.4-6, 2026-11-29)
//!
//! 背景: 书包音频是 Ogg Opus; iOS/Safari < 18.4 的 `<audio>` 不支持, iPhone 上会静默
//! 无声。服务端用 ffmpeg 把每章转成单声道 48 kbps 的 m4a, 放在**数据目录**而不是书包
//! 目录里 (转码产物不是书包资产, 不能被导出/推送带走)。
//!
//! 状态不写数据库表 (Rev.2 明确"不新增存储所有权"): 缓存文件存在 = 已转好。
//! 删除书包时由 `library_asset_service::delete_edition` 之外的调用方清缓存? 目前
//! `remove_edition_cache` 在服务端删除接口里显式调用; 即使漏了, 孤儿目录也只是占空间,
//! 不会影响正确性 (edition id 不会复用)。

use std::path::{Component, Path, PathBuf};

/// ffmpeg 是否可用。启动时探测一次 (服务端能力声明 audio_aac 用它)。
pub fn ffmpeg_available(ffmpeg: &Path) -> bool {
    let exe = if ffmpeg.as_os_str().is_empty() {
        Path::new("ffmpeg")
    } else {
        ffmpeg
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::services::process::apply_no_window(&mut cmd);
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

/// 书包内相对路径 (`audio/ch_000.opus`) → 转码缓存路径 (`.m4a`)。
/// 只接受 `audio/` 下的 `.opus`, 其它一律 None (图片/音频外文件不转)。
pub fn cache_path(data_dir: &Path, edition_id: &str, rel: &str) -> Option<PathBuf> {
    let rel = rel.replace('\\', "/");
    let abs_rel = Path::new(&rel);
    for comp in abs_rel.components() {
        if !matches!(comp, Component::Normal(_)) {
            return None;
        }
    }
    let rest = rel.strip_prefix("audio/")?;
    if !rest.to_ascii_lowercase().ends_with(".opus") {
        return None;
    }
    let safe_id: String = edition_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut out = data_dir.join("transcode").join(safe_id);
    for part in rest.split('/') {
        if part.is_empty() {
            return None;
        }
        out.push(part);
    }
    out.set_extension("m4a");
    Some(out)
}

/// 书包的 iPhone 兼容音频状态。`bundled` = 书包自带 audio_aac/; `ready` = 全部转好;
/// `pending` = 还有没转好的 (前端显示"准备中", 不影响 Opus 设备)。
pub fn aac_status(data_dir: &Path, edition_id: &str, pack_dir: &Path) -> &'static str {
    if pack_dir.join("audio_aac").is_dir() {
        return "bundled";
    }
    let Ok(rd) = std::fs::read_dir(pack_dir.join("audio")) else {
        return "pending";
    };
    let opus: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            (p.extension().and_then(|x| x.to_str()) == Some("opus"))
                .then(|| format!("audio/{}", e.file_name().to_string_lossy()))
        })
        .collect();
    if opus.is_empty() {
        return "pending";
    }
    let all_ready = opus.iter().all(|rel| {
        cache_path(data_dir, edition_id, rel)
            .map(|p| p.is_file())
            .unwrap_or(false)
    });
    if all_ready {
        "ready"
    } else {
        "pending"
    }
}

/// 单文件转码 (阻塞; 由服务端放到 spawn_blocking 里跑)。
/// 先写 `<name>.tmp` 再原子 rename —— 中途失败不会留下半个 m4a 被当成"已转好"。
pub fn transcode_to_m4a(ffmpeg: &Path, src: &Path, dst: &Path) -> Result<(), String> {
    if dst.is_file() {
        return Ok(());
    }
    let parent = dst.parent().ok_or("缓存路径没有父目录")?;
    std::fs::create_dir_all(parent).map_err(|e| format!("建转码缓存目录失败: {e}"))?;
    let tmp = dst.with_file_name(format!(
        "{}.tmp",
        dst.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "audio.m4a".into())
    ));
    let exe = if ffmpeg.as_os_str().is_empty() {
        Path::new("ffmpeg")
    } else {
        ffmpeg
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-y", "-i"])
        .arg(src)
        .args([
            "-vn",
            "-ac",
            "1",
            "-c:a",
            "aac",
            "-b:a",
            "48k",
            "-movflags",
            "+faststart",
            // 临时文件名是 `.m4a.tmp`: ffmpeg 无法从扩展名推断容器, 必须显式指定
            "-f",
            "mp4",
        ])
        .arg(&tmp)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    crate::services::process::apply_no_window(&mut cmd);
    let out = cmd.output().map_err(|e| format!("启动 ffmpeg 失败: {e}"))?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp);
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "ffmpeg 转码失败 ({}): {}",
            src.display(),
            err.trim().chars().take(300).collect::<String>()
        ));
    }
    std::fs::rename(&tmp, dst).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("落地转码缓存失败: {e}")
    })
}

/// 书包有音频时, 导入后预先转一遍 (低优先级: 单并发由服务端 Semaphore 控制)。
pub fn list_opus_files(pack_dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(pack_dir.join("audio")) else {
        return Vec::new();
    };
    let mut out: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            (p.extension().and_then(|x| x.to_str()) == Some("opus"))
                .then(|| format!("audio/{}", e.file_name().to_string_lossy()))
        })
        .collect();
    out.sort();
    out
}

/// 删除一本书的转码缓存 (书包被删时调用; 幂等)。
pub fn remove_edition_cache(data_dir: &Path, edition_id: &str) {
    let safe_id: String = edition_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let _ = std::fs::remove_dir_all(data_dir.join("transcode").join(safe_id));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("aidulc_aac_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn cache_path_only_for_audio_opus() {
        let base = Path::new("D:/data");
        let p = cache_path(base, "ed-1", "audio/ch_001.opus").unwrap();
        assert_eq!(p, base.join("transcode").join("ed-1").join("ch_001.m4a"));
        assert!(cache_path(base, "ed-1", "audio/ch_001.wav").is_none());
        assert!(cache_path(base, "ed-1", "images/x.opus").is_none());
        assert!(cache_path(base, "ed-1", "../escape.opus").is_none());
        assert!(cache_path(base, "ed-1", "audio/../../x.opus").is_none());
    }

    #[test]
    fn edition_id_is_sanitized() {
        let p = cache_path(Path::new("D:/data"), "a/b..c", "audio/x.opus").unwrap();
        assert!(p
            .to_string_lossy()
            .replace('\\', "/")
            .contains("transcode/a_b__c/"));
    }

    #[test]
    fn status_bundled_ready_pending() {
        let data = tmp("status_data");
        let pack = tmp("status_pack");
        std::fs::create_dir_all(pack.join("audio")).unwrap();
        std::fs::write(pack.join("audio/ch_001.opus"), b"x").unwrap();
        std::fs::write(pack.join("audio/ch_002.opus"), b"x").unwrap();
        assert_eq!(aac_status(&data, "e1", &pack), "pending");

        let one = cache_path(&data, "e1", "audio/ch_001.opus").unwrap();
        std::fs::create_dir_all(one.parent().unwrap()).unwrap();
        std::fs::write(&one, b"x").unwrap();
        assert_eq!(aac_status(&data, "e1", &pack), "pending", "还有一章没好");

        let two = cache_path(&data, "e1", "audio/ch_002.opus").unwrap();
        std::fs::create_dir_all(two.parent().unwrap()).unwrap();
        std::fs::write(&two, b"x").unwrap();
        assert_eq!(aac_status(&data, "e1", &pack), "ready");

        std::fs::create_dir_all(pack.join("audio_aac")).unwrap();
        assert_eq!(aac_status(&data, "e1", &pack), "bundled");

        remove_edition_cache(&data, "e1");
        assert!(!data.join("transcode/e1").exists());
    }

    #[test]
    fn list_opus_is_sorted_and_filtered() {
        let pack = tmp("list_pack");
        std::fs::create_dir_all(pack.join("audio")).unwrap();
        std::fs::write(pack.join("audio/ch_002.opus"), b"x").unwrap();
        std::fs::write(pack.join("audio/ch_001.opus"), b"x").unwrap();
        std::fs::write(pack.join("audio/readme.txt"), b"x").unwrap();
        assert_eq!(
            list_opus_files(&pack),
            vec!["audio/ch_001.opus", "audio/ch_002.opus"]
        );
    }
}
