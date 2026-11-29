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
    // 2026-11-29 (Rev.2 §3.5 DoD): 幂等推书按**整包 sha256** 判断"是否已是最新",
    // 所以导出必须是字节确定性的 —— 固定时间戳 + 固定条目顺序, 否则同一本书
    // 每次导出 sha 都不同, 服务端永远判定"内容变了"而重复替换。
    let fixed_time = zip::DateTime::from_date_and_time(2000, 1, 1, 0, 0, 0)
        .map_err(|_| "构造固定 zip 时间戳失败".to_string())?;
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .last_modified_time(fixed_time);

    let mut entries: Vec<PathBuf> = vec![];
    collect_files(pack_dir, pack_dir, &mut entries)
        .map_err(|e| format!("遍历书包目录失败: {e}"))?;
    // Rev.2 §3.5 (2026-11-29): 导出与导入两侧用同一条判据剔掉备料中间产物。
    // 实测一本书 792 MB, 其中 audio_raw 742.6 MB; 带上它 zip 会大几十倍, 还会顶穿
    // 服务端 1 GB 上传上限。瘦身后约 45 MB。
    entries.retain(|rel| !is_intermediate(rel));
    entries.sort();

    let mut buf = Vec::new();
    for rel in &entries {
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

/// Rev.2 §3.5: 幂等推书"原地替换"的落地实现。
///
/// 注意: 不能真的 rename 旧目录 —— Windows 上只要有 ffmpeg 转码任务还开着
/// `audio/*.opus`, 目录 rename 就会 `拒绝访问 (os error 5)` (实测第二次推同一本
/// 在预转期间必失败)。改为**版本化目录**: 新内容解到 `<id>-v<ts>`, 返回新路径,
/// DB 的 pack_dir 指过去; 旧目录由调用方稍后重试清理。edition_id 不变, 进度/
/// 书签/生词出处全部不受影响; 媒体 URL 用 edition_id, 也不受 pack 路径变化影响。
pub fn replace_book_zip(zip_path: &Path, old_pack: &Path) -> Result<PathBuf, String> {
    const MAX_ENTRIES: usize = 5_000;
    const MAX_TOTAL_UNCOMPRESSED: u64 = 2 * 1024 * 1024 * 1024;
    if !old_pack.is_dir() {
        return Err(format!("要替换的书包目录不存在: {}", old_pack.display()));
    }
    let parent = old_pack.parent().ok_or("书包目录没有父目录")?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = old_pack
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "book".into());
    let new_dir = parent.join(format!("{name}-v{nanos}"));
    let staging = parent.join(format!(".staging-{name}-{}-{nanos}", std::process::id()));

    if let Err(e) = extract_into_staging(zip_path, &staging, MAX_ENTRIES, MAX_TOTAL_UNCOMPRESSED) {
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
    if new_dir.exists() {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("目标目录已存在, 换个名字: {}", new_dir.display()));
    }
    if let Err(e) = fs::rename(&staging, &new_dir) {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("落地新书包目录失败: {e}"));
    }
    Ok(new_dir)
}

/// 旧 pack 目录的延迟清理: 转码/播放可能还开着文件, Windows 上直接删会失败。
/// 先尝试 rename 成 `.trash-*` (启动清扫会兜底), 成功后删除。
pub fn cleanup_old_pack(old_pack: &Path) {
    for _ in 0..30 {
        if !old_pack.exists() {
            return;
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let trash = old_pack.with_file_name(format!(
            ".trash-{}-{nanos}",
            old_pack
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "book".into())
        ));
        if fs::rename(old_pack, &trash).is_ok() {
            let _ = fs::remove_dir_all(&trash);
            return;
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    let _ = fs::remove_dir_all(old_pack);
}

/// 书的结构指纹 (章节数, 句数, 音频秒数) —— 推书替换后判断 `layout_changed`。
pub fn bookpack_layout(pack_dir: &Path) -> (i64, i64, i64) {
    let Ok(text) = fs::read_to_string(pack_dir.join("bookpack.json")) else {
        return (0, 0, 0);
    };
    let chapters = crate::application::library_service::parse_bookpack_meta(&text)
        .map(|(_, c, _)| c)
        .unwrap_or(0);
    let (sentences, audio) = crate::application::library_service::parse_bookpack_counts(&text);
    (chapters, sentences, audio)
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

    #[test]
    fn export_is_byte_deterministic() {
        // Rev.2 §3.5: 同一书包两次导出必须字节一致, 否则服务端 sha 幂等永远不命中
        let src = tmp_dir("src_det");
        make_sample_pack(&src);
        let a = tmp_dir("zipdet_a").join("a.zip");
        let b = tmp_dir("zipdet_b").join("b.zip");
        export_book_zip(&src, &a).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        export_book_zip(&src, &b).unwrap();
        assert_eq!(
            fs::read(&a).unwrap(),
            fs::read(&b).unwrap(),
            "导出必须字节确定"
        );

        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(a.parent().unwrap());
        let _ = fs::remove_dir_all(b.parent().unwrap());
    }
}
