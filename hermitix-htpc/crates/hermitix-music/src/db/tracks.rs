//! music_track_cache 镜像仓储（03 卷 §4.3，迁移 0008）：Track 字段级镜像 + 检索/浏览兜底读口。
//! 定位=缓存镜像（服务端 MySQL+S3=唯一真相）：object_key 走 S3（stream=presign JSON 直链，
//! Range 客户端自理）；duration_seconds 可空（T-MUS-08 扫描不写入恒 NULL）；rating 仅本地兜底列
//! （MUS-04，服务端实体无 rating 字段【04 #17】，不跨 Profile 同步、不入 outbox）；
//! cover_key 本地派生列（T-MUS-07，非投影列、不同步）；favoriteTime/playlistPosition 不落本表
//! （查询带出态 → music_favorites.favorited_at / music_playlist_tracks.position）。
//! D-MUS-01（SEC-02/b011aa6 服务端终裁后）：user_id 私有库读口一律 `user_id=?`
//! 过滤（list_*/search_*/soft_delete 全族；artist/album 无 user_id 列全局共享不适用）；
//! `get_track` 保留为写路径原语（upsert 前置 existing 合并本地派生列），
//! 用户可见读口一律走 `get_track_visible`。
//! upsert=整批单语句多行 INSERT（常量拼头+逐行占位，绝不拼值）；ON CONFLICT(id) 为幂等锚，
//! created_at=服务端 createdAt 镜像随行刷新，fetched_at/updated_at=本地拉取时刻走 TXT_NOW。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

/// music_track_cache 镜像行（fetched_at/updated_at 由 DB TXT_NOW 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct TrackRow {
    pub id: String,
    pub album_id: String,
    /// 服务端归属（D-MUS-01 私有库读口过滤键；SEC-02 后可见读口一律 user_id=?）。
    pub user_id: String,
    /// S3 键（stream=presign JSON 直链，非 206 二进制流；Range 客户端自理）。
    pub object_key: String,
    pub file_size: Option<i64>,
    pub title: String,
    pub track_no: Option<i64>,
    /// 扫描落盘容器后缀（服务端不限定取值域，不开 CHECK 闭集）。
    pub format: String,
    /// 秒非毫秒；扫描不写入恒 NULL（T-MUS-08）。
    pub duration_seconds: Option<i64>,
    pub artist_name: Option<String>,
    pub album_name: Option<String>,
    /// MUS-04 评分本地兜底列（0~5；不跨 Profile 同步、不入 outbox）。
    pub rating: Option<i64>,
    /// 封面 key 本地派生（目录约定 + meta.thumbnails；非投影列、不同步）。
    pub cover_key: Option<String>,
    /// 服务端 createdAt 镜像（随镜像刷新）。
    pub created_at: Option<String>,
    /// 本地 tombstone（服务端软删投影）。
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const UPSERT_HEAD: &str = "INSERT INTO music_track_cache( \
     id, album_id, user_id, object_key, file_size, title, track_no, format, \
     duration_seconds, artist_name, album_name, rating, cover_key, created_at, \
     deleted, deleted_at, fetched_at, updated_at) VALUES";

/// 单行 16 个业务列占位（created_at 走 COALESCE(?, TXT_NOW)：服务端 createdAt 镜像缺省时不落 NULL、\
/// 冲突时保留旧镜像值；fetched_at/updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const UPSERT_ROW: &str =
    "(?,?,?,?,?,?,?,?,?,?,?,?,?, COALESCE(?, strftime('%Y-%m-%dT%H:%M:%fZ','now')),?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const UPSERT_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     album_id = excluded.album_id, user_id = excluded.user_id, \
     object_key = excluded.object_key, file_size = excluded.file_size, \
     title = excluded.title, track_no = excluded.track_no, format = excluded.format, \
     duration_seconds = excluded.duration_seconds, artist_name = excluded.artist_name, \
     album_name = excluded.album_name, rating = excluded.rating, cover_key = excluded.cover_key, \
     created_at = COALESCE(excluded.created_at, created_at), deleted = excluded.deleted, \
     deleted_at = excluded.deleted_at, \
     fetched_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 曲目列投影（fetched_at/updated_at/created_at 之外的读写同构；list/search/by_* 共用）。
const SELECT_COLS: &str = "SELECT id, album_id, user_id, object_key, file_size, title, \
     track_no, format, duration_seconds, artist_name, album_name, rating, cover_key, \
     created_at, deleted, deleted_at FROM music_track_cache";

