//! The database. Changes must be additive (new tables or columns only).
use rusqlite::Connection;

use crate::config;

pub const SCHEMA: &str = include_str!("schema.sql");

pub fn connect() -> rusqlite::Result<Connection> {
    let conn = Connection::open(&*config::DB_PATH)?;
    conn.busy_timeout(std::time::Duration::from_secs(15))?;
    conn.execute_batch("PRAGMA foreign_keys = ON")?;
    Ok(conn)
}

pub fn init_db() -> Result<(), String> {
    let wrong = |p: rusqlite::Error| p.to_string();
    let _ = std::fs::create_dir_all(&*config::DATA_DIR);
    let conn = connect().map_err(wrong)?;
    conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())).map_err(wrong)?;
    conn.execute_batch(SCHEMA).map_err(wrong)
}
