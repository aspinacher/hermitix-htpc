//! vision_albums 投影仓储（db-02 §3.3 六表之三，03 §4.2 表清单）：相册本地读模型。
//! 照片归属经 photos.album_id 单列表达（无 album 联结表）；相册内照片查询见 photos::list_by_album。

/// vision_albums 投影行。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct AlbumRow {
    pub id: String,
    pub name: String,
}

const UPSERT_HEAD: &str = "INSERT INTO vision_albums(id, name, updated_at) VALUES";

/// 单行 2 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const UPSERT_ROW: &str = "(?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const UPSERT_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     name = excluded.name, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批投影 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
/// 单语句多行 INSERT：整批一次 execute（&SqlitePool 与 &mut tx 均可传入）。
pub async fn upsert_albums<'e, E>(executor: E, rows: &[AlbumRow]) -> Result<u64, sqlx::Error>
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
        q = q.bind(&r.id).bind(&r.name);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全量相册列表（按 name, id 保序）。
pub async fn list_albums<'e, E>(executor: E) -> Result<Vec<AlbumRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<AlbumRow> =
        sqlx::query_as("SELECT id, name FROM vision_albums ORDER BY name, id")
            .fetch_all(executor)
            .await?;
    Ok(rows)
}

/// 清某相册的照片归属（photos.album_id 置空；硬删前的收敛步；单语句保原子，幂等）。
pub async fn clear_album_membership<'e, E>(executor: E, album_id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE photos SET album_id = NULL, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE album_id = ?",
    )
    .bind(album_id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 硬删相册（幂等，不存在返 0 行）。
/// 本地镜像服务端「先清归属再删相册」收敛顺序：调用方应在同一事务内
/// 先 clear_album_membership 后 delete_album（两函数均单语句，P1 可编排）。
pub async fn delete_album<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM vision_albums WHERE id = ?")
        .bind(id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{photos, run_migrations};
    use sqlx::SqlitePool;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    fn alb(id: &str, name: &str) -> AlbumRow {
        AlbumRow {
            id: id.into(),
            name: name.into(),
        }
    }

    /// upsert 按 name 保序读回 + 二次幂等 + 空批 0。
    #[tokio::test]
    async fn upsert_albums_order_and_idempotent() {
        let pool = pool().await;
        let rows = vec![alb("a1", "2026 春游"), alb("a2", "家庭")];
        assert_eq!(upsert_albums(&pool, &rows).await.unwrap(), 2);
        assert_eq!(upsert_albums(&pool, &rows).await.unwrap(), 2);
        let listed = list_albums(&pool).await.unwrap();
        // name BINARY 排序：'2'(0x32) < '家'(0xE5..)，故 a1 在前。
        assert_eq!(
            listed.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            vec!["a1", "a2"]
        );
        assert_eq!(upsert_albums(&pool, &[]).await.unwrap(), 0);
    }

    /// 硬删相册：同事务内先清归属再删行；列表不含该相册 + 幂等。
    #[tokio::test]
    async fn delete_album_clears_photo_membership() {
        let pool = pool().await;
        upsert_albums(&pool, &[alb("a1", "家庭"), alb("a2", "旅行")])
            .await
            .unwrap();
        let mut photo = photos::PhotoRow {
            id: "p1".into(),
            object_key: None,
            file_size: None,
            width: None,
            height: None,
            format: None,
            taken_at: Some("2026-11-01T10:00:00.000Z".into()),
            thumb_key: None,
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
            album_id: Some("a1".into()),
            description: None,
            deleted: false,
            deleted_at: None,
            purge_after: None,
        };
        photos::upsert_photos(&pool, std::slice::from_ref(&photo))
            .await
            .unwrap();
        // 收敛顺序：clear_album_membership → delete_album。
        assert_eq!(clear_album_membership(&pool, "a1").await.unwrap(), 1);
        assert_eq!(delete_album(&pool, "a1").await.unwrap(), 1);
        assert_eq!(list_albums(&pool).await.unwrap().len(), 1);
        photo.album_id = None;
        let read = photos::get_photo(&pool, "p1").await.unwrap().unwrap();
        assert!(read.album_id.is_none());
        assert!(photos::list_by_album(&pool, "a1").await.unwrap().is_empty());
        // 二次删：相册行 0（幂等）；清空归属 0 行。
        assert_eq!(delete_album(&pool, "a1").await.unwrap(), 0);
        assert_eq!(clear_album_membership(&pool, "a1").await.unwrap(), 0);
    }
}
