//! photos 投影仓储（03 卷 §4.2）：时间线本地读模型 + VIS-35 软删三列 + EXIF 六列本地写。
//! 刷新源=服务端推送（upsert_photos 为纯投影整体 upsert；created_at 不动）。
//! EXIF 六列由客户端本地解析写入（服务端不承载，T-VIS-04/VIS-31）；favorite 本地置顶不同步。

/// photos 全列投影行（created_at/updated_at 由 DB DEFAULT TXT_NOW 生成）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PhotoRow {
    pub id: String,
    pub object_key: Option<String>,
    pub file_size: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub format: Option<String>,
    /// 拍摄时间（EXIF/服务端），时间线排序键。
    pub taken_at: Option<String>,
    pub thumb_key: Option<String>,
    /// 服务端聚合列，禁作过滤键（真过滤走 photo_categories）。
    pub categories_csv: Option<String>,
    pub anno_count: i64,
    pub tags_csv: Option<String>,
    // EXIF 六列（04 §4.2 实证；VIS-04 收缩为展示；客户端本地解析，服务端不承载）。
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub iso: Option<i64>,
    pub aperture: Option<String>,
    pub shutter: Option<String>,
    pub gps: Option<String>,
    /// 本地置顶；服务端无 favorite 表（实证），不同步。
    pub favorite: bool,
    pub album_id: Option<String>,
    /// VIS-16 解说兜底源。
    pub description: Option<String>,
    // VIS-35 软删三列：deleted/deleted_at/purge_after（deleted_at + 30 天）。
    pub deleted: bool,
    pub deleted_at: Option<String>,
    pub purge_after: Option<String>,
}

const UPSERT_HEAD: &str = "INSERT INTO photos( \
     id, object_key, file_size, width, height, format, taken_at, thumb_key, \
     categories_csv, anno_count, tags_csv, camera, lens, iso, aperture, shutter, gps, \
     favorite, album_id, description, deleted, deleted_at, purge_after, updated_at) VALUES";

/// 单行 23 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const UPSERT_ROW: &str =
    "(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const UPSERT_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     object_key = excluded.object_key, file_size = excluded.file_size, \
     width = excluded.width, height = excluded.height, format = excluded.format, \
     taken_at = excluded.taken_at, thumb_key = excluded.thumb_key, \
     categories_csv = excluded.categories_csv, anno_count = excluded.anno_count, \
     tags_csv = excluded.tags_csv, camera = excluded.camera, lens = excluded.lens, \
     iso = excluded.iso, aperture = excluded.aperture, shutter = excluded.shutter, \
     gps = excluded.gps, favorite = excluded.favorite, album_id = excluded.album_id, \
     description = excluded.description, deleted = excluded.deleted, \
     deleted_at = excluded.deleted_at, purge_after = excluded.purge_after, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批投影 upsert（服务端刷新语义，二次执行幂等）。
