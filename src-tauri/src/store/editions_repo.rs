//! Editions are the only writer for generated book assets.

use crate::infrastructure::lock::MutexExt;
use crate::store::Db;
use rusqlite::params;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Edition {
    pub id: String,
    pub source_id: String,
    pub title: String,
    pub pack_dir: String,
    pub profile_id: String,
    pub status: String,
    pub chapter_count: i64,
    pub failed_count: i64,
    pub last_opened_at: Option<i64>,
    pub source_language: String,
    pub target_language: String,
    pub llm_id: Option<String>,
    pub tts_id: Option<String>,
    pub nlp_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    /// Rev.2 §3.5 (2026-11-29): 备料台本机的稳定 id —— 幂等推书的键。
    /// 网页手动上传的书没有 origin (按文件名生成 id, 现状行为)。
    #[serde(default)]
    pub origin_id: Option<String>,
    /// 最近一次推送的整包 sha256 (与客户端 `X-Content-SHA256` 比较, 相同则零写入)
    #[serde(default)]
    pub content_sha256: Option<String>,
    /// v41: 分类/分级标签 JSON 数组 (如 ["儿童","分级A1"]), 服务端管理台可编辑。
    #[serde(default)]
    pub tags: Vec<String>,
    /// v41: 作者 (bookpack 可选声明; 为空时客户端不显示)。
    #[serde(default)]
    pub author: String,
    /// v41: 书包体积 (字节) —— 客户端点「离线下载」前预知大小。
    #[serde(default)]
    pub pack_size_bytes: i64,
    /// v42 (P2-2b): catalog 物化元数据。None = 还没回填, 首次列表访问时解析一次
    /// bookpack.json 后写回 (`meta_updated_at`), 之后列表不再 N+1 读包。
    #[serde(default)]
    pub cover_file: Option<String>,
    #[serde(default)]
    pub sentence_count: Option<i64>,
    #[serde(default)]
    pub audio_seconds: Option<i64>,
    #[serde(default)]
    pub aac_status: Option<String>,
    #[serde(default)]
    pub meta_updated_at: Option<i64>,
}

pub struct EditionsRepo<'a> {
    db: &'a Db,
}

