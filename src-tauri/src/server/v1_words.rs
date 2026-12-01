//! server/v1_words.rs —— 纯词库 API (`/api/v1/words*`, `/api/v1/word-events`,
//! `/api/v1/word-stats/overview`)。
//!
//! 契约: docs/02_MODULES_IO_AND_API_V2_1.md M3 节。排序公式与筛选在
//! `application::word_library_service`, 这里只做 HTTP 外壳、参数校验与错误码映射。
//!
//! 三条铁律:
//! - 身份只从会话取 (`p.require_user()`), 请求体里的 userId 一律不看;
//! - 单批事件 > 200 条返回 413 (客户端应分片);
//! - 删词写墓碑 (`sync_tombstones`), 否则离线设备会把旧词推回来。

use axum::{
    extract::{Path as AxumPath, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Extension, Json,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

use super::auth::Principal;
use super::v1_admin::err;
use super::ServerState;
use crate::application::word_library_service as words;
use crate::application::word_stats_service::{self, Range};
use crate::domain::vocab::VOCAB_PROFILE_ID;
use crate::store::sync_tombstones_repo::{SyncTombstonesRepo, ENTITY_VOCAB};
use crate::store::vocab_repo::normalize_lang;
use crate::store::word_events_repo::{canonical_lemma, WordEvent, WordEventsRepo, EVENT_TYPES};
use crate::store::Db;

const MAX_EVENTS_PER_BATCH: usize = 200;

fn user_of(p: &Principal) -> Result<&str, Response> {
    p.require_user()
        .map_err(|e| err(StatusCode::FORBIDDEN, "FORBIDDEN", &e))
}

/// 个人接口统一入口: 拿不到账户身份就 403, 绝不静默落到 "me"。
macro_rules! current_user {
    ($p:expr) => {
        match user_of(&$p) {
            Ok(u) => u,
            Err(resp) => return resp,
        }
    };
}

fn q_i64(q: &HashMap<String, String>, key: &str, default: i64) -> i64 {
    q.get(key)
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(default)
        .max(0)
}

fn q_usize(q: &HashMap<String, String>, key: &str, default: usize) -> usize {
    q.get(key)
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(default)
}

fn today_day(db: &Db, now: i64) -> i64 {
    words::local_day(db, now)
}

/// `GET /api/v1/words`
pub async fn list_words(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let user = current_user!(p);
    let now = crate::store::now_ms_for_store();
    let query = words::WordQuery {
        lang: q
            .get("lang")
            .map(|s| normalize_lang(s))
            .unwrap_or_else(|| default_lang(&state, user)),
        sort: q
            .get("sort")
            .cloned()
            .unwrap_or_else(|| words::SORT_READING_PRIORITY.to_string()),
        filter: q
            .get("filter")
            .cloned()
            .unwrap_or_else(|| words::FILTER_ALL.to_string()),
        book_key: q.get("book_key").cloned().unwrap_or_default(),
        day: q_i64(&q, "day", 0),
        q: q.get("q").cloned().unwrap_or_default(),
        offset: q_usize(&q, "offset", 0),
        limit: q_usize(&q, "limit", 50),
    };
    let list = words::list_words(&state.db, user, &query, now);
    let items: Vec<Value> = list.items.iter().map(|i| i.to_json()).collect();
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "data": {
            "current_book_key": list.current_book_key,
            "current_book_title": list.current_book_title,
            "total": list.total,
            "items": items,
        } })),
    )
        .into_response()
}

fn default_lang(state: &ServerState, user_id: &str) -> String {
    crate::store::users_repo::UsersRepo::new(&state.db)
        .get(user_id)
        .and_then(|u| u.languages.first().cloned())
        .map(|l| normalize_lang(&l))
        .unwrap_or_else(|| "en".to_string())
}

/// `POST /api/v1/words`
pub async fn add_word(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    let user = current_user!(p);
    let now = crate::store::now_ms_for_store();
    let mut body = body;
    if body.get("lang").is_none() {
        body["lang"] = json!(default_lang(&state, user));
    }
    match words::add_word(&state.db, user, &body, now) {
        Ok((word, created)) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "data": { "word": word.to_json(), "created": created } })),
        )
            .into_response(),
        Err(e) if e.contains("不能为空") => err(StatusCode::BAD_REQUEST, "BAD_REQUEST", &e),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e),
    }
}

