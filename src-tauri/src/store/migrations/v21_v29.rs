//! v21 ~ v29 历史迁移 (原样搬迁，严禁改动 SQL 语义)

use rusqlite::{params, Connection};

pub(super) fn run(conn: &Connection, version: i64) -> Result<(), String> {
    part_0(conn, version)?;
    part_1(conn, version)?;
    part_2(conn, version)?;
    part_3(conn, version)?;
    Ok(())
}

fn part_0(conn: &Connection, version: i64) -> Result<(), String> {
    // v21 (来源定位 V4, 2026-08-09): vocab 加来源定位列。
    // 加词时记录"这个词从哪本书哪章哪句划出来的" (设计稿 §02 原文语境 + 跳转)。
    // 旧数据留空 (None), UI 降级为只显示来源句; 新加词写入。
    if version < 21 {
        conn.execute_batch(
                "ALTER TABLE vocab ADD COLUMN edition_id TEXT;
                 ALTER TABLE vocab ADD COLUMN chapter_index INTEGER;
                 ALTER TABLE vocab ADD COLUMN sentence_index INTEGER;
                 INSERT INTO schema_migrations (version, applied_at) VALUES (21, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v21 失败: {e}"))?;
    }
    // v22 (同步状态 V6, 2026-08-09): sync_state 表 —— 每个 user 一条,
    // 记录"上次成功推送的时间"与"上次拉取的 rev"。pending 计数靠它算
    // (本地 updated_at > last_push_at 的词条 = 待推), 增量拉取靠 last_pull_rev。
    // 唯一写者 sync_state_repo.rs (所有权表)。
    if version < 22 {
        conn.execute_batch(
                "CREATE TABLE sync_state (
                    user_id TEXT PRIMARY KEY,
                    last_push_at INTEGER NOT NULL DEFAULT 0,
                    last_pull_rev INTEGER NOT NULL DEFAULT 0,
                    updated_at INTEGER NOT NULL
                );
                 INSERT INTO schema_migrations (version, applied_at) VALUES (22, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v22 失败: {e}"))?;
    }
    // v23 (UX 同步修复 A1, 2026-08-11): sync_state 加 endpoint_key —— 记录这份同步
    // 进度属于哪个服务端 (worker_url + auth_device 返回的服务端 user_id)。此前每行
    // 只有 user_id + last_push_at + last_pull_rev, 不记录服务端归属 —— 换 URL / 换
    // token 后 last_push_at 仍是旧值, 使 sync_service 的 updated_at > last_push_at
    // 选出空集 → 显示"已同步"但服务端是空的 (后台没做事, 用户以为成功)。
    // 老行 endpoint_key 为空串 (NOT NULL DEFAULT '') → 一律视为从未同步, 全量重推。
    if version < 23 {
        conn.execute_batch(
                "ALTER TABLE sync_state ADD COLUMN endpoint_key TEXT NOT NULL DEFAULT '';
                 INSERT INTO schema_migrations (version, applied_at) VALUES (23, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v23 失败: {e}"))?;
    }
    // v24 (UX5 #3, 2026-08-13): sync_state 主键 user_id → 复合主键 (user_id, endpoint_key)。
    // M3 主体×后端矩阵: 一个主体可同时启用多个后端, 每个 (user, endpoint_key) 一格独立进度。
    // 加 enabled 列 —— 该格是否参与"立即同步"(默认 0; 无行时按"是否当前生效后端"兜底)。
    // 老行按各自的 endpoint_key 落一行 (空 endpoint_key = 从未同步 → 丢弃, 下次同步重建);
    // 老行 endpoint_key 非空 → 保留进度, enabled 置 1 (老行为当前生效后端)。
    if version < 24 {
        conn.execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| format!("迁移 v24 开始失败: {e}"))?;
        let result = (|| -> Result<(), String> {
            conn.execute_batch(
                    "CREATE TABLE sync_state_new (
                        user_id TEXT NOT NULL,
                        endpoint_key TEXT NOT NULL DEFAULT '',
                        last_push_at INTEGER NOT NULL DEFAULT 0,
                        last_pull_rev INTEGER NOT NULL DEFAULT 0,
                        enabled INTEGER NOT NULL DEFAULT 0,
                        updated_at INTEGER NOT NULL DEFAULT 0,
                        PRIMARY KEY (user_id, endpoint_key)
                     );
                     INSERT INTO sync_state_new (user_id, endpoint_key, last_push_at, last_pull_rev, enabled, updated_at)
                        SELECT user_id, endpoint_key, last_push_at, last_pull_rev, 1, updated_at
                        FROM sync_state WHERE endpoint_key != '';
                     DROP TABLE sync_state;
                     ALTER TABLE sync_state_new RENAME TO sync_state;
                     INSERT INTO schema_migrations (version, applied_at) VALUES (24, strftime('%s','now')*1000);
                     ",
                )
                .map_err(|e| format!("迁移 v24 失败: {e}"))?;
            Ok(())
        })();
        match result {
            Ok(()) => conn
                .execute_batch("COMMIT;")
                .map_err(|e| format!("迁移 v24 提交失败: {e}"))?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(format!("迁移 v24 失败: {e}"));
            }
        }
    }
    // v25 (UX5 修正, 2026-08-13): model_registry 加 detected_family —— 扫描时按特征推断的
    // 家族 (llm/tts/nlp/asr/vad/unknown)。前端据此标注"这个模型是不是本项目用的" (asr/vad/unknown
    // 不是本项目的引擎, 用户据此不会选错, 也不会被自动当上推荐)。老行默认空 (前端按文件名兜底)。
    if version < 25 {
        conn.execute_batch(
                "ALTER TABLE model_registry ADD COLUMN detected_family TEXT NOT NULL DEFAULT '';
                 INSERT INTO schema_migrations (version, applied_at) VALUES (25, strftime('%s','now')*1000);
                 ",
            )
            .map_err(|e| format!("迁移 v25 失败: {e}"))?;
    }
    // v26 (UX7 #3, 2026-08-13): reading_state.bookmarks 从"当前章一组下标" number[]
    // 改成按章分组 { chapter: number[] }——旧格式切章时互相覆盖, 导致"书签没了", 见
    // docs/archive/GOAL_2026-08-13_UX7.md 二/#3。老数据不丢: 数组按该行自己的 chapter 列归位;
    // 已经是对象的行原样跳过 (幂等, 防止迁移重跑把数据二次包裹)。
    Ok(())
}

fn part_1(conn: &Connection, version: i64) -> Result<(), String> {
    if version < 26 {
        conn.execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| format!("迁移 v26 开始失败: {e}"))?;
        let result = (|| -> Result<(), String> {
            let rows: Vec<(String, String, i64, String)> = {
                let mut stmt = conn
                    .prepare("SELECT user_id, book_key, chapter, bookmarks FROM reading_state")
                    .map_err(|e| format!("迁移 v26 读取失败: {e}"))?;
                let mapped = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                    .map_err(|e| format!("迁移 v26 读取失败: {e}"))?;
                mapped
                    .collect::<Result<Vec<_>, rusqlite::Error>>()
                    .map_err(|e| format!("迁移 v26 读取失败: {e}"))?
            };
            for (user_id, book_key, chapter, bm_text) in rows {
                let parsed: serde_json::Value =
                    serde_json::from_str(&bm_text).unwrap_or(serde_json::Value::Array(vec![]));
                if let serde_json::Value::Array(arr) = parsed {
                    let mut obj = serde_json::Map::new();
                    obj.insert(chapter.to_string(), serde_json::Value::Array(arr));
                    let new_text = serde_json::Value::Object(obj).to_string();
                    conn.execute(
                            "UPDATE reading_state SET bookmarks = ?1 WHERE user_id = ?2 AND book_key = ?3",
                            params![new_text, user_id, book_key],
                        )
                        .map_err(|e| format!("迁移 v26 写入失败: {e}"))?;
                }
                // 已是对象 → 幂等跳过
            }
            conn.execute(
                    "INSERT INTO schema_migrations (version, applied_at) VALUES (26, strftime('%s','now')*1000)",
                    [],
                )
                .map_err(|e| format!("迁移 v26 失败: {e}"))?;
            Ok(())
        })();
        match result {
            Ok(()) => conn
                .execute_batch("COMMIT;")
                .map_err(|e| format!("迁移 v26 提交失败: {e}"))?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(format!("迁移 v26 失败: {e}"));
            }
        }
    }
    // v27 (K8, 2026-08-14): reader_settings 主键 profile_id → 复合主键
    // (user_id, profile_id)。实测确认(成熟度审计"阅读器"域): 前端固定只读/写
    // 'default' 这一条, 多档案共享一台设备(如儿童/成人)时字体/主题/儿童模式
    // 会互相覆盖——根因是这张表压根没有 user_id 列, 跟 vocab/dictionary/
    // reading_state 等表当初 v20 就做过的隔离脱节了。老行(没有 user 概念时存的)
    // 回填 'me', 同 v20 的口径。
    if version < 27 {
        conn.execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| format!("迁移 v27 开始失败: {e}"))?;
        let result = (|| -> Result<(), String> {
            conn.execute_batch(
                    "CREATE TABLE reader_settings_new (
                        user_id TEXT NOT NULL DEFAULT 'me',
                        profile_id TEXT NOT NULL,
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
                        updated_at INTEGER NOT NULL,
                        PRIMARY KEY (user_id, profile_id)
                     );
                     INSERT INTO reader_settings_new (user_id, profile_id, font_size, line_height,
                        content_width, font_family, theme, highlight_granularity, child_mode,
                        display_mode, pace, preset, speed, palette, custom_color, updated_at)
                        SELECT 'me', profile_id, font_size, line_height, content_width, font_family,
                               theme, highlight_granularity, child_mode, display_mode, pace, preset,
                               speed, palette, custom_color, updated_at
                        FROM reader_settings;
                     DROP TABLE reader_settings;
                     ALTER TABLE reader_settings_new RENAME TO reader_settings;
                     INSERT INTO schema_migrations (version, applied_at) VALUES (27, strftime('%s','now')*1000);
                     ",
                )
                .map_err(|e| format!("迁移 v27 失败: {e}"))?;
            Ok(())
        })();
        match result {
            Ok(()) => conn
                .execute_batch("COMMIT;")
                .map_err(|e| format!("迁移 v27 提交失败: {e}"))?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(format!("迁移 v27 失败: {e}"));
            }
        }
    }
    // v28 (K21, 2026-08-14): 生词本(vocab)不再跟着阅读档案(profile_id)分区——之前加词时
    // profile_id 用的是"这本书挂的讲解档案"(kid/default, 决定讲解深浅的风格设置), 但生词本/
    // 复习页固定只读 'default' 这一档(K9 早前发现的现状)。换一本挂着别的档案的书学的词
    // 从此在生词本/复习页里消失——不是数据丢失, 是变成看不见也删不掉的死数据。应用层写路径
    // 已经改成一律用固定的 VOCAB_PROFILE_ID(见 dictionary_service.rs::add_to_vocab), 这条
    // 迁移把存量的非 default 生词行归并过去: 同一个 (user_id, lemma) 如果 default 下已经有
    // 一行, 保留 updated_at 更晚的那行(SRS 进度更新更可信); 没有的话直接把这行的
    // key/profile_id 改到 default 下 (数据不丢, 只是换了个桶)。
    Ok(())
}

