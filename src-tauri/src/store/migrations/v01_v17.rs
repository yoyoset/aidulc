//! v1 ~ v17 历史迁移 (原样搬迁，严禁改动 SQL 语义)

use rusqlite::Connection;

pub(super) fn run(conn: &Connection, version: i64) -> Result<(), String> {
    part_0(conn, version)?;
    part_1(conn, version)?;
    part_2(conn, version)?;
    Ok(())
}

fn part_0(conn: &Connection, version: i64) -> Result<(), String> {
    if version < 1 {
        conn.execute_batch(
                "CREATE TABLE vocab (
                    key TEXT PRIMARY KEY,
                    word TEXT NOT NULL,
                    lemma TEXT NOT NULL,
                    pos TEXT NOT NULL DEFAULT '',
                    meaning TEXT NOT NULL DEFAULT '',
                    sense_id TEXT,
                    phonetic TEXT NOT NULL DEFAULT '',
                    context TEXT NOT NULL DEFAULT '',
                    level TEXT NOT NULL DEFAULT '',
                    collocations TEXT NOT NULL DEFAULT '[]',
                    stage TEXT NOT NULL DEFAULT 'new',
                    interval_days INTEGER NOT NULL DEFAULT 0,
                    ease_factor REAL NOT NULL DEFAULT 2.5,
                    next_review INTEGER,
                    reviews INTEGER NOT NULL DEFAULT 0,
                    added_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE dictionary (
                    key TEXT PRIMARY KEY,
                    word TEXT NOT NULL,
                    lemma TEXT NOT NULL,
                    pos TEXT NOT NULL DEFAULT '',
                    payload TEXT NOT NULL
                );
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
                INSERT INTO schema_migrations (version, applied_at) VALUES (1, strftime('%s','now')*1000);
                ",
            )
            .map_err(|e| format!("迁移 v1 失败: {e}"))?;
    }
    // v2 (P1): 书库 + 阅读设置 + 任务表 (P4 也用)。vocab/dictionary 加 profile_id (P3)。
    if version < 2 {
        conn.execute_batch(
                "CREATE TABLE books (
                    id TEXT PRIMARY KEY,
                    title TEXT NOT NULL,
                    source_path TEXT NOT NULL,
                    pack_dir TEXT NOT NULL,
                    profile_id TEXT NOT NULL DEFAULT 'self',
                    status TEXT NOT NULL DEFAULT 'ready',
                    chapter_count INTEGER NOT NULL DEFAULT 0,
                    failed_count INTEGER NOT NULL DEFAULT 0,
                    last_opened_at INTEGER,
                    created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE reader_settings (
                    profile_id TEXT PRIMARY KEY,
                    font_size REAL NOT NULL DEFAULT 18,
                    line_height REAL NOT NULL DEFAULT 1.7,
                    content_width INTEGER NOT NULL DEFAULT 760,
                    font_family TEXT NOT NULL DEFAULT 'serif',
                    theme TEXT NOT NULL DEFAULT 'light',
                    highlight_granularity TEXT NOT NULL DEFAULT 'sentence',
                    child_mode INTEGER NOT NULL DEFAULT 0,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE jobs (
                    id TEXT PRIMARY KEY,
                    book_path TEXT NOT NULL,
                    profile_id TEXT NOT NULL DEFAULT 'self',
                    output_dir TEXT NOT NULL,
                    status TEXT NOT NULL DEFAULT 'queued',
                    stage TEXT NOT NULL DEFAULT '',
                    current INTEGER NOT NULL DEFAULT 0,
                    total INTEGER NOT NULL DEFAULT 0,
                    failed_count INTEGER NOT NULL DEFAULT 0,
                    created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                -- 旧表加 profile_id (P3 隔离; 默认 self 保持兼容)
                ALTER TABLE vocab ADD COLUMN profile_id TEXT NOT NULL DEFAULT 'self';
                ALTER TABLE dictionary ADD COLUMN profile_id TEXT NOT NULL DEFAULT 'self';
                INSERT INTO schema_migrations (version, applied_at) VALUES (2, strftime('%s','now')*1000);
                ",
            )
            .map_err(|e| format!("迁移 v2 失败: {e}"))?;
    }
    // v3 (M1): AIDU 无损兼容
    // 1. canonical profile: self → default (AIDU default)
    // 2. vocab 加 payload 列保存完整 canonical JSON (deepData/lastReview/lastGrade/浮点 interval 不丢失)
    //    dictionary 的 payload 列 v1 已有, 不再重复添加 (审查确认: 重复 ALTER 会报 duplicate column)
    Ok(())
}

fn part_1(conn: &Connection, version: i64) -> Result<(), String> {
    if version < 3 {
        conn.execute_batch(
                "ALTER TABLE vocab ADD COLUMN payload TEXT;
                 UPDATE vocab SET profile_id = 'default' WHERE profile_id = 'self';
                 UPDATE dictionary SET profile_id = 'default' WHERE profile_id = 'self';
                 -- 重建 key 为 profile:lemma 形式 (M1: self:lemma → default:lemma)
                 UPDATE vocab SET key = 'default:' || lemma WHERE key NOT LIKE 'default:%' AND key NOT LIKE 'kid:%';
                 UPDATE dictionary SET key = 'default:' || lemma WHERE key NOT LIKE 'default:%' AND key NOT LIKE 'kid:%';
                 UPDATE books SET profile_id = 'default' WHERE profile_id = 'self';
                 UPDATE jobs SET profile_id = 'default' WHERE profile_id = 'self';
                 UPDATE reader_settings SET profile_id = 'default' WHERE profile_id = 'self';
                 -- 把现有 vocab 列内容序列化进 payload (回填, 保持旧数据可用)
                 UPDATE vocab SET payload = json_object(
                    'word', word, 'lemma', lemma, 'pos', pos, 'meaning', meaning,
                    'senseId', sense_id, 'phonetic', phonetic, 'context', context,
                    'level', level, 'collocations', json(collocations),
                    'stage', stage, 'interval', interval_days, 'easeFactor', ease_factor,
                    'nextReview', next_review, 'reviews', reviews,
                    'addedAt', added_at, 'updatedAt', updated_at
                 ) WHERE payload IS NULL;
                 -- dictionary payload 回填 (旧列有数据但 payload 为 NULL 的情况)
                 UPDATE dictionary SET payload = json_object(
                    'word', word, 'lemma', lemma, 'pos', pos
                 ) WHERE payload IS NULL;
                 INSERT INTO schema_migrations (version, applied_at) VALUES (3, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v3 失败: {e}"))?;
    }
    // v4 (G2): 批量工作流 —— batches 表 + jobs.batch_id
    if version < 4 {
        conn.execute_batch(
                "CREATE TABLE batches (
                    id TEXT PRIMARY KEY,
                    profile_id TEXT NOT NULL DEFAULT 'default',
                    source_language TEXT NOT NULL DEFAULT 'en',
                    target_language TEXT NOT NULL DEFAULT 'zh-CN',
                    status TEXT NOT NULL DEFAULT 'created',
                    total_books INTEGER NOT NULL DEFAULT 0,
                    done_books INTEGER NOT NULL DEFAULT 0,
                    failed_books INTEGER NOT NULL DEFAULT 0,
                    created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                ALTER TABLE jobs ADD COLUMN batch_id TEXT;
                ALTER TABLE jobs ADD COLUMN source_language TEXT NOT NULL DEFAULT 'en';
                ALTER TABLE jobs ADD COLUMN target_language TEXT NOT NULL DEFAULT 'zh-CN';
                INSERT INTO schema_migrations (version, applied_at) VALUES (4, strftime('%s','now')*1000);
                ",
            )
            .map_err(|e| format!("迁移 v4 失败: {e}"))?;
    }
    // v5 (H1 模型管理): model_registry + wizard_state + books 语言/模型字段
    if version < 5 {
        conn.execute_batch(
                "CREATE TABLE model_registry (
                    id TEXT PRIMARY KEY,
                    family TEXT NOT NULL,          -- llm|tts|nlp
                    language TEXT NOT NULL,        -- en|zh|ja|*
                    model_id TEXT NOT NULL,
                    version TEXT,
                    variant TEXT,                  -- cuda12.4|cpu
                    path TEXT NOT NULL,
                    source_type TEXT NOT NULL,     -- hf|github|spacy|local
                    source_ref TEXT,
                    commit_sha TEXT,
                    sha256 TEXT,
                    size_bytes INTEGER,
                    installed_at INTEGER,
                    active INTEGER DEFAULT 0,      -- 推荐标记 (每 family+language 可多个)
                    custom INTEGER DEFAULT 0
                );
                CREATE TABLE wizard_state (
                    id TEXT PRIMARY KEY,
                    step INTEGER DEFAULT 0,
                    status TEXT DEFAULT 'not_started',
                    updated_at INTEGER
                );
                -- 书级语言 + 模型绑定 (语言/模型跟随书)
                ALTER TABLE books ADD COLUMN source_language TEXT NOT NULL DEFAULT 'en';
                ALTER TABLE books ADD COLUMN target_language TEXT NOT NULL DEFAULT 'zh-CN';
                ALTER TABLE books ADD COLUMN llm_id TEXT;
                ALTER TABLE books ADD COLUMN tts_id TEXT;
                ALTER TABLE books ADD COLUMN nlp_id TEXT;
                INSERT INTO schema_migrations (version, applied_at) VALUES (5, strftime('%s','now')*1000);
                ",
            )
            .map_err(|e| format!("迁移 v5 失败: {e}"))?;
    }
    // v6 (I-C): 任务失败可读 —— jobs.error 摘要 (阶段+句数+原因)
    if version < 6 {
        conn.execute_batch(
                "ALTER TABLE jobs ADD COLUMN error TEXT;
                 INSERT INTO schema_migrations (version, applied_at) VALUES (6, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v6 失败: {e}"))?;
    }
    // v7 (架构分离): books.kind — original(原版, 导入的管理对象) | product(AI 成品, 可阅读)
    // 现有 ready/partial 记录 → product (它们是有书包的成品); pending/processing → original
    if version < 7 {
        conn.execute_batch(
                "ALTER TABLE books ADD COLUMN kind TEXT NOT NULL DEFAULT 'original';
                 UPDATE books SET kind = 'product' WHERE status IN ('ready', 'partial');
                 INSERT INTO schema_migrations (version, applied_at) VALUES (7, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v7 失败: {e}"))?;
    }
    // v8 (资产模型): books.source_book_id — 成品关联原书 (不同模型=不同资产)
    if version < 8 {
        conn.execute_batch(
                "ALTER TABLE books ADD COLUMN source_book_id TEXT;
                 INSERT INTO schema_migrations (version, applied_at) VALUES (8, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v8 失败: {e}"))?;
    }
    // v9 (进度算法): jobs.progress — 后端算全书完成度 (阶段权重, 0-100)
    Ok(())
}

fn part_2(conn: &Connection, version: i64) -> Result<(), String> {
    if version < 9 {
        conn.execute_batch(
                "ALTER TABLE jobs ADD COLUMN progress REAL NOT NULL DEFAULT 0;
                 INSERT INTO schema_migrations (version, applied_at) VALUES (9, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v9 失败: {e}"))?;
    }
    // v10 (S5 三模式阅读器, 2026-08-08): reader_settings 加三种显示模式/节奏/跟读预设/
    // 播放速度; reading_state 加 verified —— 每章"已核对"句子下标, 支持"再次读到已核对过"
    // 的轻量复习调度。verified 存 JSON 对象 {章下标: [句下标,...]}, 按章隔离避免跨章串位。
    if version < 10 {
        conn.execute_batch(
                "ALTER TABLE reader_settings ADD COLUMN display_mode TEXT NOT NULL DEFAULT 'guess';
                 ALTER TABLE reader_settings ADD COLUMN pace TEXT NOT NULL DEFAULT 'flow';
                 ALTER TABLE reader_settings ADD COLUMN preset TEXT NOT NULL DEFAULT 'shadow';
                 ALTER TABLE reader_settings ADD COLUMN speed REAL NOT NULL DEFAULT 1.0;
                 ALTER TABLE reading_state ADD COLUMN verified TEXT NOT NULL DEFAULT '{}';
                 INSERT INTO schema_migrations (version, applied_at) VALUES (10, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v10 失败: {e}"))?;
    }
    // v11 (M6 Profile 系统, 2026-08-08): seed 两个内建档案 —— profiles 表此前是空架子
    // (F14), 档案管理 UI 需要默认/儿童档案真实存在, 导入卡/书卡才能查到它们的参数。
    // INSERT OR IGNORE 幂等, 用户已自建的同名档案不被覆盖。
    if version < 11 {
        conn.execute_batch(
                "INSERT OR IGNORE INTO profiles (id, name, explain_strategy, voice, speed, highlight_granularity)
                   VALUES ('default', '成人自读', 'brief', 'af_heart', 1.0, 'sentence');
                 INSERT OR IGNORE INTO profiles (id, name, explain_strategy, voice, speed, highlight_granularity)
                   VALUES ('kid', '陪小孩读', 'deep', 'af_heart', 0.9, 'word');
                 INSERT INTO schema_migrations (version, applied_at) VALUES (11, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v11 失败: {e}"))?;
    }
    // v12 (M7 主题自定义, 2026-08-08): reader_settings 加 palette —— 主题从
    // theme(light|dark 单布尔)扩展为 mode(明暗) × palette(色系)两维。默认 clay(陶土)。
    if version < 12 {
        conn.execute_batch(
                "ALTER TABLE reader_settings ADD COLUMN palette TEXT NOT NULL DEFAULT 'clay';
                 INSERT INTO schema_migrations (version, applied_at) VALUES (12, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v12 失败: {e}"))?;
    }
    // v13 (M7 R16 摘录标注, 2026-08-08): highlights 表 —— 精读时划句留痕。
    // sentence_index 指向章节内句序 (与 reading_state.bookmarks 同语义);
    // selected_text 是摘录的文字 (展示用); 精确词范围 span 渲染是后续工作。
    if version < 13 {
        conn.execute_batch(
                "CREATE TABLE highlights (
                    id TEXT PRIMARY KEY,
                    book_key TEXT NOT NULL,
                    chapter INTEGER NOT NULL,
                    sentence_index INTEGER NOT NULL,
                    selected_text TEXT NOT NULL DEFAULT '',
                    note TEXT NOT NULL DEFAULT '',
                    created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                CREATE INDEX idx_highlights_book ON highlights (book_key, chapter);
                 INSERT INTO schema_migrations (version, applied_at) VALUES (13, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v13 失败: {e}"))?;
    }
    // v14 (M7 R18 阅读时长, 2026-08-08): reading_state 加累计阅读时长 (播放计时),
    // 书架展示"已读至第几章 · 共读多久"的进度反馈。
    if version < 14 {
        conn.execute_batch(
                "ALTER TABLE reading_state ADD COLUMN time_spent_ms INTEGER NOT NULL DEFAULT 0;
                 INSERT INTO schema_migrations (version, applied_at) VALUES (14, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v14 失败: {e}"))?;
    }
    // v15 (M7 R21 摘录 span 高亮, 2026-08-08): highlights 加 start_seg/end_seg ——
    // 记录选区覆盖的 seg 区间, 渲染时精确标出选中的词 (null = 整句标记, 兼容旧数据)。
    if version < 15 {
        conn.execute_batch(
                "ALTER TABLE highlights ADD COLUMN start_seg INTEGER;
                 ALTER TABLE highlights ADD COLUMN end_seg INTEGER;
                 INSERT INTO schema_migrations (version, applied_at) VALUES (15, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v15 失败: {e}"))?;
    }
    // v16 (M7 R23 自定义主题色, 2026-08-08): reader_settings 加 custom_color ——
    // palette='custom' 时用这个 #rrggbb 推导整套强调色 (前端纯函数, 见 reader/core/theme.js)。
    if version < 16 {
        conn.execute_batch(
                "ALTER TABLE reader_settings ADD COLUMN custom_color TEXT NOT NULL DEFAULT '';
                 INSERT INTO schema_migrations (version, applied_at) VALUES (16, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v16 失败: {e}"))?;
    }
    // v17 (M7 R37 阅读时长按日, 2026-08-08): reading_daily 表 —— reading_save 时把
    // time_spent_ms 的增量记到当天 (day = epoch 天数), 支持"今日已读 X 分钟/近 N 天"统计。
    if version < 17 {
        conn.execute_batch(
                "CREATE TABLE reading_daily (
                    book_key TEXT NOT NULL,
                    day INTEGER NOT NULL,
                    time_spent_ms INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (book_key, day)
                );
                 INSERT INTO schema_migrations (version, applied_at) VALUES (17, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v17 失败: {e}"))?;
    }
    // v18: generated assets leave books. The migration is deliberately data-driven:
    // malformed legacy source links get a stable synthetic source instead of being lost.
    Ok(())
}
