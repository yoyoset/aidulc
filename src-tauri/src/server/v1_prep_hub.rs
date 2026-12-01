//! server/v1_prep_hub.rs —— 备料中心 (Prep Hub) HTTP 外壳 (v43, 2026-12-01)
//!
//! 契约: `contracts/api_v2_prep_hub.schema.json` + docs/02 M6 节。
//! - `GET  /api/v1/admin/prep/overview`         节点灯 + 最近入库流水 + 启动入口 (admin)
//! - `POST /api/v1/prep/heartbeat`              制片端每 20s 一次心跳 (ingest key 或 admin)
//! - `GET|POST /api/v1/admin/ingest-keys`       制片密钥列表/签发 (只回元数据, 明文仅一次)
//! - `DELETE /api/v1/admin/ingest-keys/:id`     吊销 (= revoke, 幂等)
//! - `POST /api/v1/admin/articles/quick-import` 随手精读: 短文 → 标准单章 bookpack (admin)
//!
//! 本文件只做鉴权/装配/状态码; 校验与落盘逻辑在 `application/prep_hub_service.rs`
//! (纯函数, 脱离 axum 可测)。心跳/流水两张表仍由 `store/prep_ops_repo.rs` 单写。

use axum::{
    extract::{Path as AxumPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::{json, Value};
use std::sync::Arc;

use super::acl::Scope;
use super::auth::{self, Principal};
use super::v1_admin::{err, require_admin};
use super::ServerState;
use crate::application::prep_hub_service::{
    active_ingest_keys, overview_payload, parse_heartbeat, parse_quick_import, quick_import,
    RECENT_LOG_LIMIT,
};
use crate::store::prep_ops_repo::PrepOpsRepo;
use crate::store::sessions_repo::{SessionsRepo, KIND_INGEST};

fn ok_json(data: Value) -> Response {
    (StatusCode::OK, Json(json!({ "ok": true, "data": data }))).into_response()
}

fn bad_request(msg: &str) -> Response {
    err(StatusCode::BAD_REQUEST, "BAD_REQUEST", msg)
}

/// 心跳是制片端 (无账户的 ingest key) 与管理员都能调的少数写入口。
fn can_report_heartbeat(scope: Scope) -> bool {
    matches!(scope, Scope::Admin | Scope::Push)
}

pub async fn get_overview(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let now = crate::store::now_ms_for_store();
    let repo = PrepOpsRepo::new(&state.db);
    let nodes = repo.list_nodes(now);
    let logs = repo.recent_logs(RECENT_LOG_LIMIT);
    // 未配置 Colab 模板时给空串, 不编造外链 (docs/02 M6)。
    let colab_url = std::env::var("AIDULC_COLAB_URL").unwrap_or_default();
    ok_json(overview_payload(
        &nodes,
        &logs,
        active_ingest_keys(&state.db),
        colab_url.trim(),
    ))
}

pub async fn post_heartbeat(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    if !can_report_heartbeat(p.scope) {
        return err(
            StatusCode::FORBIDDEN,
            "FORBIDDEN",
            "心跳需要制片密钥或管理员账户",
        );
    }
    let node = match parse_heartbeat(&body) {
        Ok(n) => n,
        Err(e) => return bad_request(&e),
    };
    let now = crate::store::now_ms_for_store();
    if let Err(e) = PrepOpsRepo::new(&state.db).upsert_node(&node, now) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e);
    }
    // 广播轻量身份, 管理台据此刷新绿/蓝/灰灯, 不重拉整份概览。
    state.emit(
        "prep-node-changed",
        json!({
            "node_id": node.node_id,
            "status": node.status,
            "progress_pct": node.progress_pct,
            "current_job_title": node.current_job_title,
            "current_stage": node.current_stage,
            "last_heartbeat_at": now,
        }),
    );
    ok_json(json!({ "ack": true, "server_time": now }))
}

