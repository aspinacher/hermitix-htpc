//! 本地缓存（SQLite）：记住上次发现的服务端，下次启动免扫描秒连。

use rusqlite::{params, Connection};

const TABLE: &str = "CREATE TABLE IF NOT EXISTS cfg (key TEXT PRIMARY KEY, value TEXT)";
const LAST_SERVER: &str = "last_server";

/// 数据目录回退链：LOCALAPPDATA → USERPROFILE → exe 同级（沙箱/精简环境下 env 可能被清空）
pub(crate) fn data_dir() -> Option<String> {
    let base = std::env::var("LOCALAPPDATA")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_string_lossy().to_string()))
                .unwrap_or_else(|| ".".to_string())
        });
    let dir = format!("{}\\hermitix-media", base);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// 打开本地缓存库（data_dir()/cache.db）
fn open() -> Option<Connection> {
    let dir = data_dir()?;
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

/// 通用偏好读写（lang/theme 等小配置项，B5/U1/U2 持久化）
pub fn set_pref(key: &str, value: &str) {
    if let Some(conn) = open() {
        let _ = conn.execute(
            "INSERT OR REPLACE INTO cfg (key, value) VALUES (?1, ?2)",
            params![key, value],
        );
    }
}

pub fn get_pref(key: &str) -> Option<String> {
    let conn = open()?;
    conn.query_row(
        "SELECT value FROM cfg WHERE key = ?1",
        params![key],
        |row| row.get::<_, String>(0),
    )
    .ok()
}