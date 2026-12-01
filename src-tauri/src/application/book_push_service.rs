//! application/book_push_service.rs —— 推书入库与原地替换业务逻辑 (G4/G7)
//!
//! 职责边界:
//! - 从 `server/v1_books.rs` 剥离 HTTP 路由/鉴权/流式接收之外的纯入库逻辑
//! - 已有 origin_id 时原地替换 pack (保留服务端 edition_id 与阅读进度/笔记)
//! - 新 origin_id 时导入并登记书目

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

use crate::application::{
    audio_transcode_service, book_ingest_service::PackDeclared, book_transfer_service,
    library_service,
};
use crate::store::editions_repo::{Edition, EditionsRepo};
use crate::store::Db;

/// 推书时可携带的多语种/标签声明 (G7)。请求头优先, bookpack.json 内声明兜底;
/// 都没有时保持 v1 兼容默认 (en / zh-CN / 无标签)。
#[derive(Debug, Clone, Default)]
pub struct PushMeta {
    pub source_language: Option<String>,
    pub target_language: Option<String>,
    pub tags: Vec<String>,
    pub author: Option<String>,
}

impl PushMeta {
    /// 合并 bookpack.json 里的可选声明 (包内声明弱于请求头, 只在缺项时补)。
    pub fn merge_pack(&mut self, text: &str) {
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let d = PackDeclared::from_bookpack(&v);
        if self.source_language.is_none() {
            self.source_language = d.source_language;
        }
        if self.target_language.is_none() {
            self.target_language = d.target_language;
        }
        if self.author.is_none() {
            self.author = d.author;
        }
        if self.tags.is_empty() {
            self.tags = d.tags;
        }
    }

    pub fn source(&self) -> String {
        self.source_language.clone().unwrap_or_else(|| "en".into())
    }

    pub fn target(&self) -> String {
        self.target_language
            .clone()
            .unwrap_or_else(|| "zh-CN".into())
    }
}

pub struct PushOutcome {
    pub status: u16,
    pub data: Value,
    pub transcode: Option<(String, PathBuf)>,
}

pub struct PushFailure {
    pub status: u16,
    pub code: String,
    pub message: String,
}

pub fn safe_origin(origin: &str) -> Option<String> {
    let out: String = origin
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if out.trim_matches('_').is_empty() || out.len() > 64 {
        None
    } else {
        Some(out)
    }
}

fn dir_size(path: &Path) -> i64 {
    let Ok(rd) = std::fs::read_dir(path) else {
        return 0;
    };
    rd.flatten()
        .map(|e| {
            let p = e.path();
            match e.metadata() {
                Ok(m) if m.is_dir() => dir_size(&p),
                Ok(m) => m.len() as i64,
                Err(_) => 0,
            }
        })
        .sum()
}

fn bookpack_profile(text: &str) -> String {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| {
            v.get("profile")
                .and_then(|p| p.get("id"))
                .and_then(|i| i.as_str())
                .map(String::from)
        })
        .unwrap_or_else(|| "default".into())
}

fn pack_err(e: String) -> PushFailure {
    let code = if e.contains("高于") {
        "UNSUPPORTED_BOOKPACK_VERSION"
    } else {
        "BAD_BOOKPACK"
    };
    PushFailure {
        status: 422,
        code: code.into(),
        message: e,
    }
}

fn read_pack_json(pack: &Path) -> Result<String, PushFailure> {
    std::fs::read_to_string(pack.join("bookpack.json")).map_err(|e| PushFailure {
        status: 400,
        code: "BAD_BOOKPACK".into(),
        message: e.to_string(),
    })
}

pub fn apply_push(
    db: &Db,
    data_dir: &Path,
    out_dir: &Path,
    origin_id: &str,
    sha: &str,
    zip: &Path,
    meta: &PushMeta,
) -> Result<PushOutcome, PushFailure> {
    let repo = EditionsRepo::new(db);
    if let Some(ed) = repo.find_by_origin(origin_id) {
        return replace_existing_push(db, data_dir, ed, origin_id, sha, zip, meta);
    }
    apply_new_push(db, out_dir, origin_id, sha, zip, meta)
}