pub async fn list_ingest_keys(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    // 只回元数据: 明文只在签发响应出现一次, token_hash 永不外泄。
    let keys: Vec<Value> = SessionsRepo::new(&state.db)
        .list()
        .into_iter()
        .filter(|s| s.kind == KIND_INGEST)
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "created_at": s.created_at,
                "last_used_at": s.last_used_at,
                "revoked": s.revoked_at.is_some(),
                "revoked_at": s.revoked_at,
                "active": s.revoked_at.is_none(),
            })
        })
        .collect();
    ok_json(json!({ "keys": keys }))
}

pub async fn create_ingest_key(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let label = body
        .get("label")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("备料台");
    let token = match auth::issue_ingest_key(&state, label) {
        Ok(t) => t,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e),
    };
    // 用同一个哈希反查到刚建的会话 id (issue_ingest_key 只回明文)。
    let Some(s) = SessionsRepo::new(&state.db).find_active_by_hash(&auth::hash_token(&token))
    else {
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            "密钥已签发但读取记录失败, 请刷新列表 (不要重复签发)",
        );
    };
    (
        StatusCode::CREATED,
        Json(json!({
            "ok": true,
            "data": { "id": s.id, "name": s.name, "token": token },
        })),
    )
        .into_response()
}

pub async fn delete_ingest_key(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let repo = SessionsRepo::new(&state.db);
    match repo.get(&id) {
        // 吊销别人的设备会话不走这个入口 (管理面板另有 /admin/keys)。
        Some(s) if s.kind == KIND_INGEST => {}
        _ => return err(StatusCode::NOT_FOUND, "NOT_FOUND", "制片密钥不存在"),
    }
    // revoke 幂等: 重复吊销保留首次时间。
    if let Err(e) = repo.revoke(&id, crate::store::now_ms_for_store()) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e);
    }
    ok_json(json!({ "revoked": true, "id": id }))
}

pub async fn quick_import_article(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    if let Some(r) = require_admin(&p) {
        return r;
    }
    let req = match parse_quick_import(&body) {
        Ok(r) => r,
        Err(e) => return bad_request(&e),
    };
    let now = crate::store::now_ms_for_store();
    let state_bg = state.clone();
    let req_bg = req.clone();
    let result = tokio::task::spawn_blocking(move || {
        quick_import(&state_bg.db, &state_bg.cfg.out_dir, &req_bg, now)
    })
    .await;
    match result {
        Ok(Ok(data)) => {
            state.emit(
                "library-changed",
                json!({ "id": data["book_id"], "tags": data["tags"], "origin": "quick_import" }),
            );
            ok_json(data)
        }
        Ok(Err(e)) => err(StatusCode::INTERNAL_SERVER_ERROR, "IMPORT_FAILED", &e),
        Err(e) => err(
            StatusCode::INTERNAL_SERVER_ERROR,
            "INTERNAL",
            &format!("导入任务异常: {e}"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn principal(role: &str, scope: Scope, user: Option<&str>) -> Principal {
        Principal {
            token_id: Some("sess-test".into()),
            user_id: user.map(String::from),
            role: role.into(),
            scope,
            label: "测试".into(),
        }
    }

    #[test]
    fn only_admin_can_manage_and_ingest_key_cannot_read_overview() {
        let admin = principal("admin", Scope::Admin, Some("me"));
        let reader = principal("user", Scope::Reader, Some("kid"));
        let ingest = principal("ingest", Scope::Push, None);
        assert!(admin.is_admin());
        // 普通 user 调 overview: handler 第一行 require_admin → 403。
        let resp = require_admin(&reader).expect("非 admin 必被拦");
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
        assert!(require_admin(&ingest).is_some(), "推书密钥同样不能看运维面");
        assert!(require_admin(&admin).is_none());
        // 心跳允许 ingest key (它不代表任何人, 因此不能读个人数据)。
        assert!(can_report_heartbeat(Scope::Push));
        assert!(can_report_heartbeat(Scope::Admin));
        assert!(!can_report_heartbeat(Scope::Reader));
        assert!(ingest.require_user().is_err(), "ingest 读不到个人数据");
    }
}
