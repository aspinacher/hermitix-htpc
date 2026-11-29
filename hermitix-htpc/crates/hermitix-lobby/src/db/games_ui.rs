//! 游戏库查询层（E9）：列表、筛选、收藏、最近游玩、来源标签。
use sqlx::SqlitePool;

#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct GameListRow {
    pub item_id: String,
    pub external_id: String,
    pub game_id: Option<String>,
    pub title: String,
    pub source_kind: String,
    pub source_display: String,
    pub is_favorite: bool,
    pub last_played: Option<String>,
    pub play_count: i64,
    pub total_duration: i64,
    pub added_at: String,
}

/// 查询游戏库列表（含来源类型、收藏状态、游玩次数）。
///
/// 修因（lobby 打磨轮 D13）：旧实现 `sql.push_str(&format!(" AND ls.kind = '{}'", sf))`
/// 与 `format!(" ORDER BY li.title LIMIT {}", limit)` 把值裸拼进 SQL——违反全域
/// bind 约定（本函数为全库唯一 format! 裸拼处），来源过滤值含单引号即语法错/注入面。
/// 现改为 SQL 结构动态拼接、值全部参数绑定（位置序 = SQL 文本中 `?` 出现序）。
pub async fn list_games(
    pool: &SqlitePool,
    source_filter: Option<&str>,
    favorite_only: bool,
    limit: i64,
) -> Result<Vec<GameListRow>, sqlx::Error> {
    let mut sql = String::from(
        "SELECT li.id AS item_id, li.external_id, li.game_id, li.title, \
         COALESCE(ls.kind, 'local') AS source_kind, \
         COALESCE(ls.display_name, '') AS source_display, \
         CASE WHEN f.id IS NOT NULL THEN 1 ELSE 0 END AS is_favorite, \
         COALESCE((SELECT MAX(ps.started_at) FROM play_sessions ps WHERE ps.item_id = li.id), '') AS last_played, \
         COALESCE((SELECT COUNT(*) FROM play_sessions ps WHERE ps.item_id = li.id), 0) AS play_count, \
         COALESCE((SELECT SUM(ps.duration_secs) FROM play_sessions ps WHERE ps.item_id = li.id), 0) AS total_duration, \
         COALESCE(li.updated_at, '') AS added_at \
         FROM library_items li \
         LEFT JOIN library_sources ls ON ls.id = li.source_id \
         LEFT JOIN favorites f ON f.game_id = li.game_id \
         LEFT JOIN games g ON g.id = li.game_id \
         WHERE li.deleted = 0"
    );
    if source_filter.is_some() {
        sql.push_str(" AND ls.kind = ?");
    }
    if favorite_only {
        sql.push_str(" AND f.id IS NOT NULL");
    }
    sql.push_str(" ORDER BY li.title LIMIT ?");
    let mut q = sqlx::query_as::<_, GameListRow>(&sql);
    if let Some(sf) = source_filter {
        q = q.bind(sf);
    }
    q.bind(limit).fetch_all(pool).await
}

/// 单条目会话历史（E9-T03 详情页）：item 维度、started_at 倒序、限量。
/// ended_at/duration 可空或 0（进行中会话）。
#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct SessionRow {
    pub id: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub duration_secs: i64,
}

pub async fn sessions_for_item(
    pool: &SqlitePool,
    item_id: &str,
    limit: i64,
) -> Result<Vec<SessionRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, started_at, ended_at, duration_secs FROM play_sessions \
         WHERE item_id = ? AND deleted = 0 ORDER BY started_at DESC LIMIT ?",
    )
    .bind(item_id)
    .bind(limit)
    .fetch_all(pool)
    .await
}
/// 切换收藏。
pub async fn toggle_favorite(
    pool: &SqlitePool,
    user_id: &str,
    game_id: &str,
) -> Result<bool, sqlx::Error> {
    let existing: Option<(String,)> =
        sqlx::query_as("SELECT id FROM favorites WHERE user_id = ? AND game_id = ?")
            .bind(user_id)
            .bind(game_id)
            .fetch_optional(pool)
            .await?;
    if existing.is_some() {
        sqlx::query("DELETE FROM favorites WHERE user_id = ? AND game_id = ?")
            .bind(user_id)
            .bind(game_id)
            .execute(pool)
            .await?;
        Ok(false)
    } else {
        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO favorites(id, user_id, game_id) VALUES(?,?,?)")
            .bind(&id)
            .bind(user_id)
            .bind(game_id)
            .execute(pool)
            .await?;
        Ok(true)
    }
}

