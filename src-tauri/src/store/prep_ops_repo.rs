//! store/prep_ops_repo.rs —— 备料中心运维表唯一写者 (v43, 2026-12-01)
//!
//! 两张表同源 (同属"备料节点与入库流水"这一个域), 共用一个 repo:
//! - `prep_nodes`: 制片端每 20s 一次心跳的在线状态 (idle / busy / offline);
//! - `ingest_logs`: 推书 / 上传 / 随手短文的入库流水, 成败都记, 供管理员排错。
//!
//! 离线判定刻意不靠后台任务: 查询时用 `now - last_heartbeat_at > 60s` **实时计算**,
//! 避免一个"每分钟扫全表写状态"的定时器制造写放大与漂移 (docs/02 §5.1 M6)。

use crate::infrastructure::lock::MutexExt;
use crate::store::Db;
use rusqlite::params;
use serde::{Deserialize, Serialize};

pub const HEARTBEAT_TTL_MS: i64 = 60_000;
pub const STATUS_IDLE: &str = "idle";
pub const STATUS_BUSY: &str = "busy";
pub const STATUS_OFFLINE: &str = "offline";

pub const SOURCE_PREP_PUSH: &str = "prep_push";
pub const SOURCE_COLAB_PUSH: &str = "colab_push";
pub const SOURCE_WEB_UPLOAD: &str = "web_upload";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PrepNode {
    pub node_id: String,
    pub name: String,
    pub platform: String,
    #[serde(default)]
    pub host_hint: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub current_job_title: String,
    #[serde(default)]
    pub current_stage: String,
    #[serde(default)]
    pub progress_pct: i64,
    #[serde(default)]
    pub last_heartbeat_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct IngestLog {
    pub id: String,
    #[serde(default)]
    pub node_id: String,
    pub source: String,
    pub origin_id: String,
    #[serde(default)]
    pub book_title: String,
    pub status: String,
    #[serde(default)]
    pub detail_json: String,
    #[serde(default)]
    pub created_at: i64,
}

pub struct PrepOpsRepo<'a> {
    db: &'a Db,
}

