//! vision_tags + photo_tags 投影仓储（db-02 §3.3 六表之四，03 §4.2 表清单）：
// 标签体系本地读模型 + 照片-标签联结表层。tags_csv 禁作过滤键（真过滤走本表层）。

/// vision_tags 投影行。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct TagRow {
    pub id: String,
    pub name: String,
}

const UPSERT_HEAD: &str = "INSERT INTO vision_tags(id, name, updated_at) VALUES";

/// 单行 2 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const UPSERT_ROW: &str = "(?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const UPSERT_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     name = excluded.name, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批投影 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
/// 单语句多行 INSERT：整批一次 execute（&SqlitePool 与 &mut tx 均可传入）。
pub async fn upsert_tags<'e, E>(executor: E, rows: &[TagRow]) -> Result<u64, sqlx::Error>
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

/// 全量标签列表（按 name, id 保序）。
pub async fn list_tags<'e, E>(executor: E) -> Result<Vec<TagRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<TagRow> = sqlx::query_as("SELECT id, name FROM vision_tags ORDER BY name, id")
        .fetch_all(executor)
        .await?;
    Ok(rows)
}

/// 清某标签的全部照片联结（硬删前的收敛步；单语句保原子，幂等）。
pub async fn unlink_all_by_tag<'e, E>(executor: E, tag_id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM photo_tags WHERE tag_id = ?")
        .bind(tag_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 硬删标签（幂等，不存在返 0 行）。
/// 本地镜像服务端「先清联结再删标签」收敛顺序：调用方应在同一事务内
/// 先 unlink_all_by_tag 后 delete_tag（两函数均单语句，P1 可编排）。
pub async fn delete_tag<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM vision_tags WHERE id = ?")
        .bind(id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 照片打标签（INSERT OR IGNORE 幂等；命中复合 PK）。
pub async fn link_tag<'e, E>(executor: E, photo_id: &str, tag_id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("INSERT OR IGNORE INTO photo_tags(photo_id, tag_id) VALUES(?,?)")
        .bind(photo_id)
        .bind(tag_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 照片摘标签（幂等，不存在返 0 行）。
pub async fn unlink_tag<'e, E>(
    executor: E,
    photo_id: &str,
    tag_id: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM photo_tags WHERE photo_id = ? AND tag_id = ?")
        .bind(photo_id)
        .bind(tag_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 照片的标签列表（JOIN 联结表；按 name, id 保序）。
pub async fn list_tags_by_photo<'e, E>(
    executor: E,
    photo_id: &str,
) -> Result<Vec<TagRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<TagRow> = sqlx::query_as(
        "SELECT t.id, t.name FROM vision_tags t \
         JOIN photo_tags pt ON pt.tag_id = t.id \
         WHERE pt.photo_id = ? ORDER BY t.name, t.id",
    )
    .bind(photo_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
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

    fn tag(id: &str, name: &str) -> TagRow {
        TagRow {
            id: id.into(),
            name: name.into(),
        }
    }

    /// upsert 按 name 保序读回 + 二次幂等 + 空批 0。
    #[tokio::test]
    async fn upsert_tags_order_and_idempotent() {
        let pool = pool().await;
        let rows = vec![tag("t1", "海边"), tag("t2", "家庭")];
        assert_eq!(upsert_tags(&pool, &rows).await.unwrap(), 2);
        assert_eq!(upsert_tags(&pool, &rows).await.unwrap(), 2);
        let listed = list_tags(&pool).await.unwrap();
        assert_eq!(
            listed.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["t2", "t1"]
        );
        assert_eq!(upsert_tags(&pool, &[]).await.unwrap(), 0);
    }

    /// 联结表 link/unlink 幂等 + 按照片查标签。
    #[tokio::test]
    async fn link_unlink_and_list_by_photo() {
        let pool = pool().await;
        upsert_tags(&pool, &[tag("t1", "海边"), tag("t2", "家庭")])
            .await
            .unwrap();
        assert_eq!(link_tag(&pool, "p1", "t1").await.unwrap(), 1);
        assert_eq!(link_tag(&pool, "p1", "t2").await.unwrap(), 1);
        // 重复 link 被复合 PK 忽略（幂等）。
        assert_eq!(link_tag(&pool, "p1", "t1").await.unwrap(), 0);
        let by_photo = list_tags_by_photo(&pool, "p1").await.unwrap();
        assert_eq!(
            by_photo.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            vec!["t2", "t1"]
        );
        assert_eq!(unlink_tag(&pool, "p1", "t1").await.unwrap(), 1);
        assert_eq!(list_tags_by_photo(&pool, "p1").await.unwrap().len(), 1);
        // 摘不存在的联结：0 行。
        assert_eq!(unlink_tag(&pool, "p1", "t9").await.unwrap(), 0);
        assert!(list_tags_by_photo(&pool, "ghost").await.unwrap().is_empty());
    }

    /// 硬删标签：同事务内先清联结再删行（本地镜像服务端收敛顺序）；幂等。
    #[tokio::test]
    async fn delete_tag_clears_links_first() {
        let pool = pool().await;
        upsert_tags(&pool, &[tag("t1", "海边"), tag("t2", "家庭")])
            .await
            .unwrap();
        link_tag(&pool, "p1", "t1").await.unwrap();
        // 收敛顺序：unlink_all_by_tag → delete_tag。
        assert_eq!(unlink_all_by_tag(&pool, "t1").await.unwrap(), 1);
        assert_eq!(delete_tag(&pool, "t1").await.unwrap(), 1);
        assert_eq!(list_tags(&pool).await.unwrap().len(), 1);
        assert!(list_tags_by_photo(&pool, "p1").await.unwrap().is_empty());
        // 二次删：标签行 0（幂等）；unlink 空联结 0 行。
        assert_eq!(delete_tag(&pool, "t1").await.unwrap(), 0);
        assert_eq!(unlink_all_by_tag(&pool, "t1").await.unwrap(), 0);
    }
}