/// 游戏总数。
pub async fn game_count(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM library_items WHERE deleted = 0")
        .fetch_one(pool)
        .await?;
    Ok(count)
}

/// 由 ROM 路径反查 library_items.id（模拟器页直启时关联游玩记录）。
pub async fn find_item_id_by_rom_path(
    pool: &SqlitePool,
    path: &str,
) -> Result<Option<String>, sqlx::Error> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT item_id FROM rom_files WHERE path = ? LIMIT 1")
            .bind(path)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|r| r.0))
}

/// 游玩时长统计汇总。
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaytimeStats {
    pub total_games: i64,
    pub total_secs: i64,
    pub sessions: i64,
    /// 最常玩 Top N（标题, 秒数）
    pub top: Vec<(String, i64)>,
    /// 近 N 天（日期 YYYY-MM-DD, 秒数），按日期升序
    pub recent_days: Vec<(String, i64)>,
}

/// 汇总统计：总数/总时长/会话数 + Top5 + 近 7 天。
pub async fn playtime_stats(pool: &SqlitePool) -> Result<PlaytimeStats, sqlx::Error> {
    let (total_games,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM library_items WHERE deleted = 0")
            .fetch_one(pool)
            .await?;

    let totals: Option<(i64, i64)> = sqlx::query_as(
        "SELECT COALESCE(SUM(duration_secs), 0), COUNT(*) FROM play_sessions WHERE deleted = 0",
    )
    .fetch_optional(pool)
    .await?
    .map(|(s, c): (i64, i64)| (s, c));
    let (total_secs, sessions) = totals.unwrap_or((0, 0));

    let top: Vec<(String, i64)> = sqlx::query_as(
        "SELECT COALESCE(i.title, '(未知)') AS t, COALESCE(SUM(ps.duration_secs), 0) AS s \
         FROM play_sessions ps LEFT JOIN library_items i ON i.id = ps.item_id \
         WHERE ps.deleted = 0 AND ps.item_id <> '' \
         GROUP BY ps.item_id ORDER BY s DESC LIMIT 5",
    )
    .fetch_all(pool)
    .await?;

    let recent_days: Vec<(String, i64)> = sqlx::query_as(
        "SELECT substr(started_at, 1, 10) AS d, COALESCE(SUM(duration_secs), 0) AS s \
         FROM play_sessions WHERE deleted = 0 \
         GROUP BY d HAVING d <> '' ORDER BY d ASC LIMIT 7",
    )
    .fetch_all(pool)
    .await?;

    Ok(PlaytimeStats {
        total_games,
        total_secs,
        sessions,
        top,
        recent_days,
    })
}

/// Steam 伪来源固定 ID（本机唯一）。
pub const STEAM_SOURCE_ID: &str = "src-steam";

/// 确保 Steam 库来源存在（幂等）。
pub async fn ensure_steam_source(pool: &SqlitePool) -> Result<String, sqlx::Error> {
    sqlx::query("INSERT OR IGNORE INTO library_sources(id, device_id, kind, display_name, config, created_at) VALUES(?, 'self', 'steam', 'Steam', '{}', strftime('%Y-%m-%dT%H:%M:%fZ','now'))")
        .bind(STEAM_SOURCE_ID)
        .execute(pool)
        .await?;
    Ok(String::from(STEAM_SOURCE_ID))
}

/// Steam 游戏本机物化：games + game_identities + library_items 三表幂等 upsert。
/// 返回 library_items.id。game_id 由 appid 确定性派生（跨设备稳定，利于同步去重）。
pub async fn upsert_steam_game(
    pool: &SqlitePool,
    appid: &str,
    name: &str,
) -> Result<String, sqlx::Error> {
    ensure_steam_source(pool).await?;
    let game_id = format!("steam-{appid}");
    let normalized = name.to_lowercase();

    sqlx::query("INSERT INTO games(id, title, normalized_title, version, updated_at) VALUES(?, ?, ?, 1, strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(id) DO UPDATE SET title = excluded.title, normalized_title = excluded.normalized_title, version = version + 1, updated_at = excluded.updated_at")
        .bind(&game_id)
        .bind(name)
        .bind(&normalized)
        .execute(pool)
        .await?;

    sqlx::query("INSERT OR IGNORE INTO game_identities(id, game_id, source_type, external_id, version, updated_at) VALUES(?, ?, 'steam', ?, 1, strftime('%Y-%m-%dT%H:%M:%fZ','now'))")
        .bind(format!("ident-steam-{appid}"))
        .bind(&game_id)
        .bind(appid)
        .execute(pool)
        .await?;

    sqlx::query("INSERT INTO library_items(id, source_id, game_id, external_id, title, installed, last_seen_at, version, updated_at) VALUES(?, ?, ?, ?, ?, 1, strftime('%Y-%m-%dT%H:%M:%fZ','now'), 1, strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT(source_id, external_id) DO UPDATE SET game_id = excluded.game_id, title = excluded.title, last_seen_at = excluded.last_seen_at, version = version + 1, updated_at = excluded.updated_at")
        .bind(format!("item-steam-{appid}"))
        .bind(STEAM_SOURCE_ID)
        .bind(&game_id)
        .bind(appid)
        .bind(name)
        .execute(pool)
        .await?;

    Ok(format!("item-steam-{appid}"))
}

/// 本地封面候选（与 ROM 同目录，按优先级）：<stem>.png → <stem>.jpg → folder.jpg → folder.png。
pub fn local_cover_candidates(rom_path: &str) -> Vec<std::path::PathBuf> {
    let rom = std::path::Path::new(rom_path);
    let Some(dir) = rom.parent() else {
        return Vec::new();
    };
    let stem = rom
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if stem.is_empty() {
        return Vec::new();
    }
    vec![
        dir.join(format!("{stem}.png")),
        dir.join(format!("{stem}.jpg")),
        dir.join("folder.jpg"),
        dir.join("folder.png"),
    ]
}

/// 探测第一个存在的本地封面（零网络零 key，EmulationStation 风格约定）。
pub fn local_cover_for_rom(rom_path: &str) -> Option<String> {
    local_cover_candidates(rom_path)
        .into_iter()
        .find(|p| p.exists())
        .map(|p| p.to_string_lossy().to_string())
}

/// 按 item 反查 ROM 路径（取首个）。
pub async fn rom_path_for_item(
    pool: &sqlx::SqlitePool,
    item_id: &str,
) -> Result<Option<String>, sqlx::Error> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT path FROM rom_files WHERE item_id = ? ORDER BY id LIMIT 1")
            .bind(item_id)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|r| r.0))
}
// ===== 游戏资料（目录中心 C3a/C3b：详情编辑、上传到服务端）=====

