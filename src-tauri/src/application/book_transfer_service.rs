//! application/book_transfer_service.rs —— 书包导出/导入为 zip (P1.3-P1.4)
//!
//! 用户原话:处理过的书包"也是资产,是可以导出导入的,这样跨端也可以了"(见 docs/ROADMAP.md P1)。
//! 与 transfer_service.rs(.aidu-data 词典/生词)是不同的资产类型,独立实现不复用它。
//!
//! 导出: pack_dir 下的内容压缩进 zip 根(不套一层文件夹), 导入时直接解到
//! out_dir/<new_id>/ 即可复现同样的目录结构, 不需要额外剥壳逻辑。
//! 压缩用 Stored(不压缩)——音频已经是 Opus 编码过的, 再走 Deflate 只会白费 CPU
//! 还几乎不减体积, sentences.json 等文本部分量小可忽略。
//!
//! 2026-11-29: 导出也丢 `audio_raw/`+`checkpoints/`(与导入侧同一条规则)。这两目录是备料
//! 中间产物, 导入端本来就剥掉, 带着打只会让 zip 大几十倍(TTS 原始 wav)、还可能顶穿服务端
//! 1 GB 上传上限 —— 用户报"书导不出去/太大"时的直接原因。原书目录里的副本不会被动。

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// 备料中间产物: 首层目录名是 audio_raw / checkpoints 的一律不上路。
/// 导出与导入共用同一条判据, 免得两边漂移成"导出带上、导入又扔掉"。
fn is_intermediate(rel: &Path) -> bool {
    matches!(
        rel.components().next().and_then(|c| match c {
            std::path::Component::Normal(s) => s.to_str(),
            _ => None,
        }),
        Some("audio_raw") | Some("checkpoints")
    )
}

pub fn export_book_zip(pack_dir: &Path, dest_zip: &Path) -> Result<(), String> {
    if !pack_dir.is_dir() {
        return Err(format!("书包目录不存在: {}", pack_dir.display()));
    }
    let file = fs::File::create(dest_zip).map_err(|e| format!("建 zip 文件失败: {e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);

    let mut entries: Vec<PathBuf> = vec![];
    collect_files(pack_dir, pack_dir, &mut entries)
        .map_err(|e| format!("遍历书包目录失败: {e}"))?;

    let mut buf = Vec::new();
    for rel in &entries {
        if is_intermediate(rel) {
            continue;
        }
        let abs = pack_dir.join(rel);
        let name = rel.to_string_lossy().replace('\\', "/");
        zip.start_file(name, options)
            .map_err(|e| format!("写 zip 条目失败: {e}"))?;
        buf.clear();
        fs::File::open(&abs)
            .and_then(|mut f| f.read_to_end(&mut buf))
            .map_err(|e| format!("读文件失败({}): {e}", abs.display()))?;
        zip.write_all(&buf)
            .map_err(|e| format!("写 zip 内容失败: {e}"))?;
    }
    zip.finish().map_err(|e| format!("关闭 zip 失败: {e}"))?;
    Ok(())
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, out)?;
        } else {
            out.push(path.strip_prefix(root).unwrap().to_path_buf());
        }
    }
    Ok(())
}

/// 解压 zip 到 out_dir/<new_id>/, 返回新书包目录的绝对路径。
/// new_id 对应目录已存在时报错(不覆盖, 与 dir_migration 的"不覆盖"纪律一致)。
///
/// Rev.2 §3.5-2 (2026-11-29): 先解到 `out_dir/.staging-*`, 校验通过后**原子 rename**
/// 成正式目录 —— 中途失败不会在书架里留下半个书包。同时加 zip 炸弹防线 (条目数 /
/// 解压总量) 并丢弃备料中间产物 (audio_raw / checkpoints), 防备料台漏剔。
pub fn import_book_zip(zip_path: &Path, out_dir: &Path, new_id: &str) -> Result<PathBuf, String> {
    const MAX_ENTRIES: usize = 5_000;
    const MAX_TOTAL_UNCOMPRESSED: u64 = 2 * 1024 * 1024 * 1024; // 2 GB

    let dest = out_dir.join(new_id);
    if dest.exists() {
        return Err(format!("目标目录已存在, 换个名字: {}", dest.display()));
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let staging = out_dir.join(format!(".staging-{new_id}-{}-{nanos}", std::process::id()));

    let result = extract_into_staging(zip_path, &staging, MAX_ENTRIES, MAX_TOTAL_UNCOMPRESSED);
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }

    if !staging.join("bookpack.json").exists() {
        let _ = fs::remove_dir_all(&staging);
        return Err("zip 内没有找到 bookpack.json, 不是有效的书包".into());
    }
    if let Err(e) = validate_bookpack(&staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }
    if dest.exists() {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("目标目录已存在, 换个名字: {}", dest.display()));
    }
    if let Err(e) = fs::rename(&staging, &dest) {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("落地书包目录失败: {e}"));
    }
    Ok(dest)
}

