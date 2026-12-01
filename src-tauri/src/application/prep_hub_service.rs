//! application/prep_hub_service.rs —— 备料中心 (Prep Hub) 纯逻辑与短文入库 (v43, 2026-12-01)
//!
//! 契约: `contracts/api_v2_prep_hub.schema.json` + docs/02 M6 节。
//! HTTP 外壳在 `server/v1_prep_hub.rs`, 这里放可以脱离 axum 测的部分:
//! 心跳入参校验、概览投影、制片密钥计数、短文 → 标准单章 bookpack 的落盘与登记、
//! 入库流水。短文的文本转换本身在 `article_import_service` (已带单测), 这里只做编排。
//!
//! 存储所有权: 心跳/流水两张表由 `store/prep_ops_repo.rs` 单写, 成品由
//! `library_service::register_book` + `editions_repo` 写, 本文件不直接发任何 SQL。

use serde_json::{json, Value};
use std::path::Path;

use crate::application::article_import_service::{build_bookpack, write_bookpack, ArticleInput};
use crate::store::editions_repo::EditionsRepo;
use crate::store::prep_ops_repo::{
    IngestLog, PrepNode, PrepOpsRepo, SOURCE_WEB_UPLOAD, STATUS_BUSY, STATUS_IDLE,
};
use crate::store::sessions_repo::{SessionsRepo, KIND_INGEST};
use crate::store::Db;

/// 本地启动制片台的 URL 模板。`{server}` 由客户端填本机服务器地址 ——
/// **严禁**在这里拼任何密钥 (docs/02 F4 + CR-03: 明文 key 只出现在创建响应里一次)。
pub const LAUNCH_URI_TEMPLATE: &str = "aidulc-prep://open?server={server}";
/// 心跳上报允许的平台 (与契约 enum 一致)。
pub const PLATFORMS: [&str; 3] = ["windows_gpu", "colab", "cli"];
/// 短文书包总带这个标签, 管理台/读者据此筛"随手精读"。
pub const SHORT_TAG: &str = "短文";
/// 概览里回显的流水条数 (docs/02 M6: 最近 20 条)。
pub const RECENT_LOG_LIMIT: usize = 20;