/// 已有书包的原地替换 (保留服务端 edition_id, 进度/笔记出处不丢)。
fn replace_existing_push(
    db: &Db,
    data_dir: &Path,
    ed: Edition,
    origin_id: &str,
    sha: &str,
    zip: &Path,
    meta: &PushMeta,
) -> Result<PushOutcome, PushFailure> {
    let repo = EditionsRepo::new(db);
    let now = crate::store::now_ms_for_store();
    // 内容没变 → 零写入 (重推同一本不该产生任何 IO)
    if ed.content_sha256.as_deref() == Some(sha) {
        return Ok(PushOutcome {
            status: 200,
            data: json!({
                "id": ed.id, "origin_id": origin_id, "unchanged": true,
                "replaced": false, "layout_changed": false,
            }),
            transcode: None,
        });
    }
    let pack = PathBuf::from(&ed.pack_dir);
    let old_layout = book_transfer_service::bookpack_layout(&pack);
    let new_pack = book_transfer_service::replace_book_zip(zip, &pack).map_err(pack_err)?;
    // 旧目录延迟清理: 转码/播放可能还开着文件, Windows 上直接删会失败
    let old_pack = pack.clone();
    std::thread::spawn(move || {
        book_transfer_service::cleanup_old_pack(&old_pack);
    });
    let new_layout = book_transfer_service::bookpack_layout(&new_pack);
    let text = read_pack_json(&new_pack)?;
    let (title, chapters, failed) =
        library_service::parse_bookpack_meta(&text).ok_or_else(|| PushFailure {
            status: 400,
            code: "BAD_BOOKPACK".into(),
            message: "bookpack.json 缺少必要字段".into(),
        })?;
    let mut meta = meta.clone();
    meta.merge_pack(&text);
    let mut updated = ed;
    updated.title = title;
    updated.profile_id = bookpack_profile(&text);
    updated.pack_dir = new_pack.to_string_lossy().to_string();
    updated.chapter_count = chapters;
    updated.failed_count = failed;
    updated.status = if failed > 0 { "partial" } else { "ready" }.into();
    updated.origin_id = Some(origin_id.to_string());
    updated.content_sha256 = Some(sha.to_string());
    updated.source_language = meta.source();
    updated.target_language = meta.target();
    if let Some(a) = meta.author.clone().filter(|a| !a.is_empty()) {
        updated.author = a;
    }
    // 管理台手工打的标签在同书重推时自动保留并合并。
    for tag in &meta.tags {
        if !updated.tags.iter().any(|t| t == tag) {
            updated.tags.push(tag.clone());
        }
    }
    updated.pack_size_bytes = dir_size(&new_pack);
    updated.updated_at = now;
    repo.upsert(&updated).map_err(|e| PushFailure {
        status: 500,
        code: "INTERNAL".into(),
        message: e,
    })?;
    // 书包内容变了, 旧 AAC 缓存作废; 由异步侧重新排预转
    audio_transcode_service::remove_edition_cache(data_dir, &updated.id);
    let layout_changed = old_layout.0 != new_layout.0 || old_layout.1 != new_layout.1;
    let data = json!({
        "id": updated.id, "origin_id": origin_id, "unchanged": false,
        "replaced": true, "layout_changed": layout_changed,
    });
    Ok(PushOutcome {
        status: 200,
        data,
        transcode: Some((updated.id, new_pack)),
    })
}

/// 新书包入库 (无 origin 冲突时的首次推送)。
fn apply_new_push(
    db: &Db,
    out_dir: &Path,
    origin_id: &str,
    sha: &str,
    zip: &Path,
    meta: &PushMeta,
) -> Result<PushOutcome, PushFailure> {
    let repo = EditionsRepo::new(db);
    let now = crate::store::now_ms_for_store();
    let new_id = format!(
        "push-{}",
        safe_origin(origin_id).unwrap_or_else(|| "book".into())
    );
    if repo.get(&new_id).is_some() {
        return Err(PushFailure {
            status: 409,
            code: "ID_CONFLICT".into(),
            message: "服务端已有同名 push 书包".into(),
        });
    }
    let pack = book_transfer_service::import_book_zip(zip, out_dir, &new_id).map_err(pack_err)?;
    let text = read_pack_json(&pack)?;
    let profile_id = bookpack_profile(&text);
    let mut meta = meta.clone();
    meta.merge_pack(&text);
    if library_service::register_book(
        db,
        new_id.clone(),
        &pack.to_string_lossy(),
        String::new(),
        new_id.clone(),
        profile_id,
        meta.source(),
        meta.target(),
        None,
        None,
        None,
    )
    .is_none()
    {
        let _ = std::fs::remove_dir_all(&pack);
        return Err(PushFailure {
            status: 400,
            code: "BAD_BOOKPACK".into(),
            message: "bookpack.json 缺少必要字段".into(),
        });
    }
    repo.set_origin_sha(&new_id, origin_id, sha, now)
        .map_err(|e| PushFailure {
            status: 500,
            code: "INTERNAL".into(),
            message: e,
        })?;
    // 标签/作者/体积 (register_book 不带这些 v41 新字段)。
    if !meta.tags.is_empty() {
        let _ = repo.set_tags(&new_id, &meta.tags);
    }
    if let Some(a) = meta.author.clone().filter(|a| !a.is_empty()) {
        if let Some(mut e) = repo.get(&new_id) {
            e.author = a;
            let _ = repo.upsert(&e);
        }
    }
    let _ = repo.set_pack_size(&new_id, dir_size(&pack));
    Ok(PushOutcome {
        status: 201,
        data: json!({
            "id": new_id, "origin_id": origin_id, "unchanged": false,
            "replaced": false, "layout_changed": false,
        }),
        transcode: Some((new_id, pack)),
    })
}
