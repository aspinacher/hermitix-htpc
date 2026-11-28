//! 库来源与扫描落库（T-E5-01/02/03/04）。
use crate::db::connect;
use sqlx::SqlitePool;

#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct SourceRow {
    pub id: i64,
    pub kind: String,
    pub display_name: String,
    pub config: String,
    pub last_scan_at: Option<String>,
}

/// WAL + busy_timeout：多连接并发（DbActor / 扫描线程 / 同步引擎）。
pub async fn connect_wal(url: &str) -> Result<SqlitePool, sqlx::Error> {
    let pool = connect(url).await?;
    sqlx::query("PRAGMA journal_mode=WAL")
        .execute(&pool)
        .await?;
    sqlx::query("PRAGMA busy_timeout=5000")
        .execute(&pool)
        .await?;
    Ok(pool)
}

pub async fn add_source(
    pool: &SqlitePool,
    kind: &str,
    display_name: &str,
    config_json: &str,
) -> Result<String, sqlx::Error> {
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO library_sources(id, device_id, kind, display_name, config, created_at) VALUES(?,?,?,?,?,?)")
        .bind(&id)
        .bind("self")
        .bind(kind)
        .bind(display_name)
        .bind(config_json)
        .bind(now())
        .execute(pool)
        .await?;
    Ok(id)
}

pub async fn list_sources(pool: &SqlitePool) -> Result<Vec<SourceRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, kind, display_name, config, last_scan_at FROM library_sources ORDER BY created_at",
    )
    .fetch_all(pool)
    .await
}

pub async fn delete_source(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM library_sources WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    sqlx::query(
        "DELETE FROM rom_files WHERE item_id IN (SELECT id FROM library_items WHERE source_id = ?)",
    )
    .bind(id)
    .execute(pool)
    .await?;
    sqlx::query("DELETE FROM library_items WHERE source_id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// 扫描落库结果。
#[derive(Debug, Default, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedScan {
    pub added_roms: usize,
    pub updated_roms: usize,
    pub removed_roms: usize,
    pub unchanged: usize,
    pub new_items: Vec<NewItem>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewItem {
    pub item_id: String,
    pub title: String,
    pub normalized_title: String,
}

pub struct ScanFileInput {
    pub path: String,
    pub size: i64,
    pub mtime: i64,
    pub crc32: Option<i64>,
    pub ext: String,
    pub title: String,
    pub normalized_title: String,
}

/// 应用扫描结果（增量）：新增/更新 rom_files，按 normalized_title 归并 library_items，移除缺失文件。
pub async fn apply_scan(
    pool: &SqlitePool,
    source_id: &str,
    files: &[ScanFileInput],
) -> Result<AppliedScan, sqlx::Error> {
    let mut stat = AppliedScan::default();

    // 现有文件集合
    let existing: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT path, mtime, size FROM rom_files WHERE item_id IN (SELECT id FROM library_items WHERE source_id = ?)",
    )
    .bind(source_id)
    .fetch_all(pool)
    .await?;
    let mut existing_map = std::collections::HashMap::new();
    for (path, mtime, size) in existing {
        existing_map.insert(path, (mtime, size));
    }

    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for f in files {
        seen.insert(f.path.clone());
        if let Some((mtime, size)) = existing_map.get(&f.path) {
            if *mtime == f.mtime && *size == f.size {
                stat.unchanged += 1;
                continue;
            }
        }
        // 归并 item
        let item_id: Option<(String,)> =
            sqlx::query_as("SELECT id FROM library_items WHERE source_id = ? AND external_id = ?")
                .bind(source_id)
                .bind(&f.normalized_title)
                .fetch_optional(pool)
                .await?;
        let item_id = match item_id {
            Some((id,)) => id,
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                sqlx::query("INSERT INTO library_items(id, source_id, external_id, title, installed, version, updated_at) VALUES(?,?,?,?,NULL,1,?)")
                    .bind(&id)
                    .bind(source_id)
                    .bind(&f.normalized_title)
                    .bind(&f.title)
                    .bind(now())
                    .execute(pool)
                    .await?;
                stat.new_items.push(NewItem {
                    item_id: id.clone(),
                    title: f.title.clone(),
                    normalized_title: f.normalized_title.clone(),
                });
                id
            }
        };
        if existing_map.contains_key(&f.path) {
            sqlx::query("UPDATE rom_files SET mtime = ?, size = ?, crc32 = ?, item_id = ? WHERE path = ? AND item_id IN (SELECT id FROM library_items WHERE source_id = ?)")
                .bind(f.mtime)
                .bind(f.size)
                .bind(f.crc32)
                .bind(&item_id)
                .bind(&f.path)
                .bind(source_id)
                .execute(pool)
                .await?;
            stat.updated_roms += 1;
        } else {
            sqlx::query("INSERT INTO rom_files(id, item_id, path, format, size, mtime, crc32) VALUES(?,?,?,?,?,?,?)")
                .bind(uuid::Uuid::new_v4().to_string())
                .bind(&item_id)
                .bind(&f.path)
                .bind(&f.ext)
                .bind(f.size)
                .bind(f.mtime)
                .bind(f.crc32)
                .execute(pool)
                .await?;
            stat.added_roms += 1;
        }
    }

    // 移除缺失文件及其空 item
    for (path, _meta) in &existing_map {
        if !seen.contains(path) {
            let item: Option<(String,)> = sqlx::query_as(
                "SELECT item_id FROM rom_files WHERE path = ? AND item_id IN (SELECT id FROM library_items WHERE source_id = ?)",
            )
            .bind(path)
            .bind(source_id)
            .fetch_optional(pool)
            .await?;
            sqlx::query("DELETE FROM rom_files WHERE path = ? AND item_id IN (SELECT id FROM library_items WHERE source_id = ?)")
                .bind(path)
                .bind(source_id)
                .execute(pool)
                .await?;
            stat.removed_roms += 1;
            if let Some((item_id,)) = item {
                let left: (i64,) =
                    sqlx::query_as("SELECT COUNT(*) FROM rom_files WHERE item_id = ?")
                        .bind(&item_id)
                        .fetch_one(pool)
                        .await?;
                if left.0 == 0 {
                    sqlx::query("DELETE FROM library_items WHERE id = ?")
                        .bind(&item_id)
                        .execute(pool)
                        .await?;
                }
            }
        }
    }

    // 更新来源扫描时间
    sqlx::query("UPDATE library_sources SET last_scan_at = ? WHERE id = ?")
        .bind(now())
        .bind(source_id)
        .execute(pool)
        .await?;

    Ok(stat)
}

fn now() -> String {
    format!(
        "{:?}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
    )
}

/// 各来源条目数（来源管理列表显示）
pub async fn source_game_counts(pool: &SqlitePool) -> Result<Vec<(String, i64)>, sqlx::Error> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT source_id, COUNT(*) FROM library_items WHERE deleted = 0 GROUP BY source_id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}