/// 分页默认 limit（服务端口径同默认 50；03 §4.3 演进注意②）。
pub const DEFAULT_LIMIT: i64 = 50;

/// limit clamp：非正值回退默认 50，其余收敛 1..=500（服务端硬上限，客户端先行收敛省必败往返）。
pub fn clamp_limit(limit: i64) -> i64 {
    if limit <= 0 {
        DEFAULT_LIMIT
    } else {
        limit.clamp(1, 500)
    }
}

/// offset clamp：负值归 0（服务端无负偏移语义）。
pub fn clamp_offset(offset: i64) -> i64 {
    offset.max(0)
}

/// 整批镜像 upsert（服务端刷新语义，created_at 随行镜像刷新，二次执行幂等）。
/// 单语句多行 INSERT：整批一次 execute（原子；executor 只消费一次，
/// &SqlitePool 与 &mut tx 均可传入，兑现 P1 同库同事务红线）。返回影响行数。
pub async fn upsert_tracks<'e, E>(executor: E, rows: &[TrackRow]) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    if rows.is_empty() {
        return Ok(0);
    }
    let mut sql = String::from(UPSERT_HEAD);
    sql.push(' ');
    sql.push_str(UPSERT_ROW);
    for _ in 1..rows.len() {
        sql.push(',');
        sql.push_str(UPSERT_ROW);
    }
    sql.push_str(UPSERT_TAIL);
    let mut q = sqlx::query(&sql);
    for r in rows {
        q = q
            .bind(&r.id)
            .bind(&r.album_id)
            .bind(&r.user_id)
            .bind(&r.object_key)
            .bind(r.file_size)
            .bind(&r.title)
            .bind(r.track_no)
            .bind(&r.format)
            .bind(r.duration_seconds)
            .bind(r.artist_name.as_deref())
            .bind(r.album_name.as_deref())
            .bind(r.rating)
            .bind(r.cover_key.as_deref())
            .bind(r.created_at.as_deref())
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id：「读原行→改字段→upsert 回写」流程的取行口；不存在返 None）。
/// 写路径原语——**无属主过滤**；用户可见读口一律走 `get_track_visible`。
pub async fn get_track<'e, E>(executor: E, id: &str) -> Result<Option<TrackRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<TrackRow> = sqlx::query_as(&format!("{SELECT_COLS} WHERE id = ?"))
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 属主可见读口（单 id：`id = ? AND user_id = ?`；他人曲目 None=不可见，
/// 服务端 SEC-02 404 语义客户端镜像；含 tombstone 行——tombstone 仍属原属主）。
pub async fn get_track_visible<'e, E>(
    executor: E,
    user_id: &str,
    id: &str,
) -> Result<Option<TrackRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<TrackRow> =
        sqlx::query_as(&format!("{SELECT_COLS} WHERE id = ? AND user_id = ?"))
            .bind(id)
            .bind(user_id)
            .fetch_optional(executor)
            .await?;
    Ok(row)
}