/// 心跳请求 → `PrepNode` (纯函数: 校验 + trim + 收敛取值范围)。
/// 空 node_id / 空 name / 非法 platform 一律 Err, 不在库里留下半个节点。
pub fn parse_heartbeat(body: &Value) -> Result<PrepNode, String> {
    let text = |key: &str| {
        body.get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let node_id = text("node_id");
    if node_id.is_empty() {
        return Err("node_id 不能为空".into());
    }
    let name = text("name");
    if name.is_empty() {
        return Err("name 不能为空".into());
    }
    let platform = text("platform");
    if !PLATFORMS.contains(&platform.as_str()) {
        return Err(format!(
            "platform 必须是 {} 之一, 收到 \"{platform}\"",
            PLATFORMS.join(" / ")
        ));
    }
    // offline 由读取侧按 60s TTL 算, 客户端只能报 idle/busy —— 允许自报 offline
    // 会让"进程还在但假装下线"变成可伪装状态。
    let status = match text("status").as_str() {
        "" | STATUS_IDLE => STATUS_IDLE,
        STATUS_BUSY => STATUS_BUSY,
        other => return Err(format!("status 只能是 idle / busy, 收到 \"{other}\"")),
    };
    Ok(PrepNode {
        node_id,
        name,
        platform,
        host_hint: text("host_hint"),
        status: status.to_string(),
        current_job_title: text("current_job_title"),
        current_stage: text("current_stage"),
        progress_pct: body
            .get("progress_pct")
            .and_then(|v| v.as_i64())
            .unwrap_or(0)
            .clamp(0, 100),
        last_heartbeat_at: 0,
    })
}

/// 概览响应体 (纯函数, 便于断言"离线判定经序列化后仍是 offline")。
pub fn overview_payload(
    nodes: &[PrepNode],
    logs: &[IngestLog],
    active_ingest_keys: usize,
    colab_url: &str,
) -> Value {
    let nodes: Vec<Value> = nodes
        .iter()
        .map(|n| serde_json::to_value(n).unwrap_or(Value::Null))
        .collect();
    json!({
        "nodes": nodes,
        "recent_logs": logs,
        "launch_uri_template": LAUNCH_URI_TEMPLATE,
        "colab_url": colab_url,
        "active_ingest_keys_count": active_ingest_keys,
    })
}

/// 当前有效的制片密钥数 (revoked_at 为空且 kind=ingest)。
pub fn active_ingest_keys(db: &Db) -> usize {
    SessionsRepo::new(db)
        .list()
        .iter()
        .filter(|s| s.kind == KIND_INGEST && s.revoked_at.is_none())
        .count()
}

/// 记录一条入库流水。推书 (v1_books)、网页上传与短文导入共用这一处, 成败都要记 ——
/// "后台失败但用户以为成功"是最要先排除的状态 (全局原则 §5)。
pub(crate) fn log_ingest(
    db: &Db,
    source: &str,
    origin_id: &str,
    title: &str,
    ok: bool,
    detail: Value,
) {
    let log = IngestLog {
        id: String::new(), // repo 负责生成 ing-<ms>
        node_id: String::new(),
        source: source.to_string(),
        origin_id: origin_id.to_string(),
        book_title: title.to_string(),
        status: if ok {
            "success".into()
        } else {
            "failed".into()
        },
        detail_json: detail.to_string(),
        created_at: 0,
    };
    if let Err(e) = PrepOpsRepo::new(db).record_ingest(&log) {
        // 流水写不进去不影响本次入库结果, 但必须留在进程日志里, 否则排障断链。
        eprintln!("[ingest] 写入库流水失败 ({source} {origin_id}): {e}");
    }
}

/// 整包入库 (推书 / 网页上传) 的成功流水: 书名从 editions 取, 免得两个 handler 各拼一遍。
///
/// 只有 `server` feature 会调用它 (桌面端没有 HTTP 入库路径); 桌面构建里标 dead_code 是
/// 噪音而不是缺陷, 所以按 feature 收窄。
#[cfg_attr(not(feature = "server"), allow(dead_code))]
pub(crate) fn log_pack_success(
    db: &Db,
    source: &str,
    origin_id: &str,
    edition_id: &str,
    detail: Value,
) {
    let title = EditionsRepo::new(db)
        .get(edition_id)
        .map(|e| e.title)
        .unwrap_or_default();
    log_ingest(db, source, origin_id, &title, true, detail);
}

/// 随手精读请求 (服务端不信任任何未声明的字段)。
#[derive(Debug, Clone)]
pub struct QuickImportRequest {
    pub title: String,
    pub raw_text: String,
    pub source_language: String,
    pub target_language: String,
    pub tags: Vec<String>,
}

pub fn parse_quick_import(body: &Value) -> Result<QuickImportRequest, String> {
    let title = body
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() {
        return Err("title 不能为空".into());
    }
    let raw_text = body
        .get("raw_text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if raw_text.trim().is_empty() {
        return Err("raw_text 不能为空".into());
    }
    let text = |key: &str, fallback: &str| {
        body.get(key)
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback)
            .to_string()
    };
    let mut tags: Vec<String> = body
        .get("tags")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|t| t.as_str())
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if !tags.iter().any(|t| t == SHORT_TAG) {
        tags.push(SHORT_TAG.into());
    }
    tags.dedup();
    // `auto_translate` 目前**只接受不实现**: 服务端没有 AI 全文翻译链路
    // (在线 AI 只做单点查词/单句精析), 硬编译文等于伪造内容, 因此译文留空,
    // 由客户端按需单句请求。字段保留是为了将来接上线时不用改契约。
    Ok(QuickImportRequest {
        title,
        raw_text,
        source_language: text("source_language", "en"),
        target_language: text("target_language", "zh-CN"),
        tags,
    })
}