fn part_2(conn: &Connection, version: i64) -> Result<(), String> {
    if version < 28 {
        conn.execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| format!("迁移 v28 开始失败: {e}"))?;
        let result = (|| -> Result<(), String> {
            let rows: Vec<(String, String, String, i64)> = {
                let mut stmt = conn
                        .prepare("SELECT key, user_id, lemma, updated_at FROM vocab WHERE profile_id != 'default'")
                        .map_err(|e| format!("迁移 v28 读取失败: {e}"))?;
                let mapped = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                    .map_err(|e| format!("迁移 v28 读取失败: {e}"))?;
                mapped
                    .collect::<Result<Vec<_>, rusqlite::Error>>()
                    .map_err(|e| format!("迁移 v28 读取失败: {e}"))?
            };
            for (old_key, user_id, lemma, updated_at) in rows {
                let new_key = format!("{}:default:{}", user_id, lemma.to_lowercase());
                let existing_default_updated_at: Option<i64> = conn
                    .query_row(
                        "SELECT updated_at FROM vocab WHERE key = ?1",
                        params![new_key],
                        |r| r.get(0),
                    )
                    .ok();
                match existing_default_updated_at {
                    Some(default_updated_at) if default_updated_at >= updated_at => {
                        // default 那行更新更近(或一样新), 保留它, 丢弃这行重复数据
                        conn.execute("DELETE FROM vocab WHERE key = ?1", params![old_key])
                            .map_err(|e| format!("迁移 v28 删除失败: {e}"))?;
                    }
                    Some(_) => {
                        // 这行(非 default)比 default 那行更新, 让这行取代 default 那行
                        conn.execute("DELETE FROM vocab WHERE key = ?1", params![new_key])
                            .map_err(|e| format!("迁移 v28 删除失败: {e}"))?;
                        conn.execute(
                            "UPDATE vocab SET key = ?1, profile_id = 'default' WHERE key = ?2",
                            params![new_key, old_key],
                        )
                        .map_err(|e| format!("迁移 v28 归并失败: {e}"))?;
                    }
                    None => {
                        // default 下没有这个词, 直接把这行搬过去
                        conn.execute(
                            "UPDATE vocab SET key = ?1, profile_id = 'default' WHERE key = ?2",
                            params![new_key, old_key],
                        )
                        .map_err(|e| format!("迁移 v28 归并失败: {e}"))?;
                    }
                }
            }
            conn.execute(
                    "INSERT INTO schema_migrations (version, applied_at) VALUES (28, strftime('%s','now')*1000)",
                    [],
                )
                .map_err(|e| format!("迁移 v28 失败: {e}"))?;
            Ok(())
        })();
        match result {
            Ok(()) => conn
                .execute_batch("COMMIT;")
                .map_err(|e| format!("迁移 v28 提交失败: {e}"))?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(format!("迁移 v28 失败: {e}"));
            }
        }
    }
    // v29 (K26, 2026-08-14, 用户拍板"带日期时间的书签"): reading_state.bookmarks 每章
    // 数组的元素从纯句下标 number 升级成 {i, at}(创建时间 ms)——v26 只解决了"按章分组
    // 不互相覆盖", 没有记录"这条书签是什么时候标的", 面板列多条书签时分不清先后。老行
    // 没有单条书签级别的时间戳, at 用该行的 updated_at 兜底(不是真实创建时间, 是"至少
    // 不是 0/未知"的最佳近似); 已经是 {i,at} 对象的行原样跳过 (幂等, 防止迁移重跑二次包裹)。
    Ok(())
}