/// `PATCH /api/v1/words/:lang/:lemma`
pub async fn patch_word(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath((lang, lemma)): AxumPath<(String, String)>,
    Json(body): Json<Value>,
) -> Response {
    let user = current_user!(p);
    let now = crate::store::now_ms_for_store();
    match words::update_word(&state.db, user, &lang, &lemma, &body, now) {
        Ok(word) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "data": { "word": word.to_json() } })),
        )
            .into_response(),
        Err(e) if e.contains("不存在") => err(StatusCode::NOT_FOUND, "NOT_FOUND", &e),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e),
    }
}

/// `DELETE /api/v1/words/:lang/:lemma` —— 删词 + 墓碑 (离线设备不得复活)。
pub async fn delete_word(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath((lang, lemma)): AxumPath<(String, String)>,
) -> Response {
    let user = current_user!(p);
    let lang = normalize_lang(&lang);
    let lemma = lemma.trim().to_lowercase();
    let now = crate::store::now_ms_for_store();
    let repo = crate::store::vocab_repo::VocabRepo::new(&state.db).in_lang(&lang);
    if repo.get(user, VOCAB_PROFILE_ID, &lemma).is_none() {
        return err(StatusCode::NOT_FOUND, "NOT_FOUND", "词条不存在");
    }
    if let Err(e) = repo.remove(user, VOCAB_PROFILE_ID, &lemma) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e);
    }
    let key = format!("{lang}:{lemma}");
    if let Err(e) = SyncTombstonesRepo::new(&state.db).record(user, ENTITY_VOCAB, &key, now) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL", &e);
    }
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "data": { "deleted": true, "tombstone_at": now } })),
    )
        .into_response()
}

/// `GET /api/v1/words/:lang/:lemma/occurrences` (熟词僻义: 最近 5 处不同原句)
pub async fn occurrences(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    AxumPath((lang, lemma)): AxumPath<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let user = current_user!(p);
    let limit = q_usize(&q, "limit", 5).clamp(1, 20);
    let lang = normalize_lang(&lang);
    let lemma = canonical_lemma(&lemma, &lemma);
    let events = WordEventsRepo::new(&state.db).list_occurrences(user, &lang, &lemma, limit);
    let titles: HashMap<String, String> = crate::store::editions_repo::EditionsRepo::new(&state.db)
        .list()
        .into_iter()
        .map(|e| (e.id, e.title))
        .collect();
    let rows: Vec<Value> = events
        .iter()
        .map(|e| {
            json!({
                "event_id": e.event_id,
                "surface_form": e.surface_form,
                "context_sentence": e.context_sentence,
                "book_key": e.book_key,
                "book_title": titles.get(&e.book_key).cloned().unwrap_or_default(),
                "chapter": e.chapter,
                "day": e.day,
                "created_at": e.created_at,
            })
        })
        .collect();
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "data": { "lemma": lemma, "occurrences": rows } })),
    )
        .into_response()
}

