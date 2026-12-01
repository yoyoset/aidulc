//! v30 ~ v39 历史迁移 (原样搬迁，严禁改动 SQL 语义)

use rusqlite::Connection;

pub(super) fn run(conn: &Connection, version: i64) -> Result<(), String> {
    part_0(conn, version)?;
    part_1(conn, version)?;
    part_2(conn, version)?;
    Ok(())
}

fn part_0(conn: &Connection, version: i64) -> Result<(), String> {
    if version < 31 {
        conn.execute(
            "UPDATE batches SET total_books = (
                     SELECT COUNT(*) FROM jobs WHERE jobs.batch_id = batches.id
                 )
                 WHERE total_books = 0
                   AND EXISTS (SELECT 1 FROM jobs WHERE jobs.batch_id = batches.id)",
            [],
        )
        .map_err(|e| format!("迁移 v31 失败: {e}"))?;
        conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (31, strftime('%s','now')*1000)",
                [],
            )
            .map_err(|e| format!("迁移 v31 失败: {e}"))?;
    }
    // v32 (2026-08-19, 导入自动标准化转换): books 加三个字段记录"体检 block 后
    // 后台兜底转换"的状态/结果/缓存。standardize_status: none|pending|running|done|failed
    // (none = 体检 ok/warn 不需要转换, 绝大多数书); note 是给人看的结果; cache_path
    // 是 done 时兜底解析产出的章节/句子 JSON 绝对路径 (备料 parse 阶段直接读它)。
    // 幂等判据抄 v30 的写法: 撤旧版本重跑的测试会把版本号删掉让迁移在同一张已有列
    // 的表上再跑一次 ALTER, 直接报 duplicate column —— 用 pragma_table_info 查列是否
    // 已存在来决定要不要真的执行 ALTER, schema_migrations 记账行始终写。
    if version < 32 {
        let has_column: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('books') WHERE name='standardize_status'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if has_column == 0 {
            conn.execute_batch(
                "ALTER TABLE books ADD COLUMN standardize_status TEXT NOT NULL DEFAULT 'none';
                     ALTER TABLE books ADD COLUMN standardize_note TEXT;
                     ALTER TABLE books ADD COLUMN standardize_cache_path TEXT;
                     ",
            )
            .map_err(|e| format!("迁移 v32 失败: {e}"))?;
        }
        conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (32, strftime('%s','now')*1000)",
                [],
            )
            .map_err(|e| format!("迁移 v32 失败: {e}"))?;
    }
    // v33 (2026-08-21, 查词三层重构): 全局词典基底表——跟 dictionary 表(按
    // user+profile 隔离的个人缓存)是两回事, 这张表不分区, 种子(ECDICT)+
    // 后续查词积累的稳定字段(pos/phonetic/meanings/phrases)全体共用。
    // 只建表, **不在这里跑种子导入**——19139 行的批量 INSERT 如果放进 migrate(),
    // 会让每个开 temp db 的测试都背上这个成本(见 dict_base_repo.rs 顶部注释),
    // 真正的种子导入由 dict_base_repo::seed_bundled_dict_base_if_empty 在应用
    // 启动时单独调用。
    if version < 33 {
        // 幂等判据抄 v32 的写法(pragma 查是否已存在): 撤旧版本重跑的测试会把
        // schema_migrations 里 >= 32 的行删掉让迁移从 v32 状态重跑, 这张表
        // 在第一次 Db::open 时已经建过, 裸 CREATE TABLE 会报 already exists。
        let has_table: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='dict_base'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if has_table == 0 {
            conn.execute_batch(
                "CREATE TABLE dict_base (
                        word TEXT PRIMARY KEY,
                        pos TEXT NOT NULL DEFAULT '',
                        phonetic TEXT NOT NULL DEFAULT '',
                        meanings TEXT NOT NULL DEFAULT '[]',
                        phrases TEXT NOT NULL DEFAULT '[]',
                        source TEXT NOT NULL DEFAULT 'llm',
                        updated_at INTEGER NOT NULL DEFAULT 0
                    );",
            )
            .map_err(|e| format!("迁移 v33 失败: {e}"))?;
        }
        conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (33, strftime('%s','now')*1000)",
                [],
            )
            .map_err(|e| format!("迁移 v33 失败: {e}"))?;
    }
    if version < 34 {
        // 跟读时间轴人工校准锚点 (2026-08-31)。设计理由与"防无限成长"三条护栏
        // 见 store/timing_repo.rs 头注释, 这里只放建表。
        // 复合主键 = 反复微调走 UPSERT, 行数等于锚点数而不是点击次数;
        // 最左前缀 edition_id 同时充当 list_for_edition 的索引, 不另建 index。
        let has_table: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='timing_offsets'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if has_table == 0 {
            conn.execute_batch(
                "CREATE TABLE timing_offsets (
                        edition_id TEXT NOT NULL,
                        chapter_index INTEGER NOT NULL,
                        from_sentence INTEGER NOT NULL,
                        offset_ms INTEGER NOT NULL,
                        updated_at INTEGER NOT NULL DEFAULT 0,
                        PRIMARY KEY (edition_id, chapter_index, from_sentence)
                    );",
            )
            .map_err(|e| format!("迁移 v34 失败: {e}"))?;
        }
        conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (34, strftime('%s','now')*1000)",
                [],
            )
            .map_err(|e| format!("迁移 v34 失败: {e}"))?;
    }
    Ok(())
}

