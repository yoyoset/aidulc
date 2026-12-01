//! v40 ~ v43 迁移 (原样搬迁，严禁改动 SQL 语义)

use super::{add_column, dir_size_bytes, table_exists};
use rusqlite::{params, Connection};

pub(super) fn run(conn: &Connection, version: i64) -> Result<(), String> {
    // v40 (Rev.2 §3.5, 2026-11-29): 幂等推书 —— 备料台本机 edition_id 作为 origin_id,
    // 整包 sha256 用于"内容没变就零写入"。origin_id 唯一 (同一本备料书只能对应一个
    // 服务端 edition, 否则重推会产生副本、进度挂在旧副本上)。
    if version < 40 {
        // 迁移测试会把 schema_migrations 回退到旧版本再重跑, 所以列/索引必须幂等:
        // SQLite 没有 "ADD COLUMN IF NOT EXISTS", 先 PRAGMA 查一遍。
        let mut has_origin = false;
        let mut has_sha = false;
        if let Ok(mut stmt) = conn.prepare("PRAGMA table_info(editions)") {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(1)) {
                for name in rows.flatten() {
                    if name == "origin_id" {
                        has_origin = true;
                    }
                    if name == "content_sha256" {
                        has_sha = true;
                    }
                }
            }
        }
        if !has_origin {
            conn.execute("ALTER TABLE editions ADD COLUMN origin_id TEXT", [])
                .map_err(|e| format!("迁移 v40 加 origin_id 失败: {e}"))?;
        }
        if !has_sha {
            conn.execute("ALTER TABLE editions ADD COLUMN content_sha256 TEXT", [])
                .map_err(|e| format!("迁移 v40 加 content_sha256 失败: {e}"))?;
        }
        conn.execute_batch(
                "CREATE UNIQUE INDEX IF NOT EXISTS idx_editions_origin
                    ON editions (origin_id) WHERE origin_id IS NOT NULL;
                 INSERT INTO schema_migrations (version, applied_at) VALUES (40, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v40 失败: {e}"))?;
    }
    // v41 (Aidulc 2.0 分体架构, 2026-11-29): 账户化 / 多语种 / 多端同步支撑。
    // 具体 DDL 在 migrate_v41 里 (顺序仍是本函数的一部分, 只是在末尾调用一次)。
    if version < 41 {
        migrate_v41(&conn)?;
    }
    // v42 (P2-2b, 2026-12-01): catalog 元数据物化。列表不再为每本书读整本
    // bookpack.json (N+1); 缺列时由 catalog 首次访问回填 (幂等)。
    if version < 42 {
        migrate_v42_catalog_meta(&conn)?;
    }
    // v43 (Aidulc 2.1, 2026-12-01): 纯词库点击排序 (vocab 汇总列 + word_events 账本)
    // 与备料中心 (prep_nodes / ingest_logs)。纯加法, 对 v42 零破坏。
    if version < 43 {
        migrate_v43(&conn)?;
    }
    Ok(())
}

/// v41 (2.0 分体架构, 2026-11-29): 真实账户 / 多语种隔离 / 多端无损同步支撑。
///
/// 为什么单独拆一个函数: migrate() 是"顺序即文档"的单一函数, v41 这一步本身有
/// 20+ 条 DDL/DML, 直接内联会让那段更难读。拆出来不改变顺序 (只在末尾调用一次)。
fn migrate_v41(conn: &Connection) -> Result<(), String> {
    migrate_v41_accounts(conn)?;
    migrate_v41_sync(conn)
}

/// v41 第一部分: 账户 / 书包元数据 / 语料笔记字段。
fn migrate_v41_accounts(conn: &Connection) -> Result<(), String> {
    // ---- 1. users: 真实账户 (身份 "谁" 不变, id 保持稳定, 历史数据零搬移) ----
    for (name, decl) in [
        ("username", "TEXT NOT NULL DEFAULT ''"),
        ("password_hash", "TEXT NOT NULL DEFAULT ''"),
        ("role", "TEXT NOT NULL DEFAULT 'user'"),
        ("languages", "TEXT NOT NULL DEFAULT '[\"en\"]'"),
        ("target_lang", "TEXT NOT NULL DEFAULT 'zh-CN'"),
        ("allowed_tags", "TEXT NOT NULL DEFAULT '[]'"),
        ("pin_less", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        add_column(conn, "users", name, decl)?;
    }
    // 存量 'me' 原地成为首个管理员; 其余历史成员给一个稳定、必不重复的登录名。
    conn.execute(
        "UPDATE users SET username='admin', role='admin'
         WHERE id='me' AND (username IS NULL OR username='')",
        [],
    )
    .map_err(|e| format!("迁移 v41 管理员账户失败: {e}"))?;
    conn.execute(
        "UPDATE users SET username = 'user-' || id WHERE username IS NULL OR username=''",
        [],
    )
    .map_err(|e| format!("迁移 v41 回填用户名失败: {e}"))?;
    conn.execute_batch(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_users_username
            ON users (username COLLATE NOCASE);",
    )
    .map_err(|e| format!("迁移 v41 用户名唯一索引失败: {e}"))?;

    // ---- 2. editions: 分类标签 / 作者 / 书包体积 ----
    add_column(conn, "editions", "tags", "TEXT NOT NULL DEFAULT '[]'")?;
    add_column(conn, "editions", "author", "TEXT NOT NULL DEFAULT ''")?;
    add_column(
        conn,
        "editions",
        "pack_size_bytes",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    // 存量书包补一次体积 (客户端点"离线下载"前要预知大小); 只算一次, 已有值不覆盖。
    {
        let mut stmt = conn
            .prepare(
                "SELECT id, pack_dir FROM editions WHERE pack_size_bytes = 0 AND pack_dir <> ''",
            )
            .map_err(|e| format!("迁移 v41 读 editions 失败: {e}"))?;
        let rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| format!("迁移 v41 读 editions 失败: {e}"))?
            .filter_map(|r| r.ok())
            .collect();
        drop(stmt);
        for (id, pack_dir) in rows {
            let size = dir_size_bytes(std::path::Path::new(&pack_dir)) as i64;
            if size > 0 {
                let _ = conn.execute(
                    "UPDATE editions SET pack_size_bytes = ?1 WHERE id = ?2",
                    params![size, id],
                );
            }
        }
    }

    // ---- 3. highlights: 跨书精读语料笔记 ----
    for (name, decl) in [
        ("lang", "TEXT NOT NULL DEFAULT 'en'"),
        ("category", "TEXT NOT NULL DEFAULT 'note'"),
        ("context_sentence", "TEXT NOT NULL DEFAULT ''"),
        ("translation", "TEXT NOT NULL DEFAULT ''"),
        ("explanation", "TEXT NOT NULL DEFAULT ''"),
        ("book_title", "TEXT NOT NULL DEFAULT ''"),
        ("srs_stage", "TEXT NOT NULL DEFAULT 'none'"),
        ("next_review", "INTEGER"),
    ] {
        add_column(conn, "highlights", name, decl)?;
    }

    // ---- 4. vocab / dictionary: 语种隔离 ----
    add_column(conn, "vocab", "lang", "TEXT NOT NULL DEFAULT 'en'")?;
    add_column(conn, "dictionary", "lang", "TEXT NOT NULL DEFAULT 'en'")?;
    // 主键从 {user}:{profile}:{lemma} 升为 {user}:{profile}:{lang}:{lemma}。
    // 保留 profile 段是刻意的: 存量 profile 分区 (default/kid) 若直接丢掉会撞主键,
    // 而 vocab_repo 现已统一用 VOCAB_PROFILE_ID 读写, 实际形态就是 me:default:en:word。
    conn.execute_batch(
        "UPDATE vocab SET key = user_id || ':' || profile_id || ':' || lang || ':' || lower(lemma);
         UPDATE dictionary SET key = user_id || ':' || profile_id || ':' || lang || ':' || lower(lemma);",
    )
    .map_err(|e| format!("迁移 v41 重写词汇主键失败: {e}"))?;

    // ---- 5. reading_state: 多端位置冲突裁决所需时间戳 ----
    add_column(
        conn,
        "reading_state",
        "position_updated_at",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    add_column(
        conn,
        "reading_state",
        "last_opened_at",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    conn.execute(
        "UPDATE reading_state SET position_updated_at = updated_at WHERE position_updated_at = 0",
        [],
    )
    .map_err(|e| format!("迁移 v41 回填 position_updated_at 失败: {e}"))?;
    Ok(())
}

/// v41 第二部分: 同步支撑表 / 旧令牌并入会话。
fn migrate_v41_sync(conn: &Connection) -> Result<(), String> {
    // ---- 6. 新增同步支撑表 ----
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS reading_sessions (
            session_id TEXT PRIMARY KEY,
            user_id TEXT NOT NULL,
            book_key TEXT NOT NULL,
            day INTEGER NOT NULL,
            delta_ms INTEGER NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_reading_sessions_user
            ON reading_sessions (user_id, created_at);
        CREATE TABLE IF NOT EXISTS sync_tombstones (
            user_id TEXT NOT NULL,
            entity_type TEXT NOT NULL,
            entity_key TEXT NOT NULL,
            deleted_at INTEGER NOT NULL,
            PRIMARY KEY (user_id, entity_type, entity_key)
        );
        CREATE INDEX IF NOT EXISTS idx_sync_tombstones_deleted
            ON sync_tombstones (deleted_at);
        CREATE TABLE IF NOT EXISTS sessions (
            id TEXT PRIMARY KEY,
            user_id TEXT,
            kind TEXT NOT NULL,
            name TEXT NOT NULL,
            scope TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            created_at INTEGER NOT NULL,
            last_used_at INTEGER,
            revoked_at INTEGER
        );
        CREATE INDEX IF NOT EXISTS idx_sessions_hash ON sessions (token_hash);",
    )
    .map_err(|e| format!("迁移 v41 建同步表失败: {e}"))?;

    // ---- 7. 设备令牌并入会话表 (旧 api_tokens 只存摘要, 原样搬哈希, 已登录设备不掉线) ----
    if table_exists(conn, "api_tokens") {
        conn.execute_batch(
            "INSERT OR IGNORE INTO sessions
                (id, user_id, kind, name, scope, token_hash, created_at, last_used_at, revoked_at)
             SELECT id, 'me', CASE scope WHEN 'push' THEN 'ingest' ELSE 'device' END,
                    name, scope, token_hash, created_at, last_used_at, revoked_at
             FROM api_tokens;
             DROP TABLE IF EXISTS api_tokens;",
        )
        .map_err(|e| format!("迁移 v41 并入设备令牌失败: {e}"))?;
    }

    conn.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (41, strftime('%s','now')*1000)",
        [],
    )
    .map_err(|e| format!("迁移 v41 记账失败: {e}"))?;
    Ok(())
}

/// v43: 严格按 docs/01_ARCH_V2_1_BLUEPRINT.md 第 3 节 DDL 实施, 两处按实测调整:
/// - `vocab` 没有 `created_at` (v1 起就是 `added_at`), 回填 added_day 用 added_at;
/// - `word_events` 额外给 `(user_id, lang, lemma)` 的 7/14 天窗口查询留了复合索引。
fn migrate_v43(conn: &Connection) -> Result<(), String> {
    // ---- 1. vocab 点击/听读汇总列 (唯一写者 vocab_repo) ----
    for (name, decl) in [
        ("click_count", "INTEGER NOT NULL DEFAULT 0"),
        ("play_count", "INTEGER NOT NULL DEFAULT 0"),
        ("last_clicked_at", "INTEGER NOT NULL DEFAULT 0"),
        ("added_day", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        add_column(conn, "vocab", name, decl)?;
    }
    // 存量词回填 added_day (YYYYMMDD, 本地时区)。旧数据可能是秒级时间戳。
    conn.execute(
        "UPDATE vocab
         SET added_day = CAST(strftime('%Y%m%d',
             CASE WHEN added_at > 100000000000 THEN added_at / 1000 ELSE added_at END,
             'unixepoch', 'localtime') AS INTEGER)
         WHERE added_day = 0 AND added_at > 0",
        [],
    )
    .map_err(|e| format!("迁移 v43 回填 added_day 失败: {e}"))?;

    // ---- 2. reading_sessions 分阅读模式 (read | shadow | listen) ----
    add_column(
        conn,
        "reading_sessions",
        "mode",
        "TEXT NOT NULL DEFAULT 'read'",
    )?;

    // ---- 3. word_events 事件账本 ----
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS word_events (
            event_id         TEXT PRIMARY KEY,
            user_id          TEXT NOT NULL,
            lang             TEXT NOT NULL,
            lemma            TEXT NOT NULL,
            event_type       TEXT NOT NULL,
            surface_form     TEXT NOT NULL DEFAULT '',
            context_sentence TEXT NOT NULL DEFAULT '',
            book_key         TEXT NOT NULL DEFAULT '',
            chapter          INTEGER NOT NULL DEFAULT -1,
            day              INTEGER NOT NULL,
            created_at       INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_word_events_user_lang_lemma
            ON word_events (user_id, lang, lemma, created_at DESC);
        CREATE INDEX IF NOT EXISTS idx_word_events_user_lang_day
            ON word_events (user_id, lang, day DESC);
        CREATE INDEX IF NOT EXISTS idx_word_events_user_book
            ON word_events (user_id, lang, book_key, created_at DESC);",
    )
    .map_err(|e| format!("迁移 v43 建 word_events 失败: {e}"))?;

    // ---- 4. 备料中心: 节点心跳 + 入库流水 (唯一写者 prep_ops_repo) ----
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS prep_nodes (
            node_id           TEXT PRIMARY KEY,
            name              TEXT NOT NULL,
            platform          TEXT NOT NULL,
            host_hint         TEXT NOT NULL DEFAULT '',
            status            TEXT NOT NULL DEFAULT 'idle',
            current_job_title TEXT NOT NULL DEFAULT '',
            current_stage     TEXT NOT NULL DEFAULT '',
            progress_pct      INTEGER NOT NULL DEFAULT 0,
            last_heartbeat_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS ingest_logs (
            id          TEXT PRIMARY KEY,
            node_id     TEXT NOT NULL DEFAULT '',
            source      TEXT NOT NULL,
            origin_id   TEXT NOT NULL,
            book_title  TEXT NOT NULL,
            status      TEXT NOT NULL,
            detail_json TEXT NOT NULL DEFAULT '{}',
            created_at  INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_ingest_logs_created
            ON ingest_logs (created_at DESC);",
    )
    .map_err(|e| format!("迁移 v43 建备料表失败: {e}"))?;

    conn.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (43, strftime('%s','now')*1000)",
        [],
    )
    .map_err(|e| format!("迁移 v43 记账失败: {e}"))?;
    Ok(())
}

fn migrate_v42_catalog_meta(conn: &Connection) -> Result<(), String> {
    add_column(conn, "editions", "cover_file", "TEXT")?;
    add_column(conn, "editions", "sentence_count", "INTEGER")?;
    add_column(conn, "editions", "audio_seconds", "INTEGER")?;
    add_column(conn, "editions", "aac_status", "TEXT")?;
    add_column(conn, "editions", "meta_updated_at", "INTEGER")?;
    conn.execute_batch(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (42, strftime('%s','now')*1000);",
    )
    .map_err(|e| format!("迁移 v42 失败: {e}"))?;
    Ok(())
}
