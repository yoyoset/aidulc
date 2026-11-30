//! application/book_ingest_service.rs —— 两种入库路径共用的 bookpack 元数据解析 (P2-3)
//!
//! PUT 推书与网页上传各写一套元数据, 结果是"同一本书在两条路径下语种/标签/作者不同"。
//! 这里只做两件事: 从 bookpack.json 读可选声明, 写回 edition 的对应列;
//! 读取路径(标题/章节/打包)仍由 `book_transfer_service` 与 `library_service` 负责。
//! 解析规则与推书请求头合并逻辑保持一致: 键名兼容 `sourceLanguage` / `source_language`。

use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PackDeclared {
    pub source_language: Option<String>,
    pub target_language: Option<String>,
    pub tags: Vec<String>,
    pub author: Option<String>,
}

impl PackDeclared {
    pub fn from_bookpack(v: &Value) -> Self {
        let get = |keys: &[&str]| -> Option<String> {
            keys.iter()
                .find_map(|k| v.get(*k).and_then(|x| x.as_str()))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        let tags = v
            .get("tags")
            .and_then(|x| x.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            source_language: get(&["sourceLanguage", "source_language"]).map(|s| s.to_lowercase()),
            target_language: get(&["targetLanguage", "target_language"]),
            tags,
            author: get(&["author"]),
        }
    }

    pub fn source_language(&self) -> String {
        self.source_language.clone().unwrap_or_else(|| "en".into())
    }

    pub fn target_language(&self) -> String {
        self.target_language
            .clone()
            .unwrap_or_else(|| "zh-CN".into())
    }
}

/// 把声明写回 edition。只写声明里真实存在的字段 —— 旧书包缺 author/tags 时保持原值
/// (显示 unknown/空, 不猜)。`editions` 仍由 `editions_repo` 单写。
pub fn apply_declared(
    db: &crate::store::Db,
    edition_id: &str,
    d: &PackDeclared,
) -> Result<(), String> {
    let repo = crate::store::editions_repo::EditionsRepo::new(db);
    let Some(mut e) = repo.get(edition_id) else {
        return Err(format!("成品不存在: {edition_id}"));
    };
    let mut changed = false;
    if let Some(lang) = &d.source_language {
        if !lang.eq_ignore_ascii_case(&e.source_language) {
            e.source_language = lang.clone();
            changed = true;
        }
    }
    if let Some(t) = &d.target_language {
        if !t.eq_ignore_ascii_case(&e.target_language) {
            e.target_language = t.clone();
            changed = true;
        }
    }
    if let Some(a) = &d.author {
        if a != &e.author {
            e.author = a.clone();
            changed = true;
        }
    }
    if changed {
        e.updated_at = crate::store::now_ms_for_store();
        repo.upsert(&e)?;
    }
    if !d.tags.is_empty() {
        repo.set_tags(edition_id, &d.tags)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_both_key_styles_and_defaults() {
        let d = PackDeclared::from_bookpack(&json!({
            "sourceLanguage": " JA ",
            "target_language": "zh-TW",
            "author": " 山田 ",
            "tags": [" 儿童 ", "", "分级A1"]
        }));
        assert_eq!(d.source_language.as_deref(), Some("ja"));
        assert_eq!(d.target_language.as_deref(), Some("zh-TW"));
        assert_eq!(d.author.as_deref(), Some("山田"));
        assert_eq!(d.tags, vec!["儿童", "分级A1"]);
        let empty = PackDeclared::from_bookpack(&json!({}));
        assert_eq!(empty.source_language(), "en");
        assert_eq!(empty.target_language(), "zh-CN");
        assert!(empty.tags.is_empty());
        assert!(empty.author.is_none());
    }

    #[test]
    fn apply_declared_updates_edition_fields_and_tags() {
        let path = std::env::temp_dir().join(format!(
            "aidulc_ingest_{}_{}.db",
            std::process::id(),
            crate::store::now_ms_for_store()
        ));
        let _ = std::fs::remove_file(&path);
        let db = crate::store::Db::open(path.to_str().unwrap()).unwrap();
        let repo = crate::store::editions_repo::EditionsRepo::new(&db);
        repo.upsert(&crate::store::editions_repo::Edition {
            id: "e1".into(),
            source_id: "s1".into(),
            title: "t".into(),
            pack_dir: "p".into(),
            profile_id: "default".into(),
            status: "ready".into(),
            chapter_count: 1,
            failed_count: 0,
            last_opened_at: None,
            source_language: "en".into(),
            target_language: "zh-CN".into(),
            llm_id: None,
            tts_id: None,
            nlp_id: None,
            created_at: 1,
            updated_at: 1,
            origin_id: None,
            content_sha256: None,
            tags: vec![],
            author: String::new(),
            pack_size_bytes: 0,
            cover_file: None,
            sentence_count: None,
            audio_seconds: None,
            aac_status: None,
            meta_updated_at: None,
        })
        .unwrap();
        let d = PackDeclared {
            source_language: Some("ja".into()),
            target_language: Some("zh-TW".into()),
            tags: vec!["儿童".into()],
            author: Some("山田".into()),
        };
        apply_declared(&db, "e1", &d).unwrap();
        let e = repo.get("e1").unwrap();
        assert_eq!(e.source_language, "ja");
        assert_eq!(e.target_language, "zh-TW");
        assert_eq!(e.author, "山田");
        assert_eq!(e.tags, vec!["儿童"]);
        // 再次应用 (幂等) 不应丢标签/作者
        apply_declared(&db, "e1", &d).unwrap();
        let e = repo.get("e1").unwrap();
        assert_eq!(e.tags, vec!["儿童"]);
        assert_eq!(e.author, "山田");
    }
}