/// 短文入库 (阻塞 IO; 调用方放在 spawn_blocking 里)。
/// 返回给客户端的 data; 同时无论成败都写一条 ingest_logs。
pub fn quick_import(
    db: &Db,
    out_dir: &Path,
    req: &QuickImportRequest,
    now: i64,
) -> Result<Value, String> {
    // 冲突由 quick_import_register 的 `-2/-3` 自增解决 (editions.origin_id 有唯一索引,
    // 同一毫秒两次导入必须错开), 这里只给一个种子, 不额外引入随机源。
    let seed = format!("short-{now}");
    let result = quick_import_register(db, out_dir, req, &seed, now);
    match &result {
        Ok(v) => log_ingest(
            db,
            SOURCE_WEB_UPLOAD,
            v["origin_id"].as_str().unwrap_or(&seed),
            &req.title,
            true,
            json!({
                "channel": "quick_import",
                "edition_id": v["book_id"],
                "sentence_count": v["sentence_count"],
            }),
        ),
        Err(e) => log_ingest(
            db,
            SOURCE_WEB_UPLOAD,
            &seed,
            &req.title,
            false,
            json!({ "channel": "quick_import", "error": e }),
        ),
    }
    result
}

/// 生成书包 → 登记 editions。失败时清掉半成品目录, 不留垃圾。
/// `origin_id` 与 `edition_id` 取同一个值 (同一次导入的稳定标识), 冲突时加 `-2/-3` 后缀。
fn quick_import_register(
    db: &Db,
    out_dir: &Path,
    req: &QuickImportRequest,
    seed: &str,
    now: i64,
) -> Result<Value, String> {
    let repo = EditionsRepo::new(db);
    let mut edition_id = seed.to_string();
    let mut n = 1;
    while repo.get(&edition_id).is_some()
        || repo.find_by_origin(&edition_id).is_some()
        || out_dir.join(&edition_id).exists()
    {
        n += 1;
        edition_id = format!("{seed}-{n}");
    }
    let origin_id = edition_id.clone();
    let pack_dir = out_dir.join(&edition_id);
    let input = ArticleInput {
        title: &req.title,
        raw_text: &req.raw_text,
        source_language: &req.source_language,
        target_language: &req.target_language,
        tags: req.tags.clone(),
        translations: Vec::new(),
    };
    let bookpack = build_bookpack(&input, now)?;
    let sentence_count = bookpack
        .pointer("/chapters/0/sentences")
        .and_then(|v| v.as_array())
        .map(|a| a.len() as i64)
        .unwrap_or(0);
    if let Err(e) = write_bookpack(&pack_dir, &bookpack) {
        let _ = std::fs::remove_dir_all(&pack_dir);
        return Err(e);
    }
    // write_bookpack 会建一个空 audio/。留着它 catalog 会判 aac_status=pending
    // (客户端永远显示"朗读准备中"); 短文本来就没有预合成音频, 删掉空目录后
    // 按 catalog_service 的契约是 not_applicable, 由浏览器 TTS 兜底。
    let _ = std::fs::remove_dir(pack_dir.join("audio"));

    let registered = crate::application::library_service::register_book(
        db,
        edition_id.clone(),
        &pack_dir.to_string_lossy(),
        String::new(),
        edition_id.clone(),
        "shortread".into(),
        req.source_language.clone(),
        req.target_language.clone(),
        None,
        None,
        None,
    );
    if registered.is_none() {
        let _ = std::fs::remove_dir_all(&pack_dir);
        return Err("登记短文失败 (bookpack.json 缺少必要字段)".into());
    }
    // register_book 不带 v41 新字段 (origin/标签/体积) 与 v42 物化元数据;
    // 短文是确定性生成, 句数与时长当场就知道, 顺手写死省掉首次列表的整包解析。
    let Some(mut e) = repo.get(&edition_id) else {
        let _ = std::fs::remove_dir_all(&pack_dir);
        return Err("登记短文后读不到成品记录".into());
    };
    e.origin_id = Some(origin_id.to_string());
    e.tags = req.tags.clone();
    e.pack_size_bytes = crate::application::catalog_service::dir_size(&pack_dir);
    e.sentence_count = Some(sentence_count);
    e.audio_seconds = Some(0);
    e.meta_updated_at = Some(now);
    e.updated_at = now;
    if let Err(err) = repo.upsert(&e) {
        let _ = std::fs::remove_dir_all(&pack_dir);
        return Err(err);
    }
    Ok(json!({
        "book_id": e.id,
        "origin_id": origin_id,
        "sentence_count": sentence_count,
        "tags": e.tags,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::prep_ops_repo::SOURCE_PREP_PUSH;

    fn temp_db(name: &str) -> Db {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "aidulc_prep_svc_{name}_{}_{n}.db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        Db::open(path.to_str().unwrap()).unwrap()
    }

    fn temp_out_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aidulc_prep_svc_out_{name}_{}_{}",
            std::process::id(),
            crate::store::now_ms_for_store()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn node_offline_after_61s_survives_overview_serialization() {
        let db = temp_db("offline");
        let repo = PrepOpsRepo::new(&db);
        let node = parse_heartbeat(&json!({
            "node_id": "gpu-1", "name": "本机 GPU", "platform": "windows_gpu",
            "status": "busy", "current_job_title": "Winn-Dixie", "progress_pct": 42,
        }))
        .unwrap();
        repo.upsert_node(&node, 1_000).unwrap();

        let fresh = overview_payload(&repo.list_nodes(1_000 + 59_000), &[], 0, "");
        assert_eq!(fresh["nodes"][0]["status"], "busy");

        // 61s 无心跳: 读取时实时算 offline, 概览 JSON 里也必须是 offline。
        let stale = overview_payload(&repo.list_nodes(1_000 + 61_000), &[], 0, "");
        assert_eq!(stale["nodes"][0]["status"], "offline");
        assert_eq!(stale["nodes"][0]["progress_pct"], 0, "离线不保留半截进度");
        assert_eq!(stale["nodes"][0]["platform"], "windows_gpu");
        assert_eq!(stale["launch_uri_template"], LAUNCH_URI_TEMPLATE);
        assert!(
            !stale["launch_uri_template"]
                .as_str()
                .unwrap()
                .contains("token"),
            "启动模板不得携带任何密钥"
        );
    }

    #[test]
    fn illegal_platform_and_missing_fields_are_rejected() {
        let bad_platform = parse_heartbeat(&json!({
            "node_id": "n1", "name": "笔记本", "platform": "k8s_cluster"
        }))
        .expect_err("非法 platform 必须拒绝");
        assert!(bad_platform.contains("platform"), "{bad_platform}");

        assert!(parse_heartbeat(&json!({
            "node_id": "  ", "name": "笔记本", "platform": "cli"
        }))
        .is_err());
        assert!(parse_heartbeat(&json!({
            "node_id": "n1", "name": "", "platform": "cli"
        }))
        .is_err());
        let ok = parse_heartbeat(&json!({
            "node_id": " n1 ", "name": "服务器", "platform": "colab", "progress_pct": 300
        }))
        .unwrap();
        assert_eq!(ok.node_id, "n1", "id 要 trim");
        assert_eq!(ok.progress_pct, 100, "进度收敛到 0..100");
        assert_eq!(ok.status, STATUS_IDLE, "缺省 idle");
    }

    #[test]
    fn quick_import_registers_short_article_edition() {
        let db = temp_db("quick");
        let out = temp_out_dir("quick");
        let req = parse_quick_import(&json!({
            "title": "A Quiet Morning",
            "raw_text": "The sun rose over the hills. Birds began to sing!\n\nA new day had come.",
            "source_language": "en",
            "target_language": "zh-CN",
            "auto_translate": true
        }))
        .unwrap();
        let now = crate::store::now_ms_for_store();
        let data = quick_import(&db, &out, &req, now).expect("短文应导入成功");

        let book_id = data["book_id"].as_str().unwrap();
        let origin_id = data["origin_id"].as_str().unwrap();
        assert_eq!(data["sentence_count"], 3, "分句结果应写回响应");
        let tags: Vec<&str> = data["tags"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t.as_str())
            .collect();
        assert!(tags.contains(&SHORT_TAG), "tags 必须含短文: {tags:?}");

        let repo = EditionsRepo::new(&db);
        let ed = repo.get(book_id).expect("editions 应有记录");
        assert_eq!(ed.tags, vec![SHORT_TAG.to_string()]);
        assert_eq!(ed.origin_id.as_deref(), Some(origin_id));
        assert!(ed.sentence_count.unwrap_or(0) >= 3, "句数应物化到记录里");
        assert_eq!(ed.audio_seconds, Some(0), "短文没有预合成音频");
        assert_eq!(ed.chapter_count, 1);
        assert_eq!(ed.profile_id, "shortread");
        // 书包真的落在 out_dir/<edition_id> 下, 且没有留下空 audio/ (见 aac_status 注释)。
        let pack = out.join(book_id);
        assert!(pack.join("bookpack.json").is_file());
        assert!(!pack.join("audio").exists());

        // 成败都记流水: 这次是成功, source=web_upload。
        let logs = PrepOpsRepo::new(&db).recent_logs(5);
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].status, "success");
        assert_eq!(logs[0].source, SOURCE_WEB_UPLOAD);
        assert_eq!(logs[0].origin_id, origin_id);
        assert_eq!(logs[0].book_title, "A Quiet Morning");

        // 空正文走同一入口必须失败且不建 editions 记录。
        let empty = parse_quick_import(&json!({ "title": "x", "raw_text": "  \n " }))
            .expect_err("空正文应在入参校验就被拒");
        assert!(empty.contains("raw_text"));
        // 同一毫秒的第二次导入要错开 id, 不能覆盖上一本。
        let again = quick_import(&db, &out, &req, now).unwrap();
        assert_ne!(again["book_id"], data["book_id"], "id 冲突要自增错开");
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn failed_import_still_writes_ingest_log() {
        let db = temp_db("fail_log");
        let out = temp_out_dir("fail_log");
        // title 合法但正文只有空白 —— parse_quick_import 会拦, 这里绕过它直接构造,
        // 模拟"落库前最后一刻失败"的路径 (流水必须留下失败原因)。
        let req = QuickImportRequest {
            title: "空文章".into(),
            raw_text: "  ".into(),
            source_language: "en".into(),
            target_language: "zh-CN".into(),
            tags: vec![SHORT_TAG.into()],
        };
        let now = crate::store::now_ms_for_store();
        assert!(quick_import(&db, &out, &req, now).is_err());
        let logs = PrepOpsRepo::new(&db).recent_logs(5);
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].status, "failed");
        assert!(
            logs[0].detail_json.contains("error"),
            "失败要带原因: {}",
            logs[0].detail_json
        );
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn log_ingest_helper_is_used_by_push_path_shape() {
        // 推书 handler 走的是同一个 IngestLog 形状 (source=prep_push), 这里锁字段口径。
        let db = temp_db("push_log");
        log_ingest(
            &db,
            SOURCE_PREP_PUSH,
            "origin-1",
            "Book",
            false,
            json!({ "error": "bad zip" }),
        );
        let logs = PrepOpsRepo::new(&db).recent_logs(1);
        assert_eq!(logs[0].source, SOURCE_PREP_PUSH);
        assert_eq!(logs[0].status, "failed");
        assert!(logs[0].detail_json.contains("bad zip"));
        assert_eq!(logs[0].origin_id, "origin-1");
    }

    #[test]
    fn active_ingest_keys_counts_only_live_ingest_sessions() {
        use crate::store::sessions_repo::{Session, KIND_DEVICE};
        let db = temp_db("keys");
        let repo = SessionsRepo::new(&db);
        let mk = |id: &str, kind: &str, revoked: Option<i64>| Session {
            id: id.into(),
            user_id: (kind == KIND_DEVICE).then(|| "me".to_string()),
            kind: kind.into(),
            name: id.into(),
            scope: "push".into(),
            token_hash: format!("h-{id}"),
            created_at: 1,
            last_used_at: None,
            revoked_at: revoked,
        };
        repo.create(&mk("ing-1", KIND_INGEST, None)).unwrap();
        repo.create(&mk("ing-2", KIND_INGEST, Some(9))).unwrap();
        repo.create(&mk("dev-1", KIND_DEVICE, None)).unwrap();
        assert_eq!(active_ingest_keys(&db), 1, "吊销的与设备会话都不算");
    }
}