/// `POST /api/v1/word-events` —— 幂等记账 + 3 次晋升提示。
pub async fn post_events(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Value>,
) -> Response {
    let user = current_user!(p);
    let events = body
        .get("events")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if events.len() > MAX_EVENTS_PER_BATCH {
        return err(
            StatusCode::PAYLOAD_TOO_LARGE,
            "PAYLOAD_TOO_LARGE",
            "单批事件最多 200 条, 请分片上传",
        );
    }
    let now = crate::store::now_ms_for_store();
    let today = today_day(&state.db, now);
    let repo = WordEventsRepo::new(&state.db);
    let mut results = Vec::with_capacity(events.len());
    let mut touched: Vec<(String, String)> = Vec::new();
    for (i, raw) in events.iter().enumerate() {
        let event_id = raw
            .get("event_id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let lang = normalize_lang(raw.get("lang").and_then(|v| v.as_str()).unwrap_or("en"));
        let raw_lemma = raw
            .get("lemma")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let surface = raw
            .get("surface_form")
            .and_then(|v| v.as_str())
            .unwrap_or(raw_lemma);
        let lemma = canonical_lemma(raw_lemma, surface);
        let event_type = raw
            .get("event_type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if event_id.is_empty() || lemma.is_empty() || !EVENT_TYPES.contains(&event_type) {
            results.push(json!({
                "event_id": if event_id.is_empty() { format!("bad:{i}") } else { event_id },
                "status": "rejected",
                "code": "BAD_ITEM",
            }));
            continue;
        }
        let ev = WordEvent {
            event_id: event_id.clone(),
            lang: lang.clone(),
            lemma: lemma.clone(),
            event_type: event_type.to_string(),
            surface_form: surface.to_string(),
            context_sentence: raw
                .get("context_sentence")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            book_key: raw
                .get("book_key")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            chapter: raw.get("chapter").and_then(|v| v.as_i64()).unwrap_or(-1),
            day: raw.get("day").and_then(|v| v.as_i64()).unwrap_or(today),
            created_at: raw
                .get("created_at")
                .and_then(|v| v.as_i64())
                .unwrap_or(now),
            user_id: String::new(),
        };
        match repo.insert_ignore(user, &ev) {
            Ok(true) => {
                touched.push((lang, lemma));
                results.push(json!({ "event_id": event_id, "status": "accepted" }));
            }
            Ok(false) => results.push(json!({ "event_id": event_id, "status": "duplicate" })),
            Err(e) => results.push(json!({
                "event_id": event_id, "status": "rejected", "code": "BAD_ITEM", "message": e,
            })),
        }
    }
    // 汇总列重算 (自愈): 事件表是事实源, 计数不靠 +1 累加就不会漂移。
    touched.sort();
    touched.dedup();
    let mut nudge = Vec::new();
    for (lang, lemma) in &touched {
        let vocab = crate::store::vocab_repo::VocabRepo::new(&state.db).in_lang(lang);
        if vocab.get(user, VOCAB_PROFILE_ID, lemma).is_some() {
            let _ = vocab.recount_counters(user, VOCAB_PROFILE_ID, lemma);
        } else {
            let recent =
                repo.count_type_since(user, lang, lemma, "lookup", now - words::NUDGE_WINDOW_MS);
            if recent >= words::NUDGE_THRESHOLD {
                nudge.push(json!({ "lemma": lemma, "lang": lang, "recent_clicks_14d": recent }));
            }
        }
    }
    (
        StatusCode::OK,
        Json(json!({ "ok": true, "data": { "results": results, "nudge_promote": nudge } })),
    )
        .into_response()
}

/// `GET /api/v1/word-stats/overview`
pub async fn stats_overview(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let user = current_user!(p);
    let lang = q
        .get("lang")
        .map(|s| normalize_lang(s))
        .unwrap_or_else(|| default_lang(&state, user));
    let range = Range::parse(q.get("range").map(String::as_str).unwrap_or("30d"));
    let now = crate::store::now_ms_for_store();
    let data = word_stats_service::overview(&state.db, user, &lang, range, now);
    (StatusCode::OK, Json(json!({ "ok": true, "data": data }))).into_response()
}

/// `GET /api/v1/words/export.csv` —— Anki 兼容列。
pub async fn export_csv(
    State(state): State<Arc<ServerState>>,
    Extension(p): Extension<Principal>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let user = current_user!(p);
    let lang = q
        .get("lang")
        .map(|s| normalize_lang(s))
        .unwrap_or_else(|| default_lang(&state, user));
    let now = crate::store::now_ms_for_store();
    let (items, _, _) = words::all_items(&state.db, user, &lang, "", now);
    let mut out =
        String::from("lemma,phonetic,brief_def,example_sentence,book_title,click_count\n");
    for it in items {
        out.push_str(&csv_row(&[
            &it.lemma,
            &it.phonetic,
            &it.brief_def,
            &it.example_sentence,
            &it.source_book_title,
            &it.click_count.to_string(),
        ]));
    }
    (
        StatusCode::OK,
        [
            ("content-type", "text/csv; charset=utf-8"),
            ("content-disposition", "attachment; filename=\"words.csv\""),
        ],
        out,
    )
        .into_response()
}

fn csv_row(cells: &[&str]) -> String {
    let esc = |s: &str| -> String {
        if s.contains(',') || s.contains('"') || s.contains('\n') {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s.to_string()
        }
    };
    let line: Vec<String> = cells.iter().map(|c| esc(c)).collect();
    format!("{}\n", line.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_escapes_commas_quotes_and_newlines() {
        assert_eq!(csv_row(&["a", "b,c"]), "a,\"b,c\"\n");
        assert_eq!(csv_row(&["say \"hi\""]), "\"say \"\"hi\"\"\"\n");
        assert_eq!(csv_row(&["line\nbreak"]), "\"line\nbreak\"\n");
    }
}
