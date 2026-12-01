//! v18 ~ v20 历史迁移 (原样搬迁，严禁改动 SQL 语义)

use super::copy_pack_dir;
use rusqlite::{params, Connection};
use std::collections::HashSet;

pub(super) fn run(conn: &Connection, version: i64) -> Result<(), String> {
    part_0(conn, version)?;
    part_1(conn, version)?;
    Ok(())
}

fn part_0(conn: &Connection, version: i64) -> Result<(), String> {
    type LegacyProduct = (
        String,
        String,
        String,
        String,
        String,
        String,
        i64,
        i64,
        Option<i64>,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        i64,
        i64,
        Option<String>,
    );
    if version < 18 {
        conn.execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| format!("迁移 v18 开始失败: {e}"))?;
        let result = (|| -> Result<(), String> {
            conn.execute_batch("CREATE TABLE IF NOT EXISTS editions (
                    id TEXT PRIMARY KEY, source_id TEXT NOT NULL, title TEXT NOT NULL,
                    pack_dir TEXT NOT NULL, profile_id TEXT NOT NULL DEFAULT 'default',
                    status TEXT NOT NULL DEFAULT 'ready', chapter_count INTEGER NOT NULL DEFAULT 0,
                    failed_count INTEGER NOT NULL DEFAULT 0, last_opened_at INTEGER,
                    source_language TEXT NOT NULL DEFAULT 'en', target_language TEXT NOT NULL DEFAULT 'zh-CN',
                    llm_id TEXT, tts_id TEXT, nlp_id TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_editions_book_id ON editions(source_id);
                CREATE UNIQUE INDEX IF NOT EXISTS uq_editions_asset ON editions
                    (source_id, profile_id, source_language, target_language,
                     coalesce(llm_id,''), coalesce(tts_id,''), coalesce(nlp_id,''));
                ALTER TABLE jobs ADD COLUMN edition_id TEXT;")
                    .map_err(|e| format!("建 editions 失败: {e}"))?;
            let mut stmt = conn.prepare("SELECT id,title,source_path,pack_dir,profile_id,status,chapter_count,failed_count,last_opened_at,source_language,target_language,llm_id,tts_id,nlp_id,created_at,updated_at,source_book_id FROM books WHERE kind='product'").map_err(|e| e.to_string())?;
            let rows: Vec<LegacyProduct> = stmt
                .query_map([], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                        r.get(10)?,
                        r.get(11)?,
                        r.get(12)?,
                        r.get(13)?,
                        r.get(14)?,
                        r.get(15)?,
                        r.get(16)?,
                    ))
                })
                .map_err(|e| e.to_string())?
                .filter_map(|r| r.ok())
                .collect();
            drop(stmt);
            let mut used_pack_dirs = HashSet::new();
            for (
                id,
                title,
                path,
                pack,
                profile,
                status,
                chap,
                failed,
                last,
                sl,
                tl,
                llm,
                tts,
                nlp,
                created,
                updated,
                source,
            ) in rows
            {
                let source_id = match source.filter(|s| s != &id).filter(|s| {
                    conn.query_row(
                        "SELECT 1 FROM books WHERE id=?1 AND kind='original'",
                        [s],
                        |_| Ok(()),
                    )
                    .is_ok()
                }) {
                    Some(s) => s,
                    None => {
                        let sid = format!("synthetic-source-{id}");
                        conn.execute("INSERT OR IGNORE INTO books (id,title,source_path,pack_dir,profile_id,status,kind,chapter_count,failed_count,created_at,updated_at,source_language,target_language) VALUES (?1,?2,?3,'',?4,'done','original',0,0,?5,?6,?7,?8)", params![sid,title,path,profile,created,updated,sl,tl]).map_err(|e| e.to_string())?;
                        sid
                    }
                };
                let mut edition_pack = pack.clone();
                if !pack.is_empty() && !used_pack_dirs.insert(pack.clone()) {
                    let candidate = format!("{pack}.edition-{id}");
                    if !std::path::Path::new(&candidate).exists()
                        && copy_pack_dir(
                            std::path::Path::new(&pack),
                            std::path::Path::new(&candidate),
                        )
                        .is_ok()
                    {
                        edition_pack = candidate;
                    }
                }
                conn.execute("INSERT OR IGNORE INTO editions (id,source_id,title,pack_dir,profile_id,status,chapter_count,failed_count,last_opened_at,source_language,target_language,llm_id,tts_id,nlp_id,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)", params![id,source_id,title,edition_pack,profile,status,chap,failed,last,sl,tl,llm,tts,nlp,created,updated]).map_err(|e| e.to_string())?;
                conn.execute(
                    "UPDATE jobs SET edition_id=?1 WHERE edition_id IS NULL AND output_dir=?2",
                    params![id, pack],
                )
                .map_err(|e| e.to_string())?;
                conn.execute("DELETE FROM books WHERE id=?1 AND kind='product'", [id])
                    .map_err(|e| e.to_string())?;
            }
            conn.execute("INSERT INTO schema_migrations (version, applied_at) VALUES (18, strftime('%s','now')*1000)", []).map_err(|e| e.to_string())?;
            Ok(())
        })();
        match result {
            Ok(()) => conn
                .execute_batch("COMMIT;")
                .map_err(|e| format!("迁移 v18 提交失败: {e}"))?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(format!("迁移 v18 失败: {e}"));
            }
        }
    }
    // v20 (身份模型 V1, 2026-08-09): users 表 + 各数据表加 user_id 并回填。
    // 裁决 (docs/DESIGN_NOTES_SRS.md 冲突 4/5): user = "谁", profile = "讲解策略",
    // 两套表互不替代。迁移不拆人 (三项已定 ③): 全部现有数据归到一个 user "me"。
    // 关键结构变化:
    //   - vocab/dictionary key 改为 {user}:{profile}:{lemma} —— 同 profile 不同用户
    //     的词不再撞 PK (切人后各自数据的前提)。
    //   - reading_state/reading_daily 重建为含 user_id 的复合主键 —— 同一本书
    //     不同用户进度/时长各自独立 (现状无人维度, 多人会互相覆盖)。
    //   - highlights 加 user_id 列 (id 主键不变)。
    // 事务内完成 (BEGIN IMMEDIATE), 失败回滚, 仿 v18 的可回滚迁移模式。
    Ok(())
}

