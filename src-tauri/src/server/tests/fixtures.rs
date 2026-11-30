//! server/tests/fixtures.rs —— 集成测试共用的小夹具 (2.0)

use super::*;

/// 用户名 + 口令登录, 返回 (Cookie, Bearer Token)。放 fixtures 供多个测试文件共用。
pub(super) async fn login_password(
    app: Router,
    username: &str,
    password: &str,
) -> (String, String) {
    let (st, body, headers) = call(
        app,
        Method::POST,
        "/api/v1/auth/login",
        json!({ "username": username, "password": password }),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "登录失败: {body}");
    let token = body["data"]["token"].as_str().unwrap().to_string();
    (cookie_from(&headers), token)
}

pub(super) fn insert_edition(state: &Arc<ServerState>, id: &str, pack: &std::path::Path) {
    let now = crate::store::now_ms_for_store();
    crate::store::editions_repo::EditionsRepo::new(&state.db)
        .upsert(&crate::store::editions_repo::Edition {
            id: id.into(),
            // source/profile/语种组合有唯一索引: 用 id 派生 source_id, 让同一测试里
            // 能插多本互不冲突的成品。
            source_id: format!("src-{id}"),
            title: format!("测试书 {id}"),
            pack_dir: pack.to_string_lossy().to_string(),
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
            created_at: now,
            updated_at: now,
            origin_id: None,
            content_sha256: None,
            tags: Vec::new(),
            author: String::new(),
            pack_size_bytes: 0,
            cover_file: None,
            sentence_count: None,
            audio_seconds: None,
            aac_status: None,
            meta_updated_at: None,
        })
        .unwrap();
}
