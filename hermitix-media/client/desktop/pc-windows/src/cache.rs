//! 本地缓存（SQLite）：记住上次发现的服务端，下次启动免扫描秒连。

use rusqlite::{params, Connection};

const TABLE: &str = "CREATE TABLE IF NOT EXISTS cfg (key TEXT PRIMARY KEY, value TEXT)";
const LAST_SERVER: &str = "last_server";

/// 打开本地缓存库（%LOCALAPPDATA%\hermitix-media\cache.db）
fn open() -> Option<Connection> {
    let base = std::env::var("LOCALAPPDATA")
        .unwrap_or_else(|_| ".".to_string());
    let dir = format!("{}\\hermitix-media", base);
    if std::fs::create_dir_all(&dir).is_err() {
        return None;
    }
    let conn = Connection::open(format!("{}\\cache.db", dir)).ok()?;
    conn.execute(TABLE, []).ok()?;
    Some(conn)
}

/// 记住服务端地址
pub fn remember_server(url: &str) {
    if let Some(conn) = open() {
        let _ = conn.execute(
            "INSERT OR REPLACE INTO cfg (key, value) VALUES (?1, ?2)",
            params![LAST_SERVER, url],
        );
    }
}

/// 读取上次的服务端地址；没有则返回 None
pub fn last_server() -> Option<String> {
    let conn = open()?;
    conn.query_row(
        "SELECT value FROM cfg WHERE key = ?1",
        params![LAST_SERVER],
        |row| row.get::<_, String>(0),
    )
    .ok()
}

const LAST_TOKEN: &str = "last_token";

/// 记住访问令牌（B2 记住我：重启后自动登录）
pub fn remember_token(token: &str) {
    if let Some(conn) = open() {
        let _ = conn.execute(
            "INSERT OR REPLACE INTO cfg (key, value) VALUES (?1, ?2)",
            params![LAST_TOKEN, token],
        );
    }
}

/// 读取上次的令牌；没有则返回 None
pub fn last_token() -> Option<String> {
    let conn = open()?;
    conn.query_row(
        "SELECT value FROM cfg WHERE key = ?1",
        params![LAST_TOKEN],
        |row| row.get::<_, String>(0),
    )
    .ok()
}

/// 登出：清除令牌
pub fn clear_token() {
    if let Some(conn) = open() {
        let _ = conn.execute("DELETE FROM cfg WHERE key = ?1", params![LAST_TOKEN]);
    }
}