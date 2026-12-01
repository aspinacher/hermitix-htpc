//! media_items 投影仓储（03 卷 §4.1）：本地全缓存读模型 + 播放进度反向反写。
//! 刷新源=服务端推送（refresh_items 为纯投影整体 upsert）；watched/last_position
//! 是唯一「服务端→客户端」反向冗余列（真相=meta.playback_progress，M3-b 播放器消费）。

/// media_items 全列投影行（created_at/updated_at 由 DB DEFAULT TXT_NOW 生成）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct MediaItemRow {
    pub id: String,
    pub title: String,
    /// 原始文件名标题（刮削前 fallback 展示）。
    pub title_raw: Option<String>,
    pub object_key: Option<String>,
    pub category_id: Option<String>,
    pub library_id: Option<String>,
    pub file_size: Option<i64>,
    /// 时长（秒）。
    pub duration: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub format: Option<String>,
    /// -> meta.thumbnails(domain='media',variant='t')
    pub cover_thumb_id: Option<String>,
    pub watched: bool,
    pub last_position: i64,
    /// 分级（COM-12 查询层过滤依据，1=普通/2=青少年/3=成人）。
    pub rating: Option<i64>,
    pub deleted: bool,
}

const UPSERT_HEAD: &str = "INSERT INTO media_items( \
     id, title, title_raw, object_key, category_id, library_id, \
     file_size, duration, width, height, format, cover_thumb_id, \
     watched, last_position, rating, deleted, updated_at) VALUES";

/// 单行 16 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const UPSERT_ROW: &str = "(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const UPSERT_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     title = excluded.title, title_raw = excluded.title_raw, object_key = excluded.object_key, \
     category_id = excluded.category_id, library_id = excluded.library_id, \
     file_size = excluded.file_size, duration = excluded.duration, \
     width = excluded.width, height = excluded.height, format = excluded.format, \
     cover_thumb_id = excluded.cover_thumb_id, watched = excluded.watched, \
     last_position = excluded.last_position, rating = excluded.rating, \
     deleted = excluded.deleted, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批投影 upsert（服务端刷新语义；created_at 不动，二次执行幂等）。
/// 单语句多行 INSERT：整批一次 execute（原子；executor 只消费一次，
/// &SqlitePool 与 &mut tx 均可传入，兑现 P1 同库同事务红线）。返回影响行数。
pub async fn refresh_items<'e, E>(executor: E, rows: &[MediaItemRow]) -> Result<u64, sqlx::Error>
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
            .bind(&r.title)
            .bind(r.title_raw.as_deref())
            .bind(r.object_key.as_deref())
            .bind(r.category_id.as_deref())
            .bind(r.library_id.as_deref())
            .bind(r.file_size)
            .bind(r.duration)
            .bind(r.width)
            .bind(r.height)
            .bind(r.format.as_deref())
            .bind(r.cover_thumb_id.as_deref())
            .bind(r.watched)
            .bind(r.last_position)
            .bind(r.rating)
            .bind(r.deleted);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// items 视图首帧行（列表/首帧页投影，字段与 CREATE VIEW items 对齐）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct MediaItemBrief {
    pub id: String,
    pub title: String,
    pub cover_thumb_id: Option<String>,
    pub updated_at: String,
}

const LIST_SQL: &str = "SELECT id, title, cover_thumb_id, updated_at \
     FROM media_items WHERE deleted = 0 ORDER BY title LIMIT ?";

const LIST_RATED_SQL: &str = "SELECT id, title, cover_thumb_id, updated_at \
     FROM media_items WHERE deleted = 0 AND rating <= ? ORDER BY title LIMIT ?";

/// 首帧列表（§8.2 Top5 同源口径）：排除 deleted；rating_max=Some(r) 时叠加 rating<=r
/// （COM-12 青少年分级在查询层过滤）。两条静态 SQL 按 Option 分支选择，禁字符串拼值。
pub async fn list_first_frame<'e, E>(
    executor: E,
    rating_max: Option<i64>,
    limit: i64,
) -> Result<Vec<MediaItemBrief>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<MediaItemBrief> = match rating_max {
        Some(r) => {
            sqlx::query_as(LIST_RATED_SQL)
                .bind(r)
                .bind(limit)
                .fetch_all(executor)
                .await?
        }
        None => {
            sqlx::query_as(LIST_SQL)
                .bind(limit)
                .fetch_all(executor)
                .await?
        }
    };
    Ok(rows)
}

/// 全列回读（单 id）：「读原行→改字段→refresh_items 回写」流程的取行口
/// （soft-delete / rename / 分类改派）。不存在返 Ok(None)。
pub async fn get_item<'e, E>(executor: E, id: &str) -> Result<Option<MediaItemRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, title, title_raw, object_key, category_id, library_id, \
         file_size, duration, width, height, format, cover_thumb_id, \
         watched, last_position, rating, deleted FROM media_items WHERE id = ?";
    let row: Option<MediaItemRow> = sqlx::query_as(SQL)
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 播放进度反写（唯一「服务端→客户端」反向冗余列）。
/// 真相=meta.playback_progress（服务端 meta 域）；本列只为列表首帧免 JOIN 的展示冗余。
pub async fn write_local_progress<'e, E>(
    executor: E,
    id: &str,
    watched: bool,
    last_position: i64,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("UPDATE media_items SET watched = ?, last_position = ? WHERE id = ?")
        .bind(watched)
        .bind(last_position)
        .bind(id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 全量条目读口（批次 C-1：UI 树计数/卡片渲染与本地检索基线的取数源）：
/// 排除 deleted，按 title 保序（与 list_first_frame 同一排序口径）。
/// 与首帧投影的区别：回全列（category_id/watched 等卡片渲染必备列）。
pub async fn list_all_items<'e, E>(executor: E) -> Result<Vec<MediaItemRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    const SQL: &str = "SELECT id, title, title_raw, object_key, category_id, library_id, \
         file_size, duration, width, height, format, cover_thumb_id, \
         watched, last_position, rating, deleted FROM media_items \
         WHERE deleted = 0 ORDER BY title";
    sqlx::query_as(SQL).fetch_all(executor).await
}

/// 分类改派（批次 C-1 批量归类的本地同调用刷新）：读原行 → 改 category_id →
/// refresh_items 回写（同库同事务；不回滚语义同族——服务端先写成功才落本地）。
/// 执行器两用（get_item + refresh_items），故 `E: Copy`（池/共享引用均满足）。
/// 不存在返 Ok(None)（幂等：服务端未登记的 id 不影响本地）。
pub async fn set_item_category<'e, E>(
    executor: E,
    id: &str,
    category_id: Option<&str>,
) -> Result<Option<MediaItemRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite> + Copy,
{
    let Some(mut row) = get_item(executor, id).await? else {
        return Ok(None);
    };
    row.category_id = category_id.map(str::to_string);
    refresh_items(executor, std::slice::from_ref(&row)).await?;
    Ok(Some(row))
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

    fn sample(id: &str, title: &str, rating: Option<i64>, deleted: bool) -> MediaItemRow {
        MediaItemRow {
            id: id.into(),
            title: title.into(),
            title_raw: Some(format!("{title}.mkv")),
            object_key: Some(format!("media/{id}.mkv")),
            category_id: Some("cat-1".into()),
            library_id: Some("lib-1".into()),
            file_size: Some(1024),
            duration: Some(600),
            width: Some(1920),
            height: Some(1080),
            format: Some("mkv".into()),
            cover_thumb_id: Some(format!("thumb-{id}")),
            watched: false,
            last_position: 0,
            rating,
            deleted,
        }
    }

    /// refresh 二次执行幂等：行数=输入行数、字段值稳定（无重复插入）。
    #[tokio::test]
    async fn refresh_items_is_idempotent() {
        let pool = pool().await;
        let rows = vec![
            sample("m1", "Alpha", Some(1), false),
            sample("m2", "Beta", Some(2), false),
            sample("m3", "Gone", Some(1), true),
        ];
        assert_eq!(refresh_items(&pool, &rows).await.unwrap(), 3);
        assert_eq!(refresh_items(&pool, &rows).await.unwrap(), 3);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_items")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 3);
        let title: String = sqlx::query_scalar("SELECT title FROM media_items WHERE id = 'm1'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(title, "Alpha");
    }

    /// list_first_frame：排 deleted、rating<= 过滤、limit 保序（ORDER BY title）。
    #[tokio::test]
    async fn list_first_frame_filters_deleted_and_rating() {
        let pool = pool().await;
        let rows = vec![
            sample("m1", "Alpha", Some(1), false),
            sample("m2", "Beta", Some(3), false),
            sample("m3", "Gamma", Some(1), true),
        ];
        refresh_items(&pool, &rows).await.unwrap();
        // deleted=1 的 Gamma 被排除。
        let all = list_first_frame(&pool, None, 10).await.unwrap();
        assert_eq!(
            all.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
            vec!["m1", "m2"]
        );
        // rating<=1 只剩 Alpha。
        let rated = list_first_frame(&pool, Some(1), 10).await.unwrap();
        assert_eq!(rated.len(), 1);
        assert_eq!(rated[0].id, "m1");
        // limit=1 保序取首行。
        let limited = list_first_frame(&pool, None, 1).await.unwrap();
        assert_eq!(limited.len(), 1);
        assert_eq!(limited[0].id, "m1");
    }

    /// get_item 全列回读往返：写→读全字段一致；不存在返 None。
    #[tokio::test]
    async fn get_item_roundtrip_and_missing() {
        let pool = pool().await;
        let row = sample("m1", "Alpha", Some(2), false);
        refresh_items(&pool, std::slice::from_ref(&row))
            .await
            .unwrap();
        let read = get_item(&pool, "m1").await.unwrap().expect("应读到");
        assert_eq!(read, row, "全列回读应与写入行一致");
        assert!(get_item(&pool, "nope").await.unwrap().is_none());
    }

    /// write_local_progress 往返：watched/last_position 落库可读回。
    #[tokio::test]
    async fn write_local_progress_roundtrip() {
        let pool = pool().await;
        refresh_items(&pool, &[sample("m1", "Alpha", Some(1), false)])
            .await
            .unwrap();
        assert_eq!(
            write_local_progress(&pool, "m1", true, 4210).await.unwrap(),
            1
        );
        let (watched, pos): (bool, i64) =
            sqlx::query_as("SELECT watched, last_position FROM media_items WHERE id = 'm1'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(watched);
        assert_eq!(pos, 4210);
        // 不存在 id：影响 0 行，不报错。
        assert_eq!(
            write_local_progress(&pool, "nope", true, 1).await.unwrap(),
            0
        );
    }

    /// set_item_category 往返：改派落库可读回；None=清空分类；不存在返 None。
    #[tokio::test]
    async fn set_item_category_roundtrip() {
        let pool = pool().await;
        refresh_items(&pool, &[sample("m1", "Alpha", Some(1), false)])
            .await
            .unwrap();
        let updated = set_item_category(&pool, "m1", Some("cat-9"))
            .await
            .unwrap()
            .expect("应改派");
        assert_eq!(updated.category_id.as_deref(), Some("cat-9"));
        let read = get_item(&pool, "m1").await.unwrap().expect("应读到");
        assert_eq!(read.category_id.as_deref(), Some("cat-9"));
        // 其它列不被改派动（读改回写只碰 category_id；进度保留）。
        assert!(!read.watched);
        // None=清空分类（删除分类后本地同调用收敛的终态）。
        set_item_category(&pool, "m1", None).await.unwrap();
        let cleared = get_item(&pool, "m1").await.unwrap().expect("应读到");
        assert!(cleared.category_id.is_none(), "None 应清空分类");
        // 不存在 id：幂等返 None 不报错。
        assert!(set_item_category(&pool, "nope", Some("c"))
            .await
            .unwrap()
            .is_none());
    }

    /// list_all_items：排 deleted、按 title 保序、回全列（category_id/watched）。
    #[tokio::test]
    async fn list_all_items_excludes_deleted_and_keeps_order() {
        let pool = pool().await;
        let rows = vec![
            sample("m1", "Alpha", Some(1), false),
            sample("m2", "Beta", Some(1), false),
            sample("m3", "Gone", Some(1), true),
        ];
        refresh_items(&pool, &rows).await.unwrap();
        let all = list_all_items(&pool).await.unwrap();
        assert_eq!(
            all.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["m1", "m2"],
            "deleted 排除 + title 升序"
        );
        assert_eq!(all[0].category_id.as_deref(), Some("cat-1"));
        assert!(!all[0].watched);
    }
}