/// 游戏资料行（编辑弹窗预填 / 上传目录条目）。
#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct GameProfileRow {
    pub id: String,
    pub title: String,
    pub summary: Option<String>,
    pub release_date: Option<String>,
    pub cover_url: Option<String>,
    pub rating: Option<f64>,
}

/// 单游戏资料（未删除）。
pub async fn get_game_profile(
    pool: &SqlitePool,
    game_id: &str,
) -> Result<Option<GameProfileRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, title, summary, release_date, cover_url, rating FROM games WHERE id = ? AND deleted = 0",
    )
    .bind(game_id)
    .fetch_optional(pool)
    .await
}

/// 待上传目录条目：库内条目聚合到游戏行（去重、按标题排序）。
pub async fn list_uploadable_games(pool: &SqlitePool) -> Result<Vec<GameProfileRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT g.id, g.title, g.summary, g.release_date, g.cover_url, g.rating FROM library_items li \
         JOIN games g ON g.id = li.game_id \
         WHERE li.deleted = 0 AND li.game_id IS NOT NULL AND g.deleted = 0 \
         GROUP BY g.id ORDER BY g.title",
    )
    .fetch_all(pool)
    .await
}

// ===== 标签（T-E9-04；本地表 tags/game_tags 见 migrations/sqlite/0002_sync.sql）=====