impl<'a> EditionsRepo<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self { db }
    }

    const COLS: &'static str = "id, source_id, title, pack_dir, profile_id, status,
        chapter_count, failed_count, last_opened_at, source_language, target_language,
        llm_id, tts_id, nlp_id, created_at, updated_at, origin_id, content_sha256,
        tags, author, pack_size_bytes, cover_file, sentence_count, audio_seconds, aac_status,
        meta_updated_at";

    fn row(r: &rusqlite::Row) -> rusqlite::Result<Edition> {
        let tags: String = r.get(18)?;
        Ok(Edition {
            id: r.get(0)?,
            source_id: r.get(1)?,
            title: r.get(2)?,
            pack_dir: r.get(3)?,
            profile_id: r.get(4)?,
            status: r.get(5)?,
            chapter_count: r.get(6)?,
            failed_count: r.get(7)?,
            last_opened_at: r.get(8)?,
            source_language: r.get(9)?,
            target_language: r.get(10)?,
            llm_id: r.get(11)?,
            tts_id: r.get(12)?,
            nlp_id: r.get(13)?,
            created_at: r.get(14)?,
            updated_at: r.get(15)?,
            origin_id: r.get(16)?,
            content_sha256: r.get(17)?,
            tags: serde_json::from_str(&tags).unwrap_or_default(),
            author: r.get(19)?,
            pack_size_bytes: r.get(20)?,
            cover_file: r.get(21)?,
            sentence_count: r.get(22)?,
            audio_seconds: r.get(23)?,
            aac_status: r.get(24)?,
            meta_updated_at: r.get(25)?,
        })
    }

    pub fn upsert(&self, e: &Edition) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "INSERT INTO editions (id,source_id,title,pack_dir,profile_id,status,chapter_count,failed_count,
                last_opened_at,source_language,target_language,llm_id,tts_id,nlp_id,created_at,updated_at,origin_id,content_sha256,
                tags,author,pack_size_bytes,cover_file,sentence_count,audio_seconds,aac_status,meta_updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26)
             ON CONFLICT(id) DO UPDATE SET source_id=excluded.source_id,title=excluded.title,
                pack_dir=excluded.pack_dir,profile_id=excluded.profile_id,status=excluded.status,
                chapter_count=excluded.chapter_count,failed_count=excluded.failed_count,
                source_language=excluded.source_language,target_language=excluded.target_language,
                llm_id=excluded.llm_id,tts_id=excluded.tts_id,nlp_id=excluded.nlp_id,
                origin_id=excluded.origin_id,content_sha256=excluded.content_sha256,
                tags=excluded.tags,author=excluded.author,pack_size_bytes=excluded.pack_size_bytes,
                cover_file=excluded.cover_file,sentence_count=excluded.sentence_count,
                audio_seconds=excluded.audio_seconds,aac_status=excluded.aac_status,
                meta_updated_at=excluded.meta_updated_at,
                updated_at=excluded.updated_at",
            params![e.id,e.source_id,e.title,e.pack_dir,e.profile_id,e.status,e.chapter_count,e.failed_count,
                e.last_opened_at,e.source_language,e.target_language,e.llm_id,e.tts_id,e.nlp_id,e.created_at,e.updated_at,
                e.origin_id,e.content_sha256,
                serde_json::to_string(&e.tags).unwrap_or_else(|_| "[]".into()),
                e.author,e.pack_size_bytes,
                e.cover_file,e.sentence_count,e.audio_seconds,e.aac_status,e.meta_updated_at],
        ).map_err(|e| format!("写成品失败: {e}"))?;
        Ok(())
    }

    /// v42 (P2-2b): 写回物化的 catalog 元数据 (cover/句数/音频时长/AAC 状态)。
    /// 由 catalog 列表首次访问回填, 之后列表不再解析 bookpack.json。
    pub fn set_meta(
        &self,
        id: &str,
        cover_file: Option<&str>,
        sentence_count: Option<i64>,
        audio_seconds: Option<i64>,
        aac_status: Option<&str>,
    ) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE editions SET cover_file=?1, sentence_count=?2, audio_seconds=?3,
                aac_status=?4, meta_updated_at=?5 WHERE id=?6",
            params![
                cover_file,
                sentence_count,
                audio_seconds,
                aac_status,
                crate::store::now_ms_for_store(),
                id
            ],
        )
        .map_err(|e| format!("写 catalog 元数据失败: {e}"))?;
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<Edition> {
        let conn = self.db.conn.lock_or_recover();
        conn.query_row(
            &format!("SELECT {} FROM editions WHERE id=?1", Self::COLS),
            [id],
            Self::row,
        )
        .ok()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn find_by_asset_key(
        &self,
        source_id: &str,
        profile_id: &str,
        source_language: &str,
        target_language: &str,
        llm_id: Option<&str>,
        tts_id: Option<&str>,
        nlp_id: Option<&str>,
    ) -> Option<Edition> {
        let conn = self.db.conn.lock_or_recover();
        conn.query_row(
            &format!(
                "SELECT {} FROM editions WHERE source_id=?1 AND profile_id=?2
            AND source_language=?3 AND target_language=?4 AND coalesce(llm_id,'')=coalesce(?5,'')
            AND coalesce(tts_id,'')=coalesce(?6,'') AND coalesce(nlp_id,'')=coalesce(?7,'')",
                Self::COLS
            ),
            params![
                source_id,
                profile_id,
                source_language,
                target_language,
                llm_id,
                tts_id,
                nlp_id
            ],
            Self::row,
        )
        .ok()
    }

    pub fn list_by_source(&self, source_id: &str) -> Vec<Edition> {
        let conn = self.db.conn.lock_or_recover();
        let mut s = conn
            .prepare(&format!(
                "SELECT {} FROM editions WHERE source_id=?1 ORDER BY updated_at DESC",
                Self::COLS
            ))
            .unwrap();
        s.query_map([source_id], Self::row)
            .unwrap()
            .filter_map(|r| r.ok())
            .collect()
    }

    pub fn list(&self) -> Vec<Edition> {
        let conn = self.db.conn.lock_or_recover();
        let mut s = conn
            .prepare(&format!(
                "SELECT {} FROM editions ORDER BY updated_at DESC",
                Self::COLS
            ))
            .unwrap();
        s.query_map([], Self::row)
            .unwrap()
            .filter_map(|r| r.ok())
            .collect()
    }

    pub fn find_by_pack_dir(&self, pack_dir: &str) -> Option<Edition> {
        let conn = self.db.conn.lock_or_recover();
        conn.query_row(
            &format!("SELECT {} FROM editions WHERE pack_dir=?1", Self::COLS),
            [pack_dir],
            Self::row,
        )
        .ok()
    }

    /// Rev.2 §3.5: 幂等推书按 origin_id 找已有书。
    pub fn find_by_origin(&self, origin_id: &str) -> Option<Edition> {
        let conn = self.db.conn.lock_or_recover();
        conn.query_row(
            &format!(
                "SELECT {} FROM editions WHERE origin_id=?1 LIMIT 1",
                Self::COLS
            ),
            [origin_id],
            Self::row,
        )
        .ok()
    }

    /// 推送成功后记录来源/整包摘要 (单独方法, 避免 register_book 的签名再膨胀)。
    pub fn set_origin_sha(
        &self,
        id: &str,
        origin_id: &str,
        sha256: &str,
        now: i64,
    ) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE editions SET origin_id=?1, content_sha256=?2, updated_at=?3 WHERE id=?4",
            params![origin_id, sha256, now, id],
        )
        .map_err(|e| format!("记录推送摘要失败: {e}"))?;
        Ok(())
    }

    /// 管理员改标签后立即生效 (只碰 tags, 不动其余元数据)。
    pub fn set_tags(&self, id: &str, tags: &[String]) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE editions SET tags=?1, updated_at=?2 WHERE id=?3",
            params![
                serde_json::to_string(tags).unwrap_or_else(|_| "[]".into()),
                crate::store::now_ms_for_store(),
                id
            ],
        )
        .map_err(|e| format!("更新标签失败: {e}"))?;
        Ok(())
    }

    /// P2-6a: 批量标签操作 (add/remove/replace) —— 先校验全部 id, 再单事务应用。
    /// 未知 id 直接报错且**一个都不写** (不做部分成功); 结果做 trim/大小写不敏感去重,
    /// 单标签 ≤32 字符、每本 ≤32 个, 超限报错而不是截断。
    pub fn apply_tag_operation(
        &self,
        op: &str,
        ids: &[String],
        tags: &[String],
    ) -> Result<Vec<Edition>, String> {
        let op = op.trim().to_ascii_lowercase();
        if !matches!(op.as_str(), "add" | "remove" | "replace") {
            return Err("op 只能是 add/remove/replace".into());
        }
        let mut normalized: Vec<String> = Vec::new();
        for raw in tags {
            let t = raw.trim();
            if t.is_empty() || t.chars().count() > 32 {
                return Err(format!("标签不合法: {raw:?} (1-32 字符)"));
            }
            if !normalized.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                normalized.push(t.to_string());
            }
        }
        if normalized.len() > 32 {
            return Err("单本书最多 32 个标签".into());
        }
        if ids.is_empty() {
            return Err("ids 不能为空".into());
        }
        let mut current: Vec<Edition> = Vec::with_capacity(ids.len());
        for id in ids {
            match self.get(id) {
                Some(e) => current.push(e),
                None => return Err(format!("书包不存在: {id}")),
            }
        }
        let now = crate::store::now_ms_for_store();
        let conn = self.db.conn.lock_or_recover();
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| format!("开标签事务失败: {e}"))?;
        let mut out = Vec::with_capacity(current.len());
        for mut e in current {
            let next = match op.as_str() {
                "add" => {
                    let mut v = e.tags.clone();
                    for t in &normalized {
                        if !v.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                            v.push(t.clone());
                        }
                    }
                    v
                }
                "remove" => e
                    .tags
                    .iter()
                    .filter(|x| !normalized.iter().any(|t| t.eq_ignore_ascii_case(x)))
                    .cloned()
                    .collect(),
                _ => normalized.clone(),
            };
            tx.execute(
                "UPDATE editions SET tags=?1, updated_at=?2 WHERE id=?3",
                params![
                    serde_json::to_string(&next).unwrap_or_else(|_| "[]".into()),
                    now,
                    e.id
                ],
            )
            .map_err(|err| format!("更新标签失败: {err}"))?;
            e.tags = next;
            e.updated_at = now;
            out.push(e);
        }
        tx.commit().map_err(|e| format!("提交标签事务失败: {e}"))?;
        Ok(out)
    }

    /// 标签词表: 从 editions.tags 聚合 (不新增表), 返回 (标签, 书数), 按书数降序。
    pub fn tag_counts(&self) -> Vec<(String, i64)> {
        let mut map: std::collections::BTreeMap<String, (String, i64)> =
            std::collections::BTreeMap::new();
        for e in self.list() {
            for t in e.tags {
                let key = t.to_lowercase();
                let entry = map.entry(key).or_insert((t, 0));
                entry.1 += 1;
            }
        }
        let mut out: Vec<(String, i64)> = map.into_values().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        out
    }

    /// 书包体积 (推送/导入时记录; 缺值时按需补算一次, 供离线下载前预知大小)。
    pub fn set_pack_size(&self, id: &str, size: i64) -> Result<(), String> {
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "UPDATE editions SET pack_size_bytes=?1 WHERE id=?2",
            params![size, id],
        )
        .map_err(|e| format!("更新书包体积失败: {e}"))?;
        Ok(())
    }
}