fn part_1(conn: &Connection, version: i64) -> Result<(), String> {
    if version < 20 {
        conn.execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| format!("迁移 v20 开始失败: {e}"))?;
        let result = (|| -> Result<(), String> {
            let now = "strftime('%s','now')*1000";
            conn.execute_batch(&format!(
                    "CREATE TABLE users (
                        id TEXT PRIMARY KEY,
                        name TEXT NOT NULL,
                        created_at INTEGER NOT NULL,
                        updated_at INTEGER NOT NULL
                    );
                    INSERT OR IGNORE INTO users (id, name, created_at, updated_at)
                        VALUES ('me', '我', {now}, {now});
                    ALTER TABLE vocab ADD COLUMN user_id TEXT NOT NULL DEFAULT 'me';
                    UPDATE vocab SET key = 'me:' || key;
                    ALTER TABLE dictionary ADD COLUMN user_id TEXT NOT NULL DEFAULT 'me';
                    UPDATE dictionary SET key = 'me:' || key;
                    ALTER TABLE highlights ADD COLUMN user_id TEXT NOT NULL DEFAULT 'me';
                    CREATE TABLE reading_state_new (
                        user_id TEXT NOT NULL DEFAULT 'me',
                        book_key TEXT NOT NULL,
                        chapter INTEGER NOT NULL DEFAULT 0,
                        position_ms INTEGER NOT NULL DEFAULT 0,
                        bookmarks TEXT NOT NULL DEFAULT '[]',
                        verified TEXT NOT NULL DEFAULT '{{}}',
                        time_spent_ms INTEGER NOT NULL DEFAULT 0,
                        updated_at INTEGER NOT NULL,
                        PRIMARY KEY (user_id, book_key)
                    );
                    INSERT INTO reading_state_new
                        (user_id, book_key, chapter, position_ms, bookmarks, verified, time_spent_ms, updated_at)
                        SELECT 'me', book_key, chapter, position_ms, bookmarks, verified, time_spent_ms, updated_at
                        FROM reading_state;
                    DROP TABLE reading_state;
                    ALTER TABLE reading_state_new RENAME TO reading_state;
                    CREATE TABLE reading_daily_new (
                        user_id TEXT NOT NULL DEFAULT 'me',
                        book_key TEXT NOT NULL,
                        day INTEGER NOT NULL,
                        time_spent_ms INTEGER NOT NULL DEFAULT 0,
                        PRIMARY KEY (user_id, book_key, day)
                    );
                    INSERT INTO reading_daily_new (user_id, book_key, day, time_spent_ms)
                        SELECT 'me', book_key, day, time_spent_ms FROM reading_daily;
                    DROP TABLE reading_daily;
                    ALTER TABLE reading_daily_new RENAME TO reading_daily;
                    INSERT INTO schema_migrations (version, applied_at) VALUES (20, strftime('%s','now')*1000);
                    ",
                ))
                .map_err(|e| format!("迁移 v20 失败: {e}"))?;
            Ok(())
        })();
        match result {
            Ok(()) => conn
                .execute_batch("COMMIT;")
                .map_err(|e| format!("迁移 v20 提交失败: {e}"))?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(format!("迁移 v20 失败: {e}"));
            }
        }
    }
    // v19 (BOOK_WORKFLOW §2.3, 2026-08-09): job 显式关联 source_id。
    // 此前 job 只存 book_path(源文件路径字符串)间接指到 source; 目标流程要求 job 能
    // 直接按 source_id 关联(删除 source 时级联清 job、按 source 查历史任务)。
    // 回填: book_path 精确匹配 books.source_path 的行, 把 source id 填上。
    if version < 19 {
        conn.execute_batch("ALTER TABLE jobs ADD COLUMN source_id TEXT;")
            .map_err(|e| format!("迁移 v19 加列失败: {e}"))?;
        conn.execute_batch(
            "UPDATE jobs SET source_id = (
                     SELECT b.id FROM books b
                     WHERE b.kind='original' AND b.source_path = jobs.book_path
                     LIMIT 1
                 );",
        )
        .map_err(|e| format!("迁移 v19 回填失败: {e}"))?;
        conn.execute_batch(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (19, strftime('%s','now')*1000);",
            )
            .map_err(|e| format!("迁移 v19 记录失败: {e}"))?;
    }
    Ok(())
}