fn part_3(conn: &Connection, version: i64) -> Result<(), String> {
    if version < 29 {
        conn.execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| format!("迁移 v29 开始失败: {e}"))?;
        let result = (|| -> Result<(), String> {
            let rows: Vec<(String, String, String, i64)> = {
                let mut stmt = conn
                    .prepare("SELECT user_id, book_key, bookmarks, updated_at FROM reading_state")
                    .map_err(|e| format!("迁移 v29 读取失败: {e}"))?;
                let mapped = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                    .map_err(|e| format!("迁移 v29 读取失败: {e}"))?;
                mapped
                    .collect::<Result<Vec<_>, rusqlite::Error>>()
                    .map_err(|e| format!("迁移 v29 读取失败: {e}"))?
            };
            for (user_id, book_key, bm_text, updated_at) in rows {
                let parsed: serde_json::Value = serde_json::from_str(&bm_text)
                    .unwrap_or(serde_json::Value::Object(Default::default()));
                if let serde_json::Value::Object(chapters) = parsed {
                    let mut changed = false;
                    let mut new_obj = serde_json::Map::new();
                    for (chapter, arr_val) in chapters {
                        if let serde_json::Value::Array(arr) = arr_val {
                            let new_arr: Vec<serde_json::Value> = arr
                                .iter()
                                .map(|v| {
                                    if let Some(n) = v.as_i64() {
                                        changed = true;
                                        serde_json::json!({"i": n, "at": updated_at})
                                    } else {
                                        v.clone() // 已是 {i,at} 对象 → 原样保留 (幂等)
                                    }
                                })
                                .collect();
                            new_obj.insert(chapter, serde_json::Value::Array(new_arr));
                        } else {
                            new_obj.insert(chapter, arr_val);
                        }
                    }
                    if changed {
                        let new_text = serde_json::Value::Object(new_obj).to_string();
                        conn.execute(
                                "UPDATE reading_state SET bookmarks = ?1 WHERE user_id = ?2 AND book_key = ?3",
                                params![new_text, user_id, book_key],
                            )
                            .map_err(|e| format!("迁移 v29 写入失败: {e}"))?;
                    }
                }
            }
            conn.execute(
                    "INSERT INTO schema_migrations (version, applied_at) VALUES (29, strftime('%s','now')*1000)",
                    [],
                )
                .map_err(|e| format!("迁移 v29 失败: {e}"))?;
            Ok(())
        })();
        match result {
            Ok(()) => conn
                .execute_batch("COMMIT;")
                .map_err(|e| format!("迁移 v29 提交失败: {e}"))?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(format!("迁移 v29 失败: {e}"));
            }
        }
    }
    // v30 (K33, 2026-08-16, 用户拍板"讲解深度分档不够, 要能调字数和触发门槛"):
    // profiles 表加 explain_max_chars(讲解字数上限, 替代硬编码提示词里的"讲得
    // 啰嗦一点没关系") + explain_min_sentence_chars(讲解触发门槛, 原文太短的
    // 句子直接跳过不讲解)。只加列, 不回填(旧行取列默认值即可, 等价旧行为的
    // 近似——旧默认没有字数上限概念, 150 是新选的一个合理默认值, 不是"还原
    // 旧行为", 已在 Profile::default() 的注释里说明)。
    if version < 30 {
        // 幂等判据(区别于其它 ALTER TABLE 迁移的必要性, 不是随手加的防御代码):
        // 本文件里"撤旧版本重跑"的测试套路是 open 一次(走完整 v1→v30 链子,
        // profiles 表已经有这两列了)→ 删 schema_migrations 里某几个版本号 →
        // 在同一个物理文件上再 open 一次触发重跑。如果被删的版本号里包含 30
        // (7 处已有测试都会删, 因为它们要连带撤到 v30 之前), v30 就会在同一张
        // 已经有这两列的表上再跑一次 ALTER TABLE ADD COLUMN, 直接报
        // "duplicate column name" 崩溃(实测复现过, 不是假设)。用
        // pragma_table_info 查列是否已存在来判断要不要真的执行 ALTER, 但
        // schema_migrations 的记账行始终写, 保证 version 判断本身不受影响。
        let has_column: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('profiles') WHERE name='explain_max_chars'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if has_column == 0 {
            conn.execute_batch(
                    "ALTER TABLE profiles ADD COLUMN explain_max_chars INTEGER NOT NULL DEFAULT 150;
                    ALTER TABLE profiles ADD COLUMN explain_min_sentence_chars INTEGER NOT NULL DEFAULT 0;
                    ",
                )
                .map_err(|e| format!("迁移 v30 失败: {e}"))?;
        }
        conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (30, strftime('%s','now')*1000)",
                [],
            )
            .map_err(|e| format!("迁移 v30 失败: {e}"))?;
    }
    // v31 (2026-08-18, 从 8/18 跑批观察里发现): 回填 batches.total_books。
    // batch_start_prep 在 batch_id 不在表里时会自动建批次(R6-1 兜底), 硬编码
    // total_books: 0 且入队后从不回填 —— 实测库里**所有** 10 个批次都是 0,
    // 备料台组头因此一直显示「0 本书」。代码侧的回填已经在同一批改动里修了,
    // 但那只对**新建**的批次生效, 历史批次行不会自己变好, 而用户重跑复用的正是
    // 这些老行。这里按 jobs.batch_id 数一遍回填。
    //
    // 只回填 total_books = 0 的行: 非 0 的行是 batch_import 正常路径建的, 它的
    // total_books 是"计划处理多少本", 可能大于当前 jobs 表里还剩几条(用户删过
    // 任务), 覆盖掉会把用户的删除动作抹平。
    //
    // 不动 batches.status: 那是 update_progress 的职责(同批改动已修了它在
    // total_books=0 时恒判 completed 的 bug), 迁移不该越界替它算状态。
    Ok(())
}
