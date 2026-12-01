//! store/mod.rs —— SQLite 唯一真相源: WAL + busy_timeout + 顺序迁移

use crate::infrastructure::lock::MutexExt;
use rusqlite::Connection;
use std::sync::Mutex;

pub struct Db {
    pub conn: Mutex<Connection>,
}

/// 共享当前时间 (epoch ms), repo 层使用
pub fn now_ms_for_store() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl Db {
    pub fn open(path: &str) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| format!("打开数据库失败: {e}"))?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| format!("WAL 失败: {e}"))?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| format!("busy_timeout 失败: {e}"))?;
        conn.pragma_update(None, "foreign_keys", "ON").ok();
        let db = Db {
            conn: Mutex::new(conn),
        };
        db.migrate()?;
        Ok(db)
    }

    /// 2026-11-29 (Rev.2 §七-3): `/api/health` 的就绪信息 —— 当前库结构版本。
    /// 只读, 不加锁以外副作用; 打不开/查询失败返回 0 (健康检查本身不该因这行失败)。
    pub fn schema_version(&self) -> i64 {
        let conn = self.conn.lock_or_recover();
        conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }

    fn migrate(&self) -> Result<(), String> {
        let conn = self.conn.lock_or_recover();
        super::migrations::run_all(&conn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::migrations::{copy_pack_dir, has_column};
    use rusqlite::params;

    fn temp_path(name: &str) -> String {
        std::env::temp_dir()
            .join(format!("aidulc_mig_{name}_{}.db", std::process::id()))
            .to_string_lossy()
            .to_string()
    }

    #[test]
    fn v31_backfills_total_books_from_jobs() {
        // v31: 历史批次 total_books 恒为 0(自动建批次兜底硬编码 0 且不回填),
        // 备料台组头显示「0 本书」。按 jobs.batch_id 数一遍回填。
        let path = temp_path("v31");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).expect("首次迁移应成功");
            let conn = db.conn.lock().unwrap();
            conn.execute_batch(
                "INSERT INTO batches(id,profile_id,source_language,target_language,status,
                    total_books,done_books,failed_books,created_at,updated_at)
                 VALUES ('b0','default','en','zh-CN','created',0,0,0,1,1),
                        ('b3','default','en','zh-CN','created',0,0,0,1,1),
                        ('bkeep','default','en','zh-CN','created',5,0,0,1,1),
                        ('bempty','default','en','zh-CN','created',0,0,0,1,1);
                 INSERT INTO jobs(id,book_path,profile_id,output_dir,status,stage,current,total,
                    failed_count,batch_id,source_language,target_language,created_at,updated_at)
                 VALUES ('j1','p1','default','o1','queued','',0,0,0,'b3','en','zh-CN',1,1),
                        ('j2','p2','default','o2','queued','',0,0,0,'b3','en','zh-CN',1,1),
                        ('j3','p3','default','o3','queued','',0,0,0,'b3','en','zh-CN',1,1),
                        ('j4','p4','default','o4','queued','',0,0,0,'bkeep','en','zh-CN',1,1);
                 DELETE FROM schema_migrations WHERE version >= 31;",
            )
            .unwrap();
        }
        let db = Db::open(&path).expect("v31 迁移应成功");
        let conn = db.conn.lock().unwrap();
        let get = |id: &str| -> i64 {
            conn.query_row("SELECT total_books FROM batches WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .unwrap()
        };
        assert_eq!(get("b3"), 3, "有 3 条 job 的批次应回填成 3");
        assert_eq!(
            get("bkeep"),
            5,
            "total_books 非 0 的行不动: 它是'计划处理多少本', 覆盖会抹平用户删任务的动作"
        );
        assert_eq!(get("bempty"), 0, "没有任何 job 的批次保持 0, 不误写");
        assert_eq!(get("b0"), 0, "同上");
        drop(conn);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn v32_adds_standardize_columns_idempotently() {
        // v32: books 加三个标准化字段。默认值 none; 撤版本重跑时 has_column 判据应跳过
        // 重复 ALTER (不报 duplicate column)。
        let path = temp_path("v32");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            let conn = db.conn.lock().unwrap();
            for col in [
                "standardize_status",
                "standardize_note",
                "standardize_cache_path",
            ] {
                let n: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM pragma_table_info('books') WHERE name=?1",
                        [col],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(n, 1, "books 应有 {col} (v32)");
            }
            // 未指定 standardize_status 时默认 'none'
            conn.execute_batch(
                "INSERT INTO books (id,title,source_path,pack_dir,profile_id,status,kind,
                    chapter_count,failed_count,created_at,updated_at)
                 VALUES ('b1','T','p','','default','pending','original',0,0,1,1);",
            )
            .unwrap();
            let s: String = conn
                .query_row(
                    "SELECT standardize_status FROM books WHERE id='b1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(s, "none", "未指定时默认 none");
            // 撤 v32 让迁移重跑: has_column 判据应跳过 ALTER, 不报 duplicate column
            conn.execute_batch("DELETE FROM schema_migrations WHERE version >= 32;")
                .unwrap();
            drop(conn);
        }
        let db = Db::open(&path).expect("v32 幂等重跑应成功");
        let conn = db.conn.lock().unwrap();
        let version: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(version >= 32, "应迁移到 v32, 实得 {version}");
        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn fresh_db_migrates_to_latest() {
        let path = temp_path("fresh");
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path).expect("空库迁移应成功");
        let conn = db.conn.lock().unwrap();
        let version: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(version >= 18, "应迁移到 v18, 实得 {version}");
        // 关键表存在
        for table in [
            "vocab",
            "dictionary",
            "books",
            "editions",
            "jobs",
            "reader_settings",
            "users",
        ] {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    [table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "表 {table} 应存在");
        }
        // v10: reader_settings 加三模式字段, reading_state 加 verified 列
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('reader_settings') WHERE name IN
                    ('display_mode','pace','preset','speed','palette')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 5, "reader_settings 应有 S5/M7 五个新列");
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('reading_state') WHERE name='verified'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "reading_state 应有 verified 列");
        // v11: 两个内建档案已 seed
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))
            .unwrap();
        assert!(n >= 2, "应 seed default + kid 两个内建档案, 实得 {n}");
        // v13: highlights 表存在
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='highlights'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "highlights 表应存在");
        let job_edition: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('jobs') WHERE name='edition_id'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(job_edition, 1, "jobs 应有 edition_id");
        // v19 (BOOK_WORKFLOW §2.3): job 显式关联 source_id
        let job_source: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('jobs') WHERE name='source_id'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(job_source, 1, "jobs 应有 source_id");
        // v20: users 表 + user_id 列 + 复合主键
        let v20: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('vocab') WHERE name='user_id'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v20, 1, "vocab 应有 user_id (v20)");
        // v21: 来源定位列
        for col in ["edition_id", "chapter_index", "sentence_index"] {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('vocab') WHERE name=?1",
                    [col],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "vocab 应有 {col} (v21)");
        }
        // v22: sync_state 表
        let v22: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='sync_state'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v22, 1, "sync_state 表应存在 (v22)");
        // v23: sync_state 应有 endpoint_key 列 (UX A1 —— 记录同步进度归属哪个服务端)
        let v23: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('sync_state') WHERE name='endpoint_key'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v23, 1, "sync_state 应有 endpoint_key 列 (v23)");
        // v24 (UX5 #3): sync_state 复合主键 (user_id, endpoint_key) + enabled 列
        let v24enabled: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('sync_state') WHERE name='enabled'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v24enabled, 1, "sync_state 应有 enabled 列 (v24)");
        let v24pk: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('sync_state') WHERE pk>0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            v24pk, 2,
            "sync_state 主键应为 (user_id, endpoint_key) 两列 (v24): {v24pk}"
        );
        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn legacy_db_upgrades_preserving_data() {
        // 模拟 v1 库 (旧表无 profile_id/payload), 然后打开触发迁移
        let path = temp_path("legacy");
        let _ = std::fs::remove_file(&path);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE vocab (
                    key TEXT PRIMARY KEY,
                    word TEXT NOT NULL, lemma TEXT NOT NULL,
                    pos TEXT NOT NULL DEFAULT '', meaning TEXT NOT NULL DEFAULT '',
                    sense_id TEXT, phonetic TEXT NOT NULL DEFAULT '', context TEXT NOT NULL DEFAULT '',
                    level TEXT NOT NULL DEFAULT '', collocations TEXT NOT NULL DEFAULT '[]',
                    stage TEXT NOT NULL DEFAULT 'new', interval_days INTEGER NOT NULL DEFAULT 0,
                    ease_factor REAL NOT NULL DEFAULT 2.5, next_review INTEGER,
                    reviews INTEGER NOT NULL DEFAULT 0, added_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE dictionary (
                    key TEXT PRIMARY KEY,
                    word TEXT NOT NULL, lemma TEXT NOT NULL,
                    pos TEXT NOT NULL DEFAULT '', payload TEXT NOT NULL
                );
                -- v1 的真实 schema 含 profiles 与 reading_state (v10 迁移会 ALTER 它,
                -- 旧 fixture 缺这两张表是 fixture 不完整, 不是真实 v1 的样子)
                CREATE TABLE profiles (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    explain_strategy TEXT NOT NULL DEFAULT 'brief',
                    voice TEXT NOT NULL DEFAULT 'af_heart',
                    speed REAL NOT NULL DEFAULT 1.0,
                    highlight_granularity TEXT NOT NULL DEFAULT 'sentence'
                );
                CREATE TABLE reading_state (
                    book_key TEXT NOT NULL,
                    chapter INTEGER NOT NULL DEFAULT 0,
                    position_ms INTEGER NOT NULL DEFAULT 0,
                    bookmarks TEXT NOT NULL DEFAULT '[]',
                    updated_at INTEGER NOT NULL,
                    PRIMARY KEY (book_key)
                );
                CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at INTEGER NOT NULL);
                INSERT INTO schema_migrations (version, applied_at) VALUES (1, 0);
                INSERT INTO vocab (key, word, lemma, pos, meaning, added_at, updated_at)
                    VALUES ('bank', 'bank', 'bank', 'NOUN', '河岸', 100, 100);
                ",
            )
            .unwrap();
            drop(conn);
        }
        // 打开触发 v2/v3 迁移
        let db = Db::open(&path).expect("历史库迁移应成功");
        let conn = db.conn.lock().unwrap();
        let version: i64 = conn
            .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(version >= 20, "应迁移到最新, 实得 {version}");
        // 旧数据保留且 profile 迁移为 default; v20 再加 user 前缀
        let row: (String, String, String, String) = conn
            .query_row(
                "SELECT key, profile_id, user_id, payload FROM vocab WHERE lemma='bank'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            row.0, "me:default:en:bank",
            "key 应重建为 me:default:en:bank (v41 语种段)"
        );
        assert_eq!(row.1, "default");
        assert_eq!(row.2, "me", "v20 应回填 user_id='me'");
        assert!(row.3.contains("bank"), "payload 应回填");
        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn v26_migrates_legacy_bookmarks_array_by_chapter() {
        // UX7 #3 (2026-08-13): 老 reading_state.bookmarks 是不分章的 number[]。
        // 迁移后应按该行自己的 chapter 归位成 {chapter: number[]}, 且幂等 (重跑不二次包裹)。
        let path = temp_path("v26");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            let conn = db.conn.lock().unwrap();
            conn.execute_batch(
                "INSERT INTO reading_state (user_id, book_key, chapter, position_ms, bookmarks, updated_at)
                    VALUES ('me', 'legacy-book', 2, 500, '[3,7]', 100);
                 INSERT INTO reading_state (user_id, book_key, chapter, position_ms, bookmarks, updated_at)
                    VALUES ('me', 'already-migrated', 1, 0, '{\"1\":[9]}', 100);
                 -- 用 >= 而不是逐个列版本号: 这些测试要的是撤到 v26 之前让迁移完整重跑。
                 -- 逐个列的写法意味着每加一条新迁移都要回来改这 7 处, 而漏改不会报你漏了 ——
                 -- MAX(version) 仍等于新版本号, 整条链子被整个跳过, 报出来的是
                 -- no such table: editions 这类完全指不到根因的错(2026-08-18 加 v31 时实测踩到)。
                 DELETE FROM schema_migrations WHERE version >= 26;",
            )
            .unwrap();
            drop(conn);
        }
        // 重开触发迁移。K26(v29)在 v26 之后接着跑, 把每条书签从纯数字升级成 {i,at}
        // (at 用该行 updated_at=100 兜底), 两条断言都按 v29 之后的最终形态更新。
        let db = Db::open(&path).unwrap();
        let conn = db.conn.lock().unwrap();
        let bm: String = conn
            .query_row(
                "SELECT bookmarks FROM reading_state WHERE book_key='legacy-book'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            bm, "{\"2\":[{\"at\":100,\"i\":3},{\"at\":100,\"i\":7}]}",
            "老数组应按 chapter=2 归位成对象, 且每条升级成带创建时间的 {{i,at}}"
        );
        let bm2: String = conn
            .query_row(
                "SELECT bookmarks FROM reading_state WHERE book_key='already-migrated'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            bm2, "{\"1\":[{\"at\":100,\"i\":9}]}",
            "已按章分组的行应幂等跳过 v26, 但 v29 仍会把里面的纯数字升级成 {{i,at}}"
        );
        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn v24_migrates_legacy_sync_state_rows() {
        // UX5 #3 (M3): v23 老 sync_state (user_id 主键, 含 endpoint_key) → v24 复合主键。
        // 老行按各自的 endpoint_key 落一行 (enabled=1); 空 endpoint_key (从未同步) 丢弃。
        let path = temp_path("v24");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            let conn = db.conn.lock().unwrap();
            // 撤 v24: 还原 sync_state 到 v23 单主键形态
            conn.execute_batch(
                "DROP TABLE sync_state;
                 CREATE TABLE sync_state (
                    user_id TEXT PRIMARY KEY,
                    last_push_at INTEGER NOT NULL DEFAULT 0,
                    last_pull_rev INTEGER NOT NULL DEFAULT 0,
                    endpoint_key TEXT NOT NULL DEFAULT '',
                    updated_at INTEGER NOT NULL
                 );
                 INSERT INTO sync_state (user_id, last_push_at, last_pull_rev, endpoint_key, updated_at)
                    VALUES ('me', 100, 5, 'https://a.workers.dev|me', 100);
                 INSERT INTO sync_state (user_id, last_push_at, last_pull_rev, endpoint_key, updated_at)
                    VALUES ('u-kid', 200, 7, 'https://a.workers.dev|kid', 200);
                 INSERT INTO sync_state (user_id, last_push_at, last_pull_rev, endpoint_key, updated_at)
                    VALUES ('legacy-empty', 999, 9, '', 999);
                 -- 撤 v25 (model_registry.detected_family), 让迁移从 v23 状态完整重跑
                 ALTER TABLE model_registry DROP COLUMN detected_family;
                 -- 撤 v30 (profiles explain_max_chars/explain_min_sentence_chars), 让迁移从 v23 状态完整重跑
                 -- >= 而不是逐个列: 见本文件第一处同类注释 (漏改会静默跳过整条迁移链)。
                 DELETE FROM schema_migrations WHERE version >= 24;",
            )
            .unwrap();
            drop(conn);
        }
        let db = Db::open(&path).unwrap();
        let conn = db.conn.lock().unwrap();
        // 复合主键 (两列 pk)
        let pk: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('sync_state') WHERE pk>0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pk, 2, "v24 后主键应为复合 (user_id, endpoint_key)");
        // 老行按 endpoint_key 保留, enabled=1; 空 endpoint_key 行丢弃
        let (push, en): (i64, i64) = conn
            .query_row(
                "SELECT last_push_at, enabled FROM sync_state WHERE user_id='me' AND endpoint_key='https://a.workers.dev|me'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(push, 100);
        assert_eq!(en, 1, "老行应 enabled=1 (当前生效后端)");
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sync_state WHERE user_id='legacy-empty'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0, "空 endpoint_key 行应丢弃 (从未同步)");
        // 同 user 两个 endpoint 各自独立
        let n2: i64 = conn
            .query_row("SELECT COUNT(*) FROM sync_state", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n2, 2, "两个非空 endpoint_key 行各保留一行");
        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn v27_migrates_reader_settings_to_composite_key_without_loss() {
        // K8 (2026-08-14): 老 reader_settings (单主键 profile_id) → v27 复合主键
        // (user_id, profile_id)。老行没有 user 概念, 回填 'me', 数据不丢。
        let path = temp_path("v27");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            let conn = db.conn.lock().unwrap();
            // 撤 v27: 还原 reader_settings 到单主键形态, 塞一条 v26 状态的老数据
            conn.execute_batch(
                "DROP TABLE reader_settings;
                 CREATE TABLE reader_settings (
                    profile_id TEXT PRIMARY KEY,
                    font_size REAL NOT NULL,
                    line_height REAL NOT NULL,
                    content_width INTEGER NOT NULL,
                    font_family TEXT NOT NULL,
                    theme TEXT NOT NULL,
                    highlight_granularity TEXT NOT NULL,
                    child_mode INTEGER NOT NULL,
                    display_mode TEXT NOT NULL DEFAULT 'guess',
                    pace TEXT NOT NULL DEFAULT 'flow',
                    preset TEXT NOT NULL DEFAULT 'shadow',
                    speed REAL NOT NULL DEFAULT 1.0,
                    palette TEXT NOT NULL DEFAULT 'clay',
                    custom_color TEXT NOT NULL DEFAULT '',
                    updated_at INTEGER NOT NULL
                 );
                 INSERT INTO reader_settings (profile_id, font_size, line_height, content_width,
                    font_family, theme, highlight_granularity, child_mode, updated_at)
                    VALUES ('default', 22.0, 1.9, 700, 'sans', 'dark', 'word', 1, 500);
                 -- >= 而不是逐个列: 见本文件第一处同类注释 (漏改会静默跳过整条迁移链)。
                 DELETE FROM schema_migrations WHERE version >= 27;",
            )
            .unwrap();
            drop(conn);
        }
        let db = Db::open(&path).unwrap();
        let conn = db.conn.lock().unwrap();
        let pk: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('reader_settings') WHERE pk>0",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pk, 2, "v27 后主键应为复合 (user_id, profile_id)");
        let (uid, fs, cm): (String, f64, i64) = conn
            .query_row(
                "SELECT user_id, font_size, child_mode FROM reader_settings WHERE profile_id='default'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(uid, "me", "老行应回填 user_id='me'");
        assert_eq!(fs, 22.0, "老数据不丢");
        assert_eq!(cm, 1);
        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn v28_merges_vocab_into_default_profile_without_loss() {
        // K21 (2026-08-14): 生词本不再跟着阅读档案分区。两种情况都要覆盖:
        // ① 'kid' 有一个 default 没有的词(orange) → 直接搬进 default, 数据不丢
        // ② 'kid' 和 'default' 都有同一个词(bank), 保留 updated_at 更晚的那份内容
        let path = temp_path("v28");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            let conn = db.conn.lock().unwrap();
            conn.execute_batch(
                "INSERT INTO vocab (key, word, lemma, pos, meaning, added_at, updated_at, profile_id, user_id, payload) VALUES
                    ('me:default:bank', 'bank', 'bank', 'NOUN', '银行', 100, 200, 'default', 'me', '{\"word\":\"bank\",\"lemma\":\"bank\",\"stage\":\"review\"}'),
                    ('me:kid:bank', 'bank', 'bank', 'NOUN', '河岸', 300, 300, 'kid', 'me', '{\"word\":\"bank\",\"lemma\":\"bank\",\"stage\":\"new\"}'),
                    ('me:kid:orange', 'orange', 'orange', 'NOUN', '橙子', 400, 400, 'kid', 'me', '{\"word\":\"orange\",\"lemma\":\"orange\",\"stage\":\"new\"}');
                 -- >= 而不是逐个列: 见本文件第一处同类注释 (漏改会静默跳过整条迁移链)。
                 DELETE FROM schema_migrations WHERE version >= 28;",
            )
            .unwrap();
            drop(conn);
        }
        let db = Db::open(&path).expect("v28 迁移应成功");
        let conn = db.conn.lock().unwrap();
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM vocab", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 2, "bank 归并成 1 行, orange 搬到 default, 共 2 行");
        let (bank_key, bank_meaning): (String, String) = conn
            .query_row(
                "SELECT key, meaning FROM vocab WHERE lemma='bank'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(bank_key, "me:default:en:bank");
        assert_eq!(
            bank_meaning, "河岸",
            "updated_at 更晚(300>200)的 kid 内容应保留"
        );
        let orange_key: String = conn
            .query_row("SELECT key FROM vocab WHERE lemma='orange'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(
            orange_key, "me:default:en:orange",
            "default 下没有的词直接搬过去"
        );
        let kid_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM vocab WHERE profile_id='kid'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kid_rows, 0, "不应再有任何 profile_id='kid' 的生词行");
        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn v29_upgrades_bookmarks_to_entries_with_created_at() {
        // K26 (2026-08-14, 用户拍板"带日期时间的书签"): 每章数组元素从纯句下标升级成
        // {i,at}。老行(v26 已按章分组, 但里面还是纯数字)用该行 updated_at 兜底 at;
        // 已经是 {i,at} 对象的行幂等跳过, 不二次包裹。
        let path = temp_path("v29");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            let conn = db.conn.lock().unwrap();
            conn.execute_batch(
                "INSERT INTO reading_state (user_id, book_key, chapter, position_ms, bookmarks, updated_at)
                    VALUES ('me', 'plain-numbers', 0, 0, '{\"0\":[3,7]}', 555);
                 INSERT INTO reading_state (user_id, book_key, chapter, position_ms, bookmarks, updated_at)
                    VALUES ('me', 'already-entries', 0, 0, '{\"0\":[{\"i\":9,\"at\":42}]}', 999);
                 -- >= 而不是逐个列: 见本文件第一处同类注释 (漏改会静默跳过整条迁移链)。
                 DELETE FROM schema_migrations WHERE version >= 29;",
            )
            .unwrap();
            drop(conn);
        }
        let db = Db::open(&path).expect("v29 迁移应成功");
        let conn = db.conn.lock().unwrap();
        let bm1: String = conn
            .query_row(
                "SELECT bookmarks FROM reading_state WHERE book_key='plain-numbers'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            bm1, "{\"0\":[{\"at\":555,\"i\":3},{\"at\":555,\"i\":7}]}",
            "纯数字应升级成 {{i,at}}, at 用该行 updated_at=555 兜底"
        );
        let bm2: String = conn
            .query_row(
                "SELECT bookmarks FROM reading_state WHERE book_key='already-entries'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            bm2, "{\"0\":[{\"i\":9,\"at\":42}]}",
            "已是 {{i,at}} 的行应幂等跳过, 保留原有的 at=42 不被 updated_at 覆盖"
        );
        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn reopen_is_idempotent() {
        // 迁移已完成后重新打开不应报错 (幂等)
        let path = temp_path("reopen");
        let _ = std::fs::remove_file(&path);
        for _ in 0..2 {
            let db = Db::open(&path).expect("重复打开应成功");
            drop(db);
        }
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn copy_pack_dir_preserves_nested_assets() {
        let root = std::env::temp_dir().join(format!("aidulc_pack_copy_{}", std::process::id()));
        let src = root.join("source");
        let dst = root.join("edition");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(src.join("audio")).unwrap();
        std::fs::write(src.join("bookpack.json"), b"pack").unwrap();
        std::fs::write(src.join("audio").join("ch0.opus"), b"audio").unwrap();
        copy_pack_dir(&src, &dst).unwrap();
        assert_eq!(std::fs::read(dst.join("bookpack.json")).unwrap(), b"pack");
        assert_eq!(
            std::fs::read(dst.join("audio").join("ch0.opus")).unwrap(),
            b"audio"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn v18_migrates_legacy_product_without_loss() {
        let path = temp_path("legacy_product");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            let conn = db.conn.lock().unwrap();
            // 手术把最新库还原到 v17 时代: 撤 editions/v18/v19/v20 的所有痕迹
            conn.execute_batch(
                "DROP TABLE editions;
                 ALTER TABLE jobs RENAME TO jobs_with_edition;
                 CREATE TABLE jobs AS SELECT id, book_path, profile_id, output_dir, status, stage,
                    current, total, failed_count, batch_id, source_language, target_language,
                    error, progress, created_at, updated_at FROM jobs_with_edition;
                 DROP TABLE jobs_with_edition;
                 -- 撤 v20: 删 users 表, 还原 vocab/dictionary 的 key 与列, 还原 highlights 列
                 DROP TABLE users;
                 CREATE TABLE vocab_v17 AS
                    SELECT substr(key, 4) AS key, word, lemma, pos, meaning, sense_id, phonetic,
                        context, level, collocations, stage, interval_days, ease_factor,
                        next_review, reviews, added_at, updated_at, profile_id, payload
                    FROM vocab;
                 DROP TABLE vocab;
                 ALTER TABLE vocab_v17 RENAME TO vocab;
                 CREATE TABLE dictionary_v17 AS
                    SELECT substr(key, 4) AS key, word, lemma, pos, payload, profile_id
                    FROM dictionary;
                 DROP TABLE dictionary;
                 ALTER TABLE dictionary_v17 RENAME TO dictionary;
                 CREATE TABLE highlights_v17 AS
                    SELECT id, book_key, chapter, sentence_index, selected_text, note,
                        start_seg, end_seg, created_at, updated_at
                    FROM highlights;
                 DROP TABLE highlights;
                 ALTER TABLE highlights_v17 RENAME TO highlights;
                 DROP TABLE sync_state;
                 -- >= 而不是逐个列: 见本文件第一处同类注释 (漏改会静默跳过整条迁移链)。
                 DELETE FROM schema_migrations WHERE version >= 18;
                 -- 撤 v25 列, 让 v25 迁移能重跑
                 ALTER TABLE model_registry DROP COLUMN detected_family;
                 INSERT INTO books (id,title,source_path,pack_dir,profile_id,status,kind,source_book_id,
                    chapter_count,failed_count,source_language,target_language,llm_id,tts_id,nlp_id,
                    created_at,updated_at)
                    VALUES ('source-1','Source','C:/source.epub','','default','done','original',NULL,
                    0,0,'en','zh-CN',NULL,NULL,NULL,1,1);
                 INSERT INTO books (id,title,source_path,pack_dir,profile_id,status,kind,source_book_id,
                    chapter_count,failed_count,source_language,target_language,llm_id,tts_id,nlp_id,
                    created_at,updated_at)
                    VALUES ('product-1','Product','C:/source.epub','C:/old-pack','kid','ready','product','source-1',
                    2,1,'en','zh-CN','llm-1','tts-1','nlp-1',2,2);",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let conn = db.conn.lock().unwrap();
        let edition: (String, String, String, i64) = conn
            .query_row(
                "SELECT source_id, pack_dir, profile_id, failed_count FROM editions WHERE id='product-1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            edition,
            ("source-1".into(), "C:/old-pack".into(), "kid".into(), 1)
        );
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM books WHERE kind='product'", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            conn.query_row("SELECT title FROM books WHERE id='source-1'", [], |r| {
                r.get::<_, String>(0)
            })
            .unwrap(),
            "Source"
        );
        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn v20_migrates_legacy_to_users_without_loss() {
        let path = temp_path("v20_migrate");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            let conn = db.conn.lock().unwrap();
            conn.execute_batch(
                "DROP TABLE users;
                 ALTER TABLE vocab DROP COLUMN user_id;
                 ALTER TABLE dictionary DROP COLUMN user_id;
                 ALTER TABLE highlights DROP COLUMN user_id;
                 -- 撤 v21 (来源定位列), 让迁移从 v19 状态完整重跑
                 ALTER TABLE vocab DROP COLUMN edition_id;
                 ALTER TABLE vocab DROP COLUMN chapter_index;
                 ALTER TABLE vocab DROP COLUMN sentence_index;
                 ALTER TABLE reading_state RENAME TO reading_state_legacy;
                 CREATE TABLE reading_state (
                    book_key TEXT NOT NULL,
                    chapter INTEGER NOT NULL DEFAULT 0,
                    position_ms INTEGER NOT NULL DEFAULT 0,
                    bookmarks TEXT NOT NULL DEFAULT '[]',
                    verified TEXT NOT NULL DEFAULT '{}',
                    time_spent_ms INTEGER NOT NULL DEFAULT 0,
                    updated_at INTEGER NOT NULL,
                    PRIMARY KEY (book_key)
                 );
                 INSERT INTO reading_state (book_key, chapter, position_ms, bookmarks, verified, time_spent_ms, updated_at)
                    SELECT book_key, chapter, position_ms, bookmarks, verified, time_spent_ms, updated_at FROM reading_state_legacy;
                 DROP TABLE reading_state_legacy;
                 ALTER TABLE reading_daily RENAME TO reading_daily_legacy;
                 CREATE TABLE reading_daily (
                    book_key TEXT NOT NULL,
                    day INTEGER NOT NULL,
                    time_spent_ms INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (book_key, day)
                 );
                 INSERT INTO reading_daily (book_key, day, time_spent_ms)
                    SELECT book_key, day, time_spent_ms FROM reading_daily_legacy;
                 DROP TABLE reading_daily_legacy;
                 -- 撤 v22 (sync_state), 让迁移从 v19 状态完整重跑
                 DROP TABLE sync_state;
                 -- 撤 v25 (model_registry.detected_family), 让迁移从 v19 状态完整重跑
                 ALTER TABLE model_registry DROP COLUMN detected_family;
                 -- 撤 v30 (profiles explain_max_chars/explain_min_sentence_chars), 让迁移从 v19 状态完整重跑
                 -- >= 而不是逐个列: 见本文件第一处同类注释 (漏改会静默跳过整条迁移链)。
                 DELETE FROM schema_migrations WHERE version >= 20;
                 -- vocab key 还原为 v19 的 {profile}:{lemma} 形式
                 UPDATE vocab SET key = substr(key, 4) WHERE key LIKE 'me:%';
                 UPDATE dictionary SET key = substr(key, 4) WHERE key LIKE 'me:%';",
            )
            .unwrap();
            // 造 v19 数据: 两个 profile 的生词 + 词典 + 进度 + 摘录
            conn.execute_batch(
                "INSERT INTO vocab (key, word, lemma, pos, meaning, context, stage, interval_days, ease_factor, reviews, added_at, updated_at, profile_id, payload) VALUES
                    ('default:bank', 'bank', 'bank', 'NOUN', '银行', 'He went to the bank.', 'review', 3, 2.5, 2, 100, 200, 'default', '{\"word\":\"bank\",\"lemma\":\"bank\",\"stage\":\"review\",\"interval\":3}'),
                    ('kid:bank', 'bank', 'bank', 'NOUN', '河岸', 'Kids by the bank.', 'new', 0, 2.5, 0, 300, 300, 'kid', '{\"word\":\"bank\",\"lemma\":\"bank\",\"stage\":\"new\"}');
                 INSERT INTO dictionary (key, word, lemma, pos, payload, profile_id) VALUES
                    ('default:bank', 'bank', 'bank', 'NOUN', '{\"word\":\"bank\",\"meanings\":[\"银行\"]}', 'default');
                 INSERT INTO reading_state (book_key, chapter, position_ms, bookmarks, verified, time_spent_ms, updated_at) VALUES
                    ('book-a', 2, 1500, '[3,7]', '{\"0\":[1,2]}', 60000, 400);
                 INSERT INTO reading_daily (book_key, day, time_spent_ms) VALUES ('book-a', 20000, 60000);
                 INSERT INTO highlights (id, book_key, chapter, sentence_index, selected_text, note, created_at, updated_at) VALUES
                    ('hl-1', 'book-a', 0, 3, 'The quick fox.', '', 500, 500);
                 ",
            )
            .unwrap();
            drop(conn);
        }
        // 重新打开 → 触发 v20 迁移
        let db = Db::open(&path).expect("v20 迁移应成功");
        let conn = db.conn.lock().unwrap();
        // users 表 + 默认用户
        let user_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM users WHERE id='me'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(user_count, 1, "应 seed 默认用户 me");
        // 词条零丢失 + 归到 me; K21 (2026-08-14, v28): 生词本不再跟着 profile 分区,
        // 'default:bank'(updated_at=200) 和 'kid:bank'(updated_at=300) 归并成 1 行——
        // 更新更晚的 kid 内容("河岸"/new)覆盖 default 那行, 数据没丢, 只是合到一个桶。
        let vocab_rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM vocab", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            vocab_rows, 1,
            "两个 profile 的生词归并成 1 行 (v28 不再按 profile 分区)"
        );
        let me_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM vocab WHERE user_id='me'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(me_count, 1, "归并后的生词行应回填 user_id='me'");
        let (merged_key, merged_meaning): (String, String) = conn
            .query_row(
                "SELECT key, meaning FROM vocab WHERE profile_id='default'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            merged_key, "me:default:en:bank",
            "key 应归并到 me:default:en:bank"
        );
        assert_eq!(
            merged_meaning, "河岸",
            "updated_at 更晚的 kid 内容应该是保留下来的那份"
        );
        // 词典零丢失
        let dict_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM dictionary WHERE user_id='me'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dict_count, 1, "词典条目应保留并归 me");
        // 进度零丢失 (复合主键重建)
        let (chapter, position, bm) = conn
            .query_row(
                "SELECT chapter, position_ms, bookmarks FROM reading_state WHERE user_id='me' AND book_key='book-a'",
                [],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?)),
            )
            .unwrap();
        assert_eq!(chapter, 2);
        assert_eq!(position, 1500);
        assert!(bm.contains("3"), "书签应保留: {bm}");
        // 每日时长零丢失
        let daily: i64 = conn
            .query_row(
                "SELECT time_spent_ms FROM reading_daily WHERE user_id='me' AND book_key='book-a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(daily, 60000);
        // 摘录零丢失
        let hl_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM highlights WHERE user_id='me' AND book_key='book-a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hl_count, 1);
        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn v38_resets_pull_rev_but_keeps_push_progress() {
        // v38 (2026-11-21): 旧桌面端把 push 返回的 rev 当拉取游标, 云端存量词一条都拉
        // 不回来。升级时 last_pull_rev 归 0 强制重拉; last_push_at 保留, 不触发重推。
        let path = temp_path("v38");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            let conn = db.conn.lock().unwrap();
            conn.execute_batch(
                "INSERT INTO sync_state (user_id, endpoint_key, last_push_at, last_pull_rev, enabled, updated_at)
                    VALUES ('me', 'https://a.workers.dev|me', 1234, 999, 1, 1234);
                 DELETE FROM schema_migrations WHERE version >= 38;",
            )
            .unwrap();
            drop(conn);
        }
        let db = Db::open(&path).unwrap();
        let conn = db.conn.lock().unwrap();
        let (push, pull): (i64, i64) = conn
            .query_row(
                "SELECT last_push_at, last_pull_rev FROM sync_state
                 WHERE user_id='me' AND endpoint_key='https://a.workers.dev|me'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(pull, 0, "升级后应重新全量拉取云端变更");
        assert_eq!(push, 1234, "last_push_at 必须保留 (不重推)");
        drop(conn);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn v41_accounts_langs_and_sync_tables() {
        // v41 (Aidulc 2.0): 账户化 / 语种主键 / 多端同步支撑表。
        let path = temp_path("v41");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            let conn = db.conn.lock().unwrap();
            // 造一条"旧世界"的词汇/词典/令牌, 然后撤掉 v41 记录让迁移重跑
            conn.execute_batch(
                "INSERT INTO vocab (key, word, lemma, added_at, updated_at, profile_id, user_id, payload)
                 VALUES ('me:default:break', 'break', 'break', 1, 1, 'default', 'me', '{}');
                 INSERT INTO dictionary (key, word, lemma, payload, profile_id, user_id)
                 VALUES ('me:default:break', 'break', 'break', '{}', 'default', 'me');
                 CREATE TABLE api_tokens (
                    id TEXT PRIMARY KEY, name TEXT NOT NULL, scope TEXT NOT NULL,
                    token_hash TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL,
                    last_used_at INTEGER, revoked_at INTEGER);
                 INSERT INTO api_tokens (id,name,scope,token_hash,created_at)
                 VALUES ('tok-1','手机','reader','hash-1',1),('tok-2','备料台','push','hash-2',2);
                 DELETE FROM schema_migrations WHERE version >= 41;",
            )
            .unwrap();
            drop(conn);
        }
        let db = Db::open(&path).unwrap();
        {
            let conn = db.conn.lock().unwrap();
            let version: i64 = conn
                .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(version, 43);
            // v42: catalog 物化列存在 (回填幂等, 缺文件不影响升级)
            for col in [
                "cover_file",
                "sentence_count",
                "audio_seconds",
                "aac_status",
                "meta_updated_at",
            ] {
                assert!(has_column(&conn, "editions", col), "缺列 {col}");
            }
            // 账户化: 存量 me 变管理员; 用户名唯一
            let (username, role, langs): (String, String, String) = conn
                .query_row(
                    "SELECT username, role, languages FROM users WHERE id='me'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(username, "admin");
            assert_eq!(role, "admin");
            assert_eq!(langs, "[\"en\"]");
            // 语种主键: me:default:break → me:default:en:break
            let vkey: String = conn
                .query_row("SELECT key FROM vocab WHERE user_id='me'", [], |r| r.get(0))
                .unwrap();
            assert_eq!(vkey, "me:default:en:break");
            let dkey: String = conn
                .query_row("SELECT key FROM dictionary WHERE user_id='me'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(dkey, "me:default:en:break");
            // 令牌并入会话表, 已登录设备不掉线 (哈希原样保留)
            let kind: String = conn
                .query_row(
                    "SELECT kind FROM sessions WHERE token_hash='hash-2'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(kind, "ingest");
            let n: i64 = conn
                .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 2);
            // 同步支撑表在
            for t in ["reading_sessions", "sync_tombstones"] {
                let n: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                        [t],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(n, 1, "应存在表 {t}");
            }
            // highlights 语料字段
            for col in ["lang", "category", "context_sentence", "book_title"] {
                assert!(
                    has_column(&conn, "highlights", col),
                    "highlights 应有 {col}"
                );
            }
        }
        // 幂等: 重开一次不应因唯一索引/ALTER 失败
        drop(db);
        let db = Db::open(&path).expect("重开应幂等");
        drop(db);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }

    #[test]
    fn v43_adds_word_events_and_prep_tables_idempotently() {
        // v43: 纯词库点击排序 + 备料中心。判据是"重放不炸、不重复回填、列齐全"。
        let path = temp_path("v43");
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(&path).unwrap();
            let conn = db.conn.lock().unwrap();
            // 造一条 v42 存量词, 验证 added_day 回填 (本地时区 2026-12-01 = 20261201)
            let ts = 1_796_083_200_000i64; // 2026-12-01T00:00:00Z
            conn.execute(
                "INSERT INTO vocab (key, word, lemma, added_at, updated_at, profile_id, user_id, payload, lang)
                 VALUES ('me:default:en:bank','bank','bank',?1,?1,'default','me','{}','en'),
                        ('me:default:en:zero','zero','zero',0,0,'default','me','{}','en')",
                params![ts],
            )
            .unwrap();
            // 模拟"从 v42 升级": 回退版本号与新表/新列, 走一遍 migrate
            conn.execute("DELETE FROM schema_migrations WHERE version >= 43", [])
                .unwrap();
            conn.execute_batch(
                "DROP TABLE IF EXISTS word_events;
                 DROP TABLE IF EXISTS prep_nodes;
                 DROP TABLE IF EXISTS ingest_logs;
                 ALTER TABLE reading_sessions DROP COLUMN mode;",
            )
            .unwrap();
            drop(conn);
        }
        for _ in 0..2 {
            // 两次重放: 纯加法迁移必须幂等
            let db = Db::open(&path).expect("v43 迁移应成功");
            let conn = db.conn.lock().unwrap();
            let version: i64 = conn
                .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(version, 43);
            for (table, cols) in [
                (
                    "vocab",
                    vec!["click_count", "play_count", "last_clicked_at", "added_day"],
                ),
                ("reading_sessions", vec!["mode"]),
            ] {
                for col in cols {
                    assert!(has_column(&conn, table, col), "{table} 应有 {col} (v43)");
                }
            }
            for t in ["word_events", "prep_nodes", "ingest_logs"] {
                let n: i64 = conn
                    .query_row(
                        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                        params![t],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(n, 1, "应存在表 {t}");
            }
            let day: i64 = conn
                .query_row("SELECT added_day FROM vocab WHERE lemma='bank'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(day, 20261201, "存量词 added_day 应按本地日期回填");
            let zero: i64 = conn
                .query_row("SELECT added_day FROM vocab WHERE lemma='zero'", [], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(zero, 0, "没有 added_at 的词不编造日期");
            drop(conn);
            drop(db);
        }
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path}-wal"));
        let _ = std::fs::remove_file(format!("{path}-shm"));
    }
}