/// 单语句多行 INSERT：整批一次 execute（原子；executor 只消费一次，
/// &SqlitePool 与 &mut tx 均可传入，兑现 P1 同库同事务红线）。返回影响行数。
pub async fn upsert_photos<'e, E>(executor: E, rows: &[PhotoRow]) -> Result<u64, sqlx::Error>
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
            .bind(r.object_key.as_deref())
            .bind(r.file_size)
            .bind(r.width)
            .bind(r.height)
            .bind(r.format.as_deref())
            .bind(r.taken_at.as_deref())
            .bind(r.thumb_key.as_deref())
            .bind(r.categories_csv.as_deref())
            .bind(r.anno_count)
            .bind(r.tags_csv.as_deref())
            .bind(r.camera.as_deref())
            .bind(r.lens.as_deref())
            .bind(r.iso)
            .bind(r.aperture.as_deref())
            .bind(r.shutter.as_deref())
            .bind(r.gps.as_deref())
            .bind(r.favorite)
            .bind(r.album_id.as_deref())
            .bind(r.description.as_deref())
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref())
            .bind(r.purge_after.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 时间线简报（列表投影：置顶优先、拍摄时间倒序）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PhotoBrief {
    pub id: String,
    pub thumb_key: Option<String>,
    pub taken_at: Option<String>,
    pub favorite: bool,
}

/// 时间线分页（favorite 置顶优先，taken_at 倒序；排 deleted；命中 idx_photos_taken/idx_photos_fav）。
pub async fn list_timeline<'e, E>(
    executor: E,
    limit: i64,
    offset: i64,
) -> Result<Vec<PhotoBrief>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<PhotoBrief> = sqlx::query_as(
        "SELECT id, thumb_key, taken_at, favorite FROM photos \
         WHERE deleted = 0 ORDER BY favorite DESC, taken_at DESC LIMIT ? OFFSET ?",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 拍摄日期清单（DISTINCT taken_at 按日归类降序，供时间线日期分组吸附）。
pub async fn list_taken_dates<'e, E>(executor: E) -> Result<Vec<String>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT substr(taken_at, 1, 10) FROM photos \
         WHERE deleted = 0 AND taken_at IS NOT NULL ORDER BY 1 DESC",
    )
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 相册内照片（album_id 匹配，排 deleted；置顶优先、拍摄时间倒序）。
pub async fn list_by_album<'e, E>(
    executor: E,
    album_id: &str,
) -> Result<Vec<PhotoBrief>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<PhotoBrief> = sqlx::query_as(
        "SELECT id, thumb_key, taken_at, favorite FROM photos \
         WHERE deleted = 0 AND album_id = ? ORDER BY favorite DESC, taken_at DESC",
    )
    .bind(album_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 全列回读（单 id）：「读原行→改字段→upsert_photos 回写」流程的取行口。不存在返 Ok(None)。
pub async fn get_photo<'e, E>(executor: E, id: &str) -> Result<Option<PhotoRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, object_key, file_size, width, height, format, taken_at, \
         thumb_key, categories_csv, anno_count, tags_csv, camera, lens, iso, aperture, \
         shutter, gps, favorite, album_id, description, deleted, deleted_at, purge_after \
         FROM photos WHERE id = ?";
    let row: Option<PhotoRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// VIS-35 停留期计算：purge_after = deleted_at + 30 天（§7.2）。
/// 供 soft_delete 调用方生成入参；格式与 TXT_NOW 同族（ISO-8601 UTC 毫秒）。
pub fn purge_after_from_now(now: chrono::DateTime<chrono::Utc>) -> String {
    // %.3f=毫秒三点（chrono %f 是纳秒九位，与 SQLite strftime %f 毫秒口径不同）。
    (now + chrono::Duration::days(30))
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

/// VIS-35 软删：deleted=1 + deleted_at=now + purge_after 由调用方按 §7.2（deleted_at+30 天）传入。
/// 不存在返 0 行；重复软删刷新 deleted_at/purge_after（回收站停留期重置）。
pub async fn soft_delete<'e, E>(
    executor: E,
    id: &str,
    purge_after: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE photos SET deleted = 1, deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         purge_after = ? WHERE id = ?",
    )
    .bind(purge_after)
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// VIS-35 还原：deleted=0 + 清空 deleted_at/purge_after（不存在返 0 行）。
pub async fn restore<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE photos SET deleted = 0, deleted_at = NULL, purge_after = NULL WHERE id = ?",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// VIS-35 到期清理：purge_after <= 截止时刻的软删行硬删（命中 idx_photos_purge）。
/// `before` 为 ISO-8601 字符串；返回删除行数。未到期/已还原行不受影响。
pub async fn purge_expired<'e, E>(executor: E, before: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "DELETE FROM photos WHERE deleted = 1 AND purge_after IS NOT NULL AND purge_after <= ?",
    )
    .bind(before)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// VIS-35 回收站清单（M4-c 授权增量，D-VIS-01 客户端本地镜像兜底读口）：