fn validate_bookpack(dir: &Path) -> Result<(), String> {
    let text = fs::read_to_string(dir.join("bookpack.json"))
        .map_err(|e| format!("读 bookpack.json 失败: {e}"))?;
    let raw: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("bookpack.json 解析失败: {e}"))?;
    crate::domain::bookpack::check_version(&raw)
}

fn extract_into_staging(
    zip_path: &Path,
    staging: &Path,
    max_entries: usize,
    max_total: u64,
) -> Result<(), String> {
    let file = fs::File::open(zip_path).map_err(|e| format!("打开 zip 失败: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("zip 格式无效: {e}"))?;
    if archive.len() > max_entries {
        return Err(format!(
            "zip 条目过多 ({} > {max_entries}), 拒绝解压",
            archive.len()
        ));
    }
    fs::create_dir_all(staging).map_err(|e| format!("建临时目录失败: {e}"))?;
    let mut total: u64 = 0;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读 zip 条目失败: {e}"))?;
        // enclosed_name() 拒绝 ".." 路径穿越/绝对路径等不安全条目, 返回 None 时跳过不解。
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        // 备料中间产物不该进书包; 即使备料台漏剔, 服务端也不落盘 (体积大头)。
        if is_intermediate(&rel) {
            continue;
        }
        let out_path = staging.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| format!("建目录失败: {e}"))?;
            continue;
        }
        total += entry.size();
        if total > max_total {
            return Err(format!(
                "zip 解压总量超过 {} GB, 拒绝解压",
                max_total / 1024 / 1024 / 1024
            ));
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("建父目录失败: {e}"))?;
        }
        let mut out = fs::File::create(&out_path).map_err(|e| format!("建文件失败: {e}"))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| format!("写文件失败: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "aidulc_transfer_test_{}_{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn make_sample_pack(dir: &Path) {
        fs::create_dir_all(dir.join("audio")).unwrap();
        fs::write(
            dir.join("bookpack.json"),
            br#"{"schemaVersion":1,"title":"Alice"}"#,
        )
        .unwrap();
        fs::write(dir.join("sentences.json"), b"[]").unwrap();
        fs::write(dir.join("audio").join("ch_001.opus"), b"fake opus bytes").unwrap();
    }

    #[test]
    fn export_then_import_roundtrip() {
        let src = tmp_dir("src_a");
        make_sample_pack(&src);
        let zip_path = tmp_dir("zipdst_a").join("book.zip");

        export_book_zip(&src, &zip_path).unwrap();
        assert!(zip_path.exists());

        let out_dir = tmp_dir("outdir_a");
        let dest = import_book_zip(&zip_path, &out_dir, "alice_2").unwrap();
        assert_eq!(dest, out_dir.join("alice_2"));
        assert!(dest.join("bookpack.json").exists());
        assert!(dest.join("audio").join("ch_001.opus").exists());
        let content = fs::read_to_string(dest.join("bookpack.json")).unwrap();
        assert!(content.contains("Alice"));

        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(zip_path.parent().unwrap());
        let _ = fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn export_missing_pack_dir_errors() {
        let missing = std::env::temp_dir().join("aidulc_does_not_exist_pack_xyz");
        let dest = tmp_dir("zipdst_b").join("book.zip");
        let err = export_book_zip(&missing, &dest).unwrap_err();
        assert!(err.contains("不存在"));
        let _ = fs::remove_dir_all(dest.parent().unwrap());
    }

    #[test]
    fn import_rejects_zip_without_bookpack() {
        let src = tmp_dir("src_c");
        fs::write(src.join("random.txt"), b"not a bookpack").unwrap();
        let zip_path = tmp_dir("zipdst_c").join("book.zip");
        export_book_zip(&src, &zip_path).unwrap();

        let out_dir = tmp_dir("outdir_c");
        let err = import_book_zip(&zip_path, &out_dir, "not_a_book").unwrap_err();
        assert!(err.contains("bookpack.json"));
        assert!(
            !out_dir.join("not_a_book").exists(),
            "校验失败应清理已解压的残留目录"
        );

        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(zip_path.parent().unwrap());
        let _ = fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn import_refuses_to_overwrite_existing_dest() {
        let src = tmp_dir("src_d");
        make_sample_pack(&src);
        let zip_path = tmp_dir("zipdst_d").join("book.zip");
        export_book_zip(&src, &zip_path).unwrap();

        let out_dir = tmp_dir("outdir_d");
        fs::create_dir_all(out_dir.join("dup")).unwrap();
        let err = import_book_zip(&zip_path, &out_dir, "dup").unwrap_err();
        assert!(err.contains("已存在"));

        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(zip_path.parent().unwrap());
        let _ = fs::remove_dir_all(&out_dir);
    }

    /// 直接拼一个 zip（不走 export_book_zip），用来测"外部来源的 zip 里带了中间产物"。
    /// 2026-11-29: 导出侧现在也丢 audio_raw/checkpoints，再用导出产物测导入侧的剥离就测空了。
    fn zip_files(zip_path: &Path, files: &[(&str, &[u8])]) {
        let f = fs::File::create(zip_path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, data) in files {
            z.start_file(*name, opts).unwrap();
            std::io::Write::write_all(&mut z, data).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn import_drops_intermediates_and_lands_atomically() {
        // Rev.2 §3.5-2: audio_raw/checkpoints 不进服务端; 成功后不留 staging 目录
        let zip_path = tmp_dir("zipdst_e").join("book.zip");
        zip_files(
            &zip_path,
            &[
                ("bookpack.json", br#"{"schemaVersion":1,"title":"Alice"}"#),
                ("audio/ch_001.opus", b"fake opus bytes"),
                ("audio_raw/ch_001.wav", b"raw"),
                ("checkpoints/c.json", b"{}"),
            ],
        );

        let out_dir = tmp_dir("outdir_e");
        let dest = import_book_zip(&zip_path, &out_dir, "alice_e").unwrap();
        assert!(dest.join("bookpack.json").exists());
        assert!(dest.join("audio").join("ch_001.opus").exists());
        assert!(!dest.join("audio_raw").exists(), "备料中间产物不应落盘");
        assert!(!dest.join("checkpoints").exists(), "checkpoint 不应落盘");
        let leftovers: Vec<_> = fs::read_dir(&out_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with(".staging-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "成功后不应残留 staging: {leftovers:?}"
        );

        let _ = fs::remove_dir_all(zip_path.parent().unwrap());
        let _ = fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn export_skips_intermediates() {
        // 2026-11-29: 导出侧与导入侧同一条判据, 别再出现"导出把 audio_raw 全带上、
        // 导入又立刻扔掉"(TTS 原始 wav 是体积大头, 还会顶穿服务端 1 GB 上传上限)。
        let src = tmp_dir("src_g");
        make_sample_pack(&src);
        fs::create_dir_all(src.join("audio_raw").join("ch_001")).unwrap();
        fs::write(
            src.join("audio_raw").join("ch_001").join("s00001.wav"),
            b"raw",
        )
        .unwrap();
        fs::create_dir_all(src.join("checkpoints")).unwrap();
        fs::write(src.join("checkpoints").join("c.json"), b"{}").unwrap();
        let zip_path = tmp_dir("zipdst_g").join("book.zip");
        export_book_zip(&src, &zip_path).unwrap();

        let mut archive = zip::ZipArchive::new(fs::File::open(&zip_path).unwrap()).unwrap();
        let names: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().to_string())
            .collect();
        assert!(
            !names.iter().any(|n| n.starts_with("audio_raw")),
            "audio_raw 不该进 zip: {names:?}"
        );
        assert!(
            !names.iter().any(|n| n.starts_with("checkpoints")),
            "checkpoints 不该进 zip: {names:?}"
        );
        assert!(
            names.iter().any(|n| n == "bookpack.json"),
            "书包本体要在: {names:?}"
        );
        assert!(
            names.iter().any(|n| n == "audio/ch_001.opus"),
            "成品音频要在: {names:?}"
        );

        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(zip_path.parent().unwrap());
    }

    #[test]
    fn import_rejects_future_bookpack_and_cleans_staging() {
        let src = tmp_dir("src_f");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("bookpack.json"), br#"{"schemaVersion":2}"#).unwrap();
        let zip_path = tmp_dir("zipdst_f").join("book.zip");
        export_book_zip(&src, &zip_path).unwrap();

        let out_dir = tmp_dir("outdir_f");
        let err = import_book_zip(&zip_path, &out_dir, "future").unwrap_err();
        assert!(err.contains("高于"), "应明确拒绝高版本书包: {err}");
        assert!(!out_dir.join("future").exists());
        let leftovers: Vec<_> = fs::read_dir(&out_dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with(".staging-"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "失败后必须清理 staging: {leftovers:?}"
        );

        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(zip_path.parent().unwrap());
        let _ = fs::remove_dir_all(&out_dir);
    }
}
