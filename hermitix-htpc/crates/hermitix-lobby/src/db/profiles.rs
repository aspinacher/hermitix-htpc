//! 模拟器档案与游玩记录数据访问（T-E6-01/04）。
use sqlx::SqlitePool;

#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ProfileRow {
    pub id: String,
    pub name: String,
    pub system_name: String,
    pub os: String,
    pub executable_path: Option<String>,
    pub args_template: String,
    pub rom_extensions: String,
    pub launch_mode: String,
}

pub async fn list_profiles(pool: &SqlitePool) -> Result<Vec<ProfileRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, system_name, os, executable_path, args_template, rom_extensions, launch_mode FROM emulator_profiles WHERE is_template = 0 ORDER BY name",
    )
    .fetch_all(pool)
    .await
}

/// 新增模拟器档案。参数保持与 emulator_profiles 服务端列序一致的扁平签名
/// （M 批次 db 行映射惯例，调用点唯一），为 lint `too_many_arguments` 带因豁免、
/// 不引入结构体破坏调用面。
#[allow(clippy::too_many_arguments)]
pub async fn add_profile(
    pool: &SqlitePool,
    name: &str,
    system: &str,
    os: &str,
    exe: &str,
    args_template: &str,
    rom_extensions: &str,
    launch_mode: &str,
) -> Result<String, sqlx::Error> {
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO emulator_profiles(id, name, system_name, os, scope, executable_path, args_template, rom_extensions, launch_mode, is_template, created_at, updated_at) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(name)
    .bind(system)
    .bind(os)
    .bind("native")
    .bind(exe)
    .bind(args_template)
    .bind(rom_extensions)
    .bind(launch_mode)
    .bind(false)
    .bind(now())
    .bind(now())
    .execute(pool)
    .await?;
    Ok(id)
}

pub async fn update_profile(
    pool: &SqlitePool,
    id: &str,
    name: &str,
    system: &str,
    exe: &str,
    args_template: &str,
    rom_extensions: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE emulator_profiles SET name = ?, system_name = ?, executable_path = ?, args_template = ?, rom_extensions = ?, updated_at = ? WHERE id = ?")
        .bind(name)
        .bind(system)
        .bind(exe)
        .bind(args_template)
        .bind(rom_extensions)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_profile(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM core_mappings WHERE profile_id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM emulator_profiles WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// 开始游玩会话（T-E6-04）。
pub async fn start_session(
    pool: &SqlitePool,
    item_id: &str,
    device_id: &str,
) -> Result<String, sqlx::Error> {
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO play_sessions(id, item_id, device_id, started_at, duration_secs) VALUES(?,?,?,strftime('%Y-%m-%dT%H:%M:%fZ','now'),0)")
        .bind(&id)
        .bind(item_id)
        .bind(device_id)
        .execute(pool)
        .await?;
    Ok(id)
}

/// 结束游玩会话：记录时长。
pub async fn end_session(
    pool: &SqlitePool,
    session_id: &str,
    duration_secs: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE play_sessions SET ended_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), duration_secs = ? WHERE id = ?")
        .bind(duration_secs)
        .bind(session_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// 最近游玩（联 library_items 取标题）。
#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct RecentSessionRow {
    pub session_id: String,
    pub title: String,
    pub started_at: String,
    pub duration_secs: i64,
}

pub async fn recent_sessions(
    pool: &SqlitePool,
    limit: i64,
) -> Result<Vec<RecentSessionRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT p.id AS session_id, COALESCE(i.title, '(未知)') AS title, p.started_at AS started_at, p.duration_secs AS duration_secs FROM play_sessions p LEFT JOIN library_items i ON i.id = p.item_id WHERE p.deleted = 0 ORDER BY p.started_at DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
}

fn now() -> String {
    format!(
        "{:?}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
    )
}