/// deleted=1 全列回读（SELECT 列表同 get_photo），deleted_at 倒序=后删在前，
/// limit/offset 分页（回收站驻留量=本地软删镜像规模，默认上限由调用方给）。
pub async fn list_deleted<'e, E>(
    executor: E,
    limit: i64,
    offset: i64,
) -> Result<Vec<PhotoRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, object_key, file_size, width, height, format, taken_at, \
         thumb_key, categories_csv, anno_count, tags_csv, camera, lens, iso, aperture, \
         shutter, gps, favorite, album_id, description, deleted, deleted_at, purge_after \
         FROM photos WHERE deleted = 1 ORDER BY deleted_at DESC LIMIT ? OFFSET ?";
    let rows: Vec<PhotoRow> = sqlx::query_as(SQL)
        .bind(limit)
        .bind(offset)
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 本地置顶切换（不同步服务端；命中 idx_photos_fav）。
pub async fn set_favorite<'e, E>(executor: E, id: &str, favorite: bool) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE photos SET favorite = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') \
         WHERE id = ?",
    )
    .bind(favorite)
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// EXIF 六列本地写入参（客户端本地解析值；缺失列留 NULL）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExifWrite {
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub iso: Option<i64>,
    pub aperture: Option<String>,
    pub shutter: Option<String>,
    pub gps: Option<String>,
}