/// 曲目分页（排 deleted；updated_at 倒序+ id tiebreak；limit clamp 1..500 默认 50 + offset）。
/// 深翻页 keyset(updated_at,id) 口径（响应无 total，03 §4.3 演进注意②）。
/// D-MUS-01：`user_id=?` 属主过滤（私有库读口；他人曲目不可见）。
pub async fn list_tracks<'e, E>(
    executor: E,
    user_id: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<TrackRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<TrackRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE deleted = 0 AND user_id = ? ORDER BY updated_at DESC, id \
         LIMIT ? OFFSET ?"
    ))
    .bind(user_id)
    .bind(clamp_limit(limit))
    .bind(clamp_offset(offset))
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 专辑内曲目（命中 idx_music_track_album；排 deleted；ORDER BY track_no,title=服务端口径）。
/// D-MUS-01：`user_id=?` 属主过滤（album 表无 user_id 列全局共享；track 侧强制过滤）。
pub async fn list_by_album<'e, E>(
    executor: E,
    user_id: &str,
    album_id: &str,
) -> Result<Vec<TrackRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<TrackRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE album_id = ? AND user_id = ? AND deleted = 0 \
         ORDER BY track_no, title"
    ))
    .bind(album_id)
    .bind(user_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 曲目按艺人浏览兜底（命中 idx_music_track_artist；artist_name 精确匹配、排 deleted、按 title）。
/// D-MUS-01：`user_id=?` 属主过滤（artist 表无 user_id 列全局共享；track 侧强制过滤）。
pub async fn list_by_artist<'e, E>(
    executor: E,
    user_id: &str,
    artist_name: &str,
) -> Result<Vec<TrackRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<TrackRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE artist_name = ? AND user_id = ? AND deleted = 0 ORDER BY title"
    ))
    .bind(artist_name)
    .bind(user_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// q 检索（命中 idx_music_track_title：title LIKE '%q%'、排 deleted、按 title；
/// limit clamp 1..500 默认 50 + offset）。
/// D-MUS-01：`user_id=?` 属主过滤（私有库读口；他人曲目不命中）。
pub async fn search_tracks<'e, E>(
    executor: E,
    user_id: &str,
    q: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<TrackRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<TrackRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE deleted = 0 AND user_id = ? \
         AND title LIKE '%' || ? || '%' ORDER BY title LIMIT ? OFFSET ?"
    ))
    .bind(user_id)
    .bind(q)
    .bind(clamp_limit(limit))
    .bind(clamp_offset(offset))
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 本地 tombstone（deleted=1 + deleted_at=now + updated_at 刷新；仅命中存活行，重复删返 0；幂等）。
/// D-MUS-01：`user_id=?` 属主过滤——他人曲目 tombstone 不得经本口发生（命中返 0=越权不可见）。
pub async fn soft_delete<'e, E>(executor: E, user_id: &str, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE music_track_cache SET deleted = 1, \
         deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') \
         WHERE id = ? AND user_id = ? AND deleted = 0",
    )
    .bind(id)
    .bind(user_id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;
    use sqlx::SqlitePool;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    fn track(id: &str, album: &str, title: &str, track_no: Option<i64>) -> TrackRow {
        track_as(id, "u1", album, title, track_no)
    }

    /// 属主可变夹具（D-MUS-01 隔离断言用：u2 行对 u1 读口不可见）。
    fn track_as(
        id: &str,
        user_id: &str,
        album: &str,
        title: &str,
        track_no: Option<i64>,
    ) -> TrackRow {
        TrackRow {
            id: id.into(),
            album_id: album.into(),
            user_id: user_id.into(),
            object_key: format!("music/{id}.flac"),
            file_size: Some(4096),
            title: title.into(),
            track_no,
            format: "flac".into(),
            // T-MUS-08：扫描不写入恒 NULL。
            duration_seconds: None,
            artist_name: Some("夜鹿".into()),
            album_name: Some("星光".into()),
            rating: Some(4),
            cover_key: None,
            created_at: Some("2026-10-01T00:00:00.000Z".into()),
            deleted: false,
            deleted_at: None,
        }
    }

    /// 镜像 upsert roundtrip：全列回读一致 + 二次幂等 + 空批 0 + clamp 边界。
    #[tokio::test]
    async fn track_upsert_roundtrip() {
        let pool = pool().await;
        let rows = vec![
            track("t1", "al1", "夜行", Some(2)),
            track("t2", "al1", "黎明", None),
            track("t3", "al2", "灯火", Some(1)),
        ];
        assert_eq!(upsert_tracks(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_tracks(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_tracks(&pool, &[]).await.unwrap(), 0);
        let read = get_track(&pool, "t1").await.unwrap().expect("应读到");
        assert_eq!(read, rows[0], "全列回读应与写入行一致");
        assert!(get_track(&pool, "nope").await.unwrap().is_none());
        // get_track_visible：属主命中 + 他人 None（无全列回读原语歧义）。
        assert_eq!(
            get_track_visible(&pool, "u1", "t1").await.unwrap(),
            Some(rows[0].clone())
        );
        assert!(get_track_visible(&pool, "u2", "t1")
            .await
            .unwrap()
            .is_none());
        assert_eq!(clamp_limit(0), 50);
        assert_eq!(clamp_limit(-7), 50);
        assert_eq!(clamp_limit(1), 1);
        assert_eq!(clamp_limit(500), 500);
        assert_eq!(clamp_limit(501), 500);
        assert_eq!(clamp_offset(-3), 0);
    }

    /// list 分页排 deleted + by_album（track_no,title）+ by_artist + search（title LIKE）+ soft_delete 收敛。
    #[tokio::test]
    async fn track_lists_search_and_soft_delete() {
        let pool = pool().await;
        upsert_tracks(
            &pool,
            &[
                track("t1", "al1", "夜行", Some(2)),
                track("t2", "al1", "黎明", None),
                track("t3", "al2", "夜灯", Some(1)),
            ],
        )
        .await
        .unwrap();
        // list：limit clamp + offset 翻页。
        assert_eq!(list_tracks(&pool, "u1", 2, 0).await.unwrap().len(), 2);
        assert_eq!(list_tracks(&pool, "u1", 2, 2).await.unwrap().len(), 1);
        assert_eq!(list_tracks(&pool, "u1", 501, 0).await.unwrap().len(), 3);
        // by_album：ORDER BY track_no,title（NULL track_no 在前）。
        let in_al1 = list_by_album(&pool, "u1", "al1").await.unwrap();
        assert_eq!(
            in_al1.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["t2", "t1"]
        );
        // by_artist 兜底：artist_name 精确匹配。
        let by_artist = list_by_artist(&pool, "u1", "夜鹿").await.unwrap();
        assert_eq!(by_artist.len(), 3);
        assert!(list_by_artist(&pool, "u1", "周杰伦")
            .await
            .unwrap()
            .is_empty());
        // search：title LIKE '%夜%' 命中 t1/t3。
        let hits = search_tracks(&pool, "u1", "夜", 10, 0).await.unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(
            search_tracks(&pool, "u1", "不存在", 10, 0)
                .await
                .unwrap()
                .len(),
            0
        );
        // soft_delete：列表排除、get 仍可见（tombstone 保留供 UI 兜底）。
        assert_eq!(soft_delete(&pool, "u1", "t1").await.unwrap(), 1);
        assert_eq!(soft_delete(&pool, "u1", "t1").await.unwrap(), 0);
        // 不存在 id：命中 0。
        assert_eq!(soft_delete(&pool, "u1", "ghost").await.unwrap(), 0);
        // 他人 id：越权 tombstone 不得发生（命中 0，行仍存活）。
        upsert_tracks(&pool, &[track_as("t9", "u2", "al1", "夜色", None)])
            .await
            .unwrap();
        assert_eq!(soft_delete(&pool, "u1", "t9").await.unwrap(), 0);
        assert_eq!(list_tracks(&pool, "u1", 10, 0).await.unwrap().len(), 2);
        assert_eq!(list_by_album(&pool, "u1", "al1").await.unwrap().len(), 1);
        assert!(get_track(&pool, "t1").await.unwrap().unwrap().deleted);
        assert_eq!(
            search_tracks(&pool, "u1", "夜", 10, 0).await.unwrap().len(),
            1
        );
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }

    /// D-MUS-01 属主隔离：u2 行对 u1 全部读口不可见（list/by_album/by_artist/search/visible 全族）。
    #[tokio::test]
    async fn track_read_mouths_filter_other_owner() {
        let pool = pool().await;
        upsert_tracks(
            &pool,
            &[
                track("t1", "al1", "夜行", Some(2)),
                track_as("o1", "u2", "al1", "夜风", None),
                track_as("o2", "u2", "al2", "夜雨", Some(1)),
            ],
        )
        .await
        .unwrap();
        // list/search/by_album/by_artist：u1 只见自有 1 行。
        assert_eq!(list_tracks(&pool, "u1", 50, 0).await.unwrap().len(), 1);
        assert_eq!(list_by_album(&pool, "u1", "al1").await.unwrap().len(), 1);
        assert_eq!(list_by_artist(&pool, "u1", "夜鹿").await.unwrap().len(), 1);
        assert_eq!(
            search_tracks(&pool, "u1", "夜", 50, 0).await.unwrap().len(),
            1
        );
        // 他人 user_id 反向不可见。
        assert_eq!(list_tracks(&pool, "u9", 50, 0).await.unwrap().len(), 0);
        // u2 视角见自有 2 行（共享 artist_name 但不串味）。
        assert_eq!(list_tracks(&pool, "u2", 50, 0).await.unwrap().len(), 2);
        assert_eq!(list_by_album(&pool, "u2", "al1").await.unwrap().len(), 1);
        // 单 id 可见读：u1 不可读 o1/o2。
        assert!(get_track_visible(&pool, "u1", "o1")
            .await
            .unwrap()
            .is_none());
        assert!(get_track_visible(&pool, "u2", "o1")
            .await
            .unwrap()
            .is_some());
        // 写路径原语 get_track 无过滤（upsert 合并前置），文档标注保留。
        assert!(get_track(&pool, "o1").await.unwrap().is_some());
    }
}