#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TagRow {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
}

/// 全量标签（未删除，按名称）。
pub async fn list_tags(pool: &SqlitePool) -> Result<Vec<TagRow>, sqlx::Error> {
    sqlx::query_as("SELECT id, name, color FROM tags WHERE deleted = 0 ORDER BY name")
        .fetch_all(pool)
        .await
}

/// 单游戏标签（JOIN game_tags，未删除，按名称）。
pub async fn tags_for_game(pool: &SqlitePool, game_id: &str) -> Result<Vec<TagRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT t.id, t.name, t.color FROM tags t JOIN game_tags gt ON gt.tag_id = t.id \
         WHERE gt.game_id = ? AND t.deleted = 0 ORDER BY t.name",
    )
    .bind(game_id)
    .fetch_all(pool)
    .await
}

/// 新建或复用同名标签（返回 id；版本自增供同步）。color 传 None 表示不改动已有颜色。
pub async fn upsert_tag(
    pool: &SqlitePool,
    name: &str,
    color: Option<&str>,
) -> Result<String, sqlx::Error> {
    let existing: Option<(String,)> =
        sqlx::query_as("SELECT id FROM tags WHERE name = ? AND deleted = 0")
            .bind(name)
            .fetch_optional(pool)
            .await?;
    if let Some((id,)) = existing {
        sqlx::query("UPDATE tags SET color = COALESCE(?, color), version = version + 1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ?")
            .bind(color)
            .bind(&id)
            .execute(pool)
            .await?;
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO tags(id, user_id, name, color, version, updated_at, deleted) VALUES(?, 'local', ?, ?, 1, strftime('%Y-%m-%dT%H:%M:%fZ','now'), 0)")
        .bind(&id)
        .bind(name)
        .bind(color)
        .execute(pool)
        .await?;
    Ok(id)
}

/// 重命名/着色标签（版本自增；name 唯一性由 UI 层拦截重复名）。
pub async fn rename_tag(
    pool: &SqlitePool,
    tag_id: &str,
    name: &str,
    color: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE tags SET name = ?, color = ?, version = version + 1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ?")
        .bind(name)
        .bind(color)
        .bind(tag_id)
        .execute(pool)
        .await?;
    Ok(())
}
/// 软删标签并清理本地关联（远端按 id 软删同步）。
pub async fn delete_tag(pool: &SqlitePool, tag_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE tags SET deleted = 1, version = version + 1, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ?")
        .bind(tag_id)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM game_tags WHERE tag_id = ?")
        .bind(tag_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// 设置单游戏标签集合（事务：先清后插；空集合 = 清空）。
pub async fn set_game_tags(
    pool: &SqlitePool,
    game_id: &str,
    tag_ids: &[String],
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM game_tags WHERE game_id = ?")
        .bind(game_id)
        .execute(&mut *tx)
        .await?;
    for tid in tag_ids {
        sqlx::query("INSERT OR IGNORE INTO game_tags(game_id, tag_id) VALUES(?, ?)")
            .bind(game_id)
            .bind(tid)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

/// 全库 游戏→标签名 映射（库页标签筛选用；一次查完，避免 N+1）。
pub async fn game_tag_map(
    pool: &SqlitePool,
) -> Result<std::collections::HashMap<String, Vec<String>>, sqlx::Error> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT gt.game_id, t.name FROM game_tags gt JOIN tags t ON t.id = gt.tag_id \
         WHERE t.deleted = 0 ORDER BY t.name",
    )
    .fetch_all(pool)
    .await?;
    let mut map: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for (gid, name) in rows {
        map.entry(gid).or_default().push(name);
    }
    Ok(map)
}