fn part_1(conn: &Connection, version: i64) -> Result<(), String> {
    if version < 35 {
        // 多词典源管理 (2026-09-04, 用户: "词典这个位置放出来...可以加多个词典")。
        // dict_base 表本身不变(仍是 word 主键的全局基底), 新增一张记账表 + 一列
        // source_id, 让"导入自定义词典文件"从一次性追加变成可列出/可单独删除的
        // 命名批次。旧数据(种子/LLM 积累/迁移前导入的 custom)source_id 天然是
        // NULL——它们本来就不该出现在"我的词典源"列表里, 不用回填。
        let has_table: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='dict_base_sources'",
                    [],
                    |r| r.get(0),
                )
                .unwrap_or(0);
        if has_table == 0 {
            conn.execute_batch(
                "CREATE TABLE dict_base_sources (
                        id TEXT PRIMARY KEY,
                        label TEXT NOT NULL,
                        file_name TEXT NOT NULL DEFAULT '',
                        imported_at INTEGER NOT NULL DEFAULT 0,
                        word_count INTEGER NOT NULL DEFAULT 0
                    );",
            )
            .map_err(|e| format!("迁移 v35 失败: {e}"))?;
        }
        // ALTER TABLE ADD COLUMN 判幂等: 撤旧版本重跑的测试会让这条语句在已有该列的
        // 库上重复执行, 重复 ALTER 会报 duplicate column, 先查 pragma 再决定要不要加。
        let has_col: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('dict_base') WHERE name='source_id'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if has_col == 0 {
            conn.execute("ALTER TABLE dict_base ADD COLUMN source_id TEXT", [])
                .map_err(|e| format!("迁移 v35 失败: {e}"))?;
        }
        conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (35, strftime('%s','now')*1000)",
                [],
            )
            .map_err(|e| format!("迁移 v35 失败: {e}"))?;
    }
    // v36 (摘录多色标记, 2026-09-05): highlights 加 kind —— 摘录不只是"留痕",
    // 精读到后期几十上百条混在一起, 用户需要按用途分类(默认/待复习/生词相关)。
    // 不新开一张表: kind 是摘录自身的属性, 跟 note 同级, 没有独立的增删改查
    // 语义, 该表唯一写者仍是 highlights_repo.rs。老数据一律 'default'。
    if version < 36 {
        let has_col: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('highlights') WHERE name='kind'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if has_col == 0 {
            conn.execute(
                "ALTER TABLE highlights ADD COLUMN kind TEXT NOT NULL DEFAULT 'default'",
                [],
            )
            .map_err(|e| format!("迁移 v36 失败: {e}"))?;
        }
        conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (36, strftime('%s','now')*1000)",
                [],
            )
            .map_err(|e| format!("迁移 v36 失败: {e}"))?;
    }
    // v37 (摘录自定义标签, 2026-09-05): v36 上线当天用户实测反馈——固定的三个分类
    // (默认/待复习/生词相关)不够用, 而且"怎么加标签"本身藏在摘录面板每一行的小
    // 下拉里, 没有一个明确的"管理标签"入口。改成用户自己定义标签(比如"好句子"
    // "谚语""情感强烈"), highlight_tags 是这些标签定义的唯一存放处, 唯一写者
    // highlight_tags_repo.rs。highlights.kind 列(v36 刚加)不用再迁移——它本来就是
    // 自由文本, 现在语义从"三选一枚举值"变成"某个 highlight_tags.id, 或空串=未
    // 打标签", 值域收窄是前端约束, 不需要数据库层面改动。
    if version < 37 {
        // 判幂等: 撤旧版本重跑迁移测试的场景下这条语句可能重复跑到已建过表的库上,
        // 跟 v35 的 dict_base_sources 同一个坑, 抄同一个解法(先查 sqlite_master)。
        let has_table: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='highlight_tags'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if has_table == 0 {
            conn.execute_batch(
                "CREATE TABLE highlight_tags (
                        id TEXT PRIMARY KEY,
                        user_id TEXT NOT NULL,
                        label TEXT NOT NULL,
                        created_at INTEGER NOT NULL
                    );
                    CREATE INDEX idx_highlight_tags_user ON highlight_tags (user_id);",
            )
            .map_err(|e| format!("迁移 v37 失败: {e}"))?;
        }
        conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (37, strftime('%s','now')*1000)",
                [],
            )
            .map_err(|e| format!("迁移 v37 失败: {e}"))?;
    }
    // v38 (同步拉取修复, 2026-11-21): 桌面端「立即同步」此前把 push 返回的 rev 当拉取
    // 游标 (?since=), 而 push 后的 rev 已是服务端最新版本 —— 云端存量词一条都拉不回来
    // (用户现场: 云端 1000+ 词, 本地 6 词, 界面却显示"已同步"), 且 last_pull_rev 照常
    // 被推进到那个值, 之后的"拉取"也永远从错误的位置开始。代码已改成用上次拉到的 rev,
    // 但已经写坏的游标不会自己回头: 这里把所有行 last_pull_rev 归 0, 下次同步重新全量
    // 拉一遍。合并按 updated_at 新者胜, 本地更新的词不会被远端覆盖, 代价只是多一次下载;
    // last_push_at 保留, 不触发全量重推。
    Ok(())
}

fn part_2(conn: &Connection, version: i64) -> Result<(), String> {
    if version < 38 {
        conn.execute_batch(
                "UPDATE sync_state SET last_pull_rev = 0;
                 INSERT INTO schema_migrations (version, applied_at) VALUES (38, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v38 失败: {e}"))?;
    }
    // v39 (Rev.2 §四, 2026-11-29): 设备令牌表 —— 单口令模型无法逐设备吊销
    // (丢一部手机就得全家改口令)。只存 SHA-256 摘要, 不存明文; 作用域
    // admin/reader/push 由服务端 ACL 强制。唯一写者是 store/api_tokens_repo.rs。
    if version < 39 {
        conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS api_tokens (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    scope TEXT NOT NULL,
                    token_hash TEXT NOT NULL UNIQUE,
                    created_at INTEGER NOT NULL,
                    last_used_at INTEGER,
                    revoked_at INTEGER
                );
                 CREATE INDEX IF NOT EXISTS idx_api_tokens_hash ON api_tokens (token_hash);
                 INSERT INTO schema_migrations (version, applied_at) VALUES (39, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v39 失败: {e}"))?;
    }
    Ok(())
}