impl<'a> PrepOpsRepo<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self { db }
    }

    /// 心跳 upsert。同一 node_id 覆盖, 因此"最后一次心跳"天然只有一行。
    pub fn upsert_node(&self, node: &PrepNode, now: i64) -> Result<(), String> {
        if node.node_id.trim().is_empty() {
            return Err("node_id 不能为空".into());
        }
        let status = match node.status.as_str() {
            STATUS_BUSY => STATUS_BUSY,
            STATUS_OFFLINE => STATUS_OFFLINE,
            _ => STATUS_IDLE,
        };
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "INSERT INTO prep_nodes
                (node_id, name, platform, host_hint, status, current_job_title,
                 current_stage, progress_pct, last_heartbeat_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(node_id) DO UPDATE SET
                name = excluded.name, platform = excluded.platform,
                host_hint = excluded.host_hint, status = excluded.status,
                current_job_title = excluded.current_job_title,
                current_stage = excluded.current_stage,
                progress_pct = excluded.progress_pct,
                last_heartbeat_at = excluded.last_heartbeat_at",
            params![
                node.node_id.trim(),
                node.name.trim(),
                node.platform.trim(),
                node.host_hint,
                status,
                node.current_job_title,
                node.current_stage,
                node.progress_pct.clamp(0, 100),
                now,
            ],
        )
        .map_err(|e| format!("写 prep_nodes 失败: {e}"))?;
        Ok(())
    }

    /// 节点列表 (按最近心跳倒序)。`status` 字段在读取时按 TTL 实时重算:
    /// 超过 60s 无心跳一律 offline, 不管库里上次写的是什么。
    pub fn list_nodes(&self, now: i64) -> Vec<PrepNode> {
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = match conn.prepare(
            "SELECT node_id, name, platform, host_hint, status, current_job_title,
                    current_stage, progress_pct, last_heartbeat_at
             FROM prep_nodes ORDER BY last_heartbeat_at DESC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        let mut nodes: Vec<PrepNode> = stmt
            .query_map([], |r| {
                Ok(PrepNode {
                    node_id: r.get(0)?,
                    name: r.get(1)?,
                    platform: r.get(2)?,
                    host_hint: r.get(3)?,
                    status: r.get(4)?,
                    current_job_title: r.get(5)?,
                    current_stage: r.get(6)?,
                    progress_pct: r.get(7)?,
                    last_heartbeat_at: r.get(8)?,
                })
            })
            .map(|it| it.filter_map(|r| r.ok()).collect())
            .unwrap_or_default();
        drop(stmt);
        drop(conn);
        for n in &mut nodes {
            if now - n.last_heartbeat_at > HEARTBEAT_TTL_MS {
                n.status = STATUS_OFFLINE.to_string();
                n.progress_pct = 0;
            }
        }
        nodes
    }

    /// 入库流水。`status` 只允许 success / failed; 失败必须带 detail_json。
    pub fn record_ingest(&self, log: &IngestLog) -> Result<(), String> {
        let status = if log.status == "failed" {
            "failed"
        } else {
            "success"
        };
        let conn = self.db.conn.lock_or_recover();
        conn.execute(
            "INSERT OR REPLACE INTO ingest_logs
                (id, node_id, source, origin_id, book_title, status, detail_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                if log.id.trim().is_empty() {
                    format!("ing-{}", crate::store::now_ms_for_store())
                } else {
                    log.id.clone()
                },
                log.node_id,
                log.source,
                log.origin_id,
                log.book_title,
                status,
                if log.detail_json.trim().is_empty() {
                    "{}"
                } else {
                    &log.detail_json
                },
                if log.created_at > 0 {
                    log.created_at
                } else {
                    crate::store::now_ms_for_store()
                },
            ],
        )
        .map_err(|e| format!("写 ingest_logs 失败: {e}"))?;
        Ok(())
    }

    pub fn recent_logs(&self, limit: usize) -> Vec<IngestLog> {
        let conn = self.db.conn.lock_or_recover();
        let mut stmt = match conn.prepare(
            "SELECT id, node_id, source, origin_id, book_title, status, detail_json, created_at
             FROM ingest_logs ORDER BY created_at DESC LIMIT ?1",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        stmt.query_map(params![limit as i64], |r| {
            Ok(IngestLog {
                id: r.get(0)?,
                node_id: r.get(1)?,
                source: r.get(2)?,
                origin_id: r.get(3)?,
                book_title: r.get(4)?,
                status: r.get(5)?,
                detail_json: r.get(6)?,
                created_at: r.get(7)?,
            })
        })
        .map(|it| it.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> Db {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "aidulc_prep_ops_test_{}_{n}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        Db::open(path.to_str().unwrap()).unwrap()
    }

    fn node(id: &str, status: &str) -> PrepNode {
        PrepNode {
            node_id: id.into(),
            name: "本机 GPU".into(),
            platform: "windows_gpu".into(),
            host_hint: "192.168.1.9".into(),
            status: status.into(),
            current_job_title: "Because of Winn-Dixie".into(),
            current_stage: "S4".into(),
            progress_pct: 42,
            last_heartbeat_at: 0,
        }
    }

    #[test]
    fn heartbeat_upserts_and_expires_after_60s() {
        let db = temp_db();
        let repo = PrepOpsRepo::new(&db);
        repo.upsert_node(&node("n1", STATUS_BUSY), 1_000).unwrap();
        let fresh = repo.list_nodes(1_000 + 59_000);
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0].status, STATUS_BUSY);
        assert_eq!(fresh[0].progress_pct, 42);

        let stale = repo.list_nodes(1_000 + 61_000);
        assert_eq!(stale[0].status, STATUS_OFFLINE, "61s 无心跳判离线");
        assert_eq!(stale[0].progress_pct, 0, "离线不保留半截进度");

        repo.upsert_node(&node("n1", STATUS_IDLE), 1_000 + 62_000)
            .unwrap();
        let back = repo.list_nodes(1_000 + 62_001);
        assert_eq!(back.len(), 1, "同 node 覆盖而不是新增");
        assert_eq!(back[0].status, STATUS_IDLE);
    }

    #[test]
    fn ingest_logs_keep_newest_first_and_clamp_status() {
        let db = temp_db();
        let repo = PrepOpsRepo::new(&db);
        let mut ok = IngestLog {
            id: "l1".into(),
            node_id: "n1".into(),
            source: SOURCE_PREP_PUSH.into(),
            origin_id: "o1".into(),
            book_title: "Book".into(),
            status: "success".into(),
            detail_json: String::new(),
            created_at: 100,
        };
        repo.record_ingest(&ok).unwrap();
        ok.id = "l2".into();
        ok.status = "failed".into();
        ok.detail_json = "{\"error\":\"bad zip\"}".into();
        ok.created_at = 200;
        repo.record_ingest(&ok).unwrap();
        ok.id = "l3".into();
        ok.status = "weird".into();
        ok.created_at = 300;
        repo.record_ingest(&ok).unwrap();

        let logs = repo.recent_logs(2);
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[0].id, "l3");
        assert_eq!(logs[0].status, "success", "非法状态收敛为 success");
        assert_eq!(logs[1].status, "failed");
        assert_eq!(logs[1].detail_json, "{\"error\":\"bad zip\"}");
    }
}