/// EXIF 六列本地写（VIS-31 客户端本地解析口径，服务端不承载 T-VIS-04）。
/// 列值可空（机身/镜头/GPS 等缺失时保留 NULL）。
pub async fn update_exif<'e, E>(executor: E, id: &str, exif: &ExifWrite) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE photos SET camera = ?, lens = ?, iso = ?, aperture = ?, shutter = ?, gps = ?, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ?",
    )
    .bind(exif.camera.as_deref())
    .bind(exif.lens.as_deref())
    .bind(exif.iso)
    .bind(exif.aperture.as_deref())
    .bind(exif.shutter.as_deref())
    .bind(exif.gps.as_deref())
    .bind(id)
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

    fn sample(id: &str, taken_at: &str, deleted: bool) -> PhotoRow {
        PhotoRow {
            id: id.into(),
            object_key: Some(format!("vision/{id}.jpg")),
            file_size: Some(2048),
            width: Some(1920),
            height: Some(1080),
            format: Some("jpg".into()),
            taken_at: Some(taken_at.into()),
            thumb_key: Some(format!("thumb-{id}")),
            categories_csv: None,
            anno_count: 0,
            tags_csv: None,
            camera: None,
            lens: None,
            iso: None,
            aperture: None,
            shutter: None,
            gps: None,
            favorite: false,
            album_id: Some("alb-1".into()),
            description: None,
            deleted,
            deleted_at: None,
            purge_after: None,
        }
    }

    /// upsert 二次执行幂等：行数=输入行数、字段值稳定（无重复插入）。
    #[tokio::test]
    async fn upsert_photos_is_idempotent() {
        let pool = pool().await;
        let rows = vec![
            sample("p1", "2026-11-01T10:00:00.000Z", false),
            sample("p2", "2026-11-02T10:00:00.000Z", false),
            sample("p3", "2026-11-03T10:00:00.000Z", true),
        ];
        assert_eq!(upsert_photos(&pool, &rows).await.unwrap(), 3);
        assert_eq!(upsert_photos(&pool, &rows).await.unwrap(), 3);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM photos")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 3);
        let read = get_photo(&pool, "p1").await.unwrap().expect("应读到");
        assert_eq!(read, rows[0], "全列回读应与写入行一致");
        assert!(get_photo(&pool, "nope").await.unwrap().is_none());
    }

    /// 时间线分页：排 deleted、置顶优先、拍摄时间倒序、limit/offset 保序。
    #[tokio::test]
    async fn list_timeline_pagination_and_favorite_first() {
        let pool = pool().await;
        let rows = vec![
            sample("p1", "2026-11-01T10:00:00.000Z", false),
            sample("p2", "2026-11-02T10:00:00.000Z", false),
            sample("p3", "2026-11-03T10:00:00.000Z", false),
            sample("p4", "2026-11-04T10:00:00.000Z", true),
        ];
        upsert_photos(&pool, &rows).await.unwrap();
        // deleted=1 的 p4 被排除；p3>p2>p1。
        let all = list_timeline(&pool, 10, 0).await.unwrap();
        assert_eq!(
            all.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
            vec!["p3", "p2", "p1"]
        );
        // p1 置顶后排到最前。
        assert_eq!(set_favorite(&pool, "p1", true).await.unwrap(), 1);
        let pinned = list_timeline(&pool, 10, 0).await.unwrap();
        assert_eq!(
            pinned.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
            vec!["p1", "p3", "p2"]
        );
        assert!(pinned[0].favorite);
        // offset=1 跳过置顶行；limit 截断。
        let page = list_timeline(&pool, 1, 1).await.unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].id, "p3");
        // 不存在 id：影响 0 行。
        assert_eq!(set_favorite(&pool, "nope", true).await.unwrap(), 0);
    }

    /// 日期清单：按日 DISTINCT 降序，排 deleted 与 taken_at IS NULL。
    #[tokio::test]
    async fn list_taken_dates_distinct_days() {
        let pool = pool().await;
        let rows = vec![
            sample("p1", "2026-11-01T10:00:00.000Z", false),
            sample("p2", "2026-11-01T18:30:00.000Z", false),
            sample("p3", "2026-10-31T09:00:00.000Z", false),
            sample("p4", "2026-11-02T09:00:00.000Z", true),
        ];
        upsert_photos(&pool, &rows).await.unwrap();
        assert_eq!(
            list_taken_dates(&pool).await.unwrap(),
            vec!["2026-11-01".to_string(), "2026-10-31".to_string()]
        );
    }

    /// 软删→还原→到期清理全链（VIS-35）。
    #[tokio::test]
    async fn soft_delete_restore_and_purge_chain() {
        let pool = pool().await;
        upsert_photos(&pool, &[sample("p1", "2026-11-01T10:00:00.000Z", false)])
            .await
            .unwrap();
        let purge = purge_after_from_now(
            chrono::DateTime::parse_from_rfc3339("2026-11-01T10:00:00Z")
                .unwrap()
                .with_timezone(&chrono::Utc),
        );
        assert_eq!(purge, "2026-12-01T10:00:00.000Z");
        assert_eq!(soft_delete(&pool, "p1", &purge).await.unwrap(), 1);
        let row = get_photo(&pool, "p1").await.unwrap().unwrap();
        assert!(row.deleted);
        assert!(row.deleted_at.is_some());
        assert_eq!(row.purge_after.as_deref(), Some(purge.as_str()));
        // 未到期不清理；还原后 purge_after 清空。
        assert_eq!(
            purge_expired(&pool, "2026-11-15T00:00:00.000Z")
                .await
                .unwrap(),
            0
        );
        assert_eq!(restore(&pool, "p1").await.unwrap(), 1);
        let row = get_photo(&pool, "p1").await.unwrap().unwrap();
        assert!(!row.deleted);
        assert!(row.deleted_at.is_none());
        assert!(row.purge_after.is_none());
        // 再次软删后到期即硬删。
        soft_delete(&pool, "p1", &purge).await.unwrap();
        assert_eq!(
            purge_expired(&pool, "2026-12-01T10:00:00.000Z")
                .await
                .unwrap(),
            1
        );
        assert!(get_photo(&pool, "p1").await.unwrap().is_none());
        // 不存在 id：0 行。
        assert_eq!(soft_delete(&pool, "nope", "x").await.unwrap(), 0);
        assert_eq!(restore(&pool, "nope").await.unwrap(), 0);
    }

    /// EXIF 六列本地写往返（VIS-31/T-VIS-04：客户端解析，部分列可空）。
    #[tokio::test]
    async fn update_exif_roundtrip() {
        let pool = pool().await;
        upsert_photos(&pool, &[sample("p1", "2026-11-01T10:00:00.000Z", false)])
            .await
            .unwrap();
        let exif = ExifWrite {
            camera: Some("Sony A7IV".into()),
            lens: Some("FE 24-70".into()),
            iso: Some(400),
            aperture: Some("f/2.8".into()),
            shutter: Some("1/250".into()),
            gps: None,
        };
        assert_eq!(update_exif(&pool, "p1", &exif).await.unwrap(), 1);
        let row = get_photo(&pool, "p1").await.unwrap().unwrap();
        assert_eq!(row.camera.as_deref(), Some("Sony A7IV"));
        assert_eq!(row.lens.as_deref(), Some("FE 24-70"));
        assert_eq!(row.iso, Some(400));
        assert_eq!(row.aperture.as_deref(), Some("f/2.8"));
        assert_eq!(row.shutter.as_deref(), Some("1/250"));
        assert_eq!(row.gps, None);
        // 不存在 id：0 行。
        assert_eq!(
            update_exif(&pool, "nope", &ExifWrite::default())
                .await
                .unwrap(),
            0
        );
    }

    /// 相册内照片：album_id 匹配 + 排 deleted + 置顶优先。
    #[tokio::test]
    async fn list_by_album_filters_and_orders() {
        let pool = pool().await;
        let mut other = sample("p2", "2026-11-02T10:00:00.000Z", false);
        other.album_id = Some("alb-2".into());
        let rows = vec![
            sample("p1", "2026-11-01T10:00:00.000Z", false),
            other,
            sample("p3", "2026-11-03T10:00:00.000Z", true),
        ];
        upsert_photos(&pool, &rows).await.unwrap();
        let in_alb1 = list_by_album(&pool, "alb-1").await.unwrap();
        assert_eq!(
            in_alb1.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
            vec!["p1"]
        );
        assert!(list_by_album(&pool, "alb-9").await.unwrap().is_empty());
    }

    /// VIS-35 回收站清单（M4-c 授权增量）：软删两行倒序返回、排 deleted、limit 生效。
    #[tokio::test]
    async fn list_deleted_orders_filters_and_paginates() {
        let pool = pool().await;
        let rows = vec![
            sample("p1", "2026-11-01T10:00:00.000Z", false),
            sample("p2", "2026-11-02T10:00:00.000Z", false),
            sample("p3", "2026-11-03T10:00:00.000Z", false),
        ];
        upsert_photos(&pool, &rows).await.unwrap();
        soft_delete(&pool, "p1", "2026-12-20T00:00:00.000Z")
            .await
            .unwrap();
        soft_delete(&pool, "p2", "2026-12-20T00:00:00.000Z")
            .await
            .unwrap();
        // deleted_at 显式错开保序（strftime now 毫秒分辨率下两次软删可能同值）。
        sqlx::query("UPDATE photos SET deleted_at = ? WHERE id = ?")
            .bind("2026-11-19T10:00:00.000Z")
            .bind("p1")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE photos SET deleted_at = ? WHERE id = ?")
            .bind("2026-11-19T12:00:00.000Z")
            .bind("p2")
            .execute(&pool)
            .await
            .unwrap();
        // deleted=1 倒序：p2（后删）在前；存活的 p3 排除。
        let listed = list_deleted(&pool, 10, 0).await.unwrap();
        assert_eq!(
            listed.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["p2", "p1"]
        );
        assert!(listed.iter().all(|r| r.deleted), "仅软删行");
        // 全列回读与 get_photo 一致（SELECT 列集相同）。
        let via_get = get_photo(&pool, "p2").await.unwrap().unwrap();
        assert_eq!(listed[0], via_get);
        // limit 截断 + offset 翻页。
        let page1 = list_deleted(&pool, 1, 0).await.unwrap();
        assert_eq!(page1.len(), 1);
        assert_eq!(page1[0].id, "p2");
        let page2 = list_deleted(&pool, 1, 1).await.unwrap();
        assert_eq!(page2[0].id, "p1");
        // 空态：全还原后空清单。
        restore(&pool, "p1").await.unwrap();
        restore(&pool, "p2").await.unwrap();
        assert!(list_deleted(&pool, 10, 0).await.unwrap().is_empty());
    }
}
