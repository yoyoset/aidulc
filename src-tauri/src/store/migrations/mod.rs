//! store/migrations/mod.rs —— SQLite 顺序迁移调度表 (v1 ~ v43)

use rusqlite::{params, Connection};

mod v01_v17;
mod v18_v20;
mod v21_v29;
mod v30_v39;
mod v40_v43;

pub fn copy_pack_dir(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_pack_dir(&from, &to)?;
        } else {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// v41 起多个迁移需要判断列/表是否已存在 —— 迁移测试会把 schema_migrations 回退
/// 到旧版本再重跑, 所以每一步都必须幂等 (SQLite 没有 ADD COLUMN IF NOT EXISTS)。
pub fn has_column(conn: &Connection, table: &str, name: &str) -> bool {
    conn.query_row(
        &format!("SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name = ?1"),
        params![name],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n > 0)
    .unwrap_or(false)
}

pub(super) fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
        params![table],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n > 0)
    .unwrap_or(false)
}

pub(super) fn add_column(
    conn: &Connection,
    table: &str,
    name: &str,
    decl: &str,
) -> Result<(), String> {
    if has_column(conn, table, name) {
        return Ok(());
    }
    conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {name} {decl}"), [])
        .map(|_| ())
        .map_err(|e| format!("迁移 v41 加 {table}.{name} 失败: {e}"))
}

pub(super) fn dir_size_bytes(path: &std::path::Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(path) else {
        return 0;
    };
    rd.flatten()
        .map(|e| {
            let p = e.path();
            match e.metadata() {
                Ok(m) if m.is_dir() => dir_size_bytes(&p),
                Ok(m) => m.len(),
                Err(_) => 0,
            }
        })
        .sum()
}

pub fn run_all(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );",
    )
    .map_err(|e| format!("建版本表失败: {e}"))?;
    let version: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    v01_v17::run(conn, version)?;
    v18_v20::run(conn, version)?;
    v21_v29::run(conn, version)?;
    v30_v39::run(conn, version)?;
    v40_v43::run(conn, version)?;
    Ok(())
}
