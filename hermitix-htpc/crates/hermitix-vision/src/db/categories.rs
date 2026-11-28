//! vision_categories + photo_categories 投影仓储（db-02 §3.3 六表之二，03 §4.2 表清单）：
//! 分类体系本地读模型 + 照片-分类联结表层。categories_csv 禁作过滤键（真过滤走本表层）。

/// vision_categories 投影行。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct CategoryRow {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub sort: i64,
}

const UPSERT_HEAD: &str = "INSERT INTO vision_categories(id, name, color, sort, updated_at) VALUES";

/// 单行 4 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const UPSERT_ROW: &str = "(?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const UPSERT_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     name = excluded.name, color = excluded.color, sort = excluded.sort, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批投影 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
/// 单语句多行 INSERT：整批一次 execute（&SqlitePool 与 &mut tx 均可传入）。
pub async fn upsert_categories<'e, E>(executor: E, rows: &[CategoryRow]) -> Result<u64, sqlx::Error>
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
            .bind(&r.name)
            .bind(r.color.as_deref())
            .bind(r.sort);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全量分类列表（按 sort, id 保序）。
pub async fn list_categories<'e, E>(executor: E) -> Result<Vec<CategoryRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<CategoryRow> =
        sqlx::query_as("SELECT id, name, color, sort FROM vision_categories ORDER BY sort, id")
            .fetch_all(executor)
            .await?;
    Ok(rows)
}

/// 清某分类的全部照片联结（硬删前的收敛步；单语句保原子，幂等）。
pub async fn unlink_all_by_category<'e, E>(
    executor: E,
    category_id: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM photo_categories WHERE category_id = ?")
        .bind(category_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 硬删分类（幂等，不存在返 0 行）。
/// 本地镜像服务端「先清联结再删分类」收敛顺序：调用方应在同一事务内
/// 先 unlink_all_by_category 后 delete_category（两函数均单语句，P1 可编排）。
pub async fn delete_category<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM vision_categories WHERE id = ?")
        .bind(id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 照片挂分类（INSERT OR IGNORE 幂等；命中复合 PK）。
pub async fn link_category<'e, E>(
    executor: E,
    photo_id: &str,
    category_id: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res =
        sqlx::query("INSERT OR IGNORE INTO photo_categories(photo_id, category_id) VALUES(?,?)")
            .bind(photo_id)
            .bind(category_id)
            .execute(executor)
            .await?;
    Ok(res.rows_affected())
}

/// 照片摘分类（幂等，不存在返 0 行）。
pub async fn unlink_category<'e, E>(
    executor: E,
    photo_id: &str,
    category_id: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM photo_categories WHERE photo_id = ? AND category_id = ?")
        .bind(photo_id)
        .bind(category_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 照片的分类列表（JOIN 联结表；按 sort, id 保序）。
pub async fn list_categories_by_photo<'e, E>(
    executor: E,
    photo_id: &str,
) -> Result<Vec<CategoryRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<CategoryRow> = sqlx::query_as(
        "SELECT c.id, c.name, c.color, c.sort FROM vision_categories c \
         JOIN photo_categories pc ON pc.category_id = c.id \
         WHERE pc.photo_id = ? ORDER BY c.sort, c.id",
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

    fn cat(id: &str, name: &str, sort: i64) -> CategoryRow {
        CategoryRow {
            id: id.into(),
            name: name.into(),
            color: None,
            sort,
        }
    }

    /// upsert 保序读回 + 二次幂等 + color 可空。
    #[tokio::test]
    async fn upsert_categories_order_and_idempotent() {
        let pool = pool().await;
        let rows = vec![cat("c2", "旅行", 20), cat("c1", "风景", 10)];
        assert_eq!(upsert_categories(&pool, &rows).await.unwrap(), 2);
        assert_eq!(upsert_categories(&pool, &rows).await.unwrap(), 2);
        let listed = list_categories(&pool).await.unwrap();
        assert_eq!(
            listed.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec!["c1", "c2"]
        );
        assert_eq!(listed[0].color, None);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM vision_categories")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 2);
        // 空批直接 0 不查库。
        assert_eq!(upsert_categories(&pool, &[]).await.unwrap(), 0);
    }

    /// 联结表 link/unlink 幂等 + 按照片查分类。
    #[tokio::test]
    async fn link_unlink_and_list_by_photo() {
        let pool = pool().await;
        upsert_categories(&pool, &[cat("c1", "风景", 10), cat("c2", "旅行", 20)])
            .await
            .unwrap();
        assert_eq!(link_category(&pool, "p1", "c2").await.unwrap(), 1);
        assert_eq!(link_category(&pool, "p1", "c1").await.unwrap(), 1);
        // 重复 link 被复合 PK 忽略（幂等）。
        assert_eq!(link_category(&pool, "p1", "c1").await.unwrap(), 0);
        let by_photo = list_categories_by_photo(&pool, "p1").await.unwrap();
        assert_eq!(
            by_photo.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec!["c1", "c2"]
        );
        assert_eq!(unlink_category(&pool, "p1", "c1").await.unwrap(), 1);
        let after = list_categories_by_photo(&pool, "p1").await.unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, "c2");
        // 摘不存在的联结：0 行。
        assert_eq!(unlink_category(&pool, "p1", "c9").await.unwrap(), 0);
        assert!(list_categories_by_photo(&pool, "ghost")
            .await
            .unwrap()
            .is_empty());
    }

    /// 硬删分类：同事务内先清联结再删行（本地镜像服务端收敛顺序）；幂等。
    #[tokio::test]
    async fn delete_category_clears_links_first() {
        let pool = pool().await;
        upsert_categories(&pool, &[cat("c1", "风景", 10), cat("c2", "旅行", 20)])
            .await
            .unwrap();
        link_category(&pool, "p1", "c1").await.unwrap();
        // 收敛顺序：unlink_all_by_category → delete_category。
        assert_eq!(unlink_all_by_category(&pool, "c1").await.unwrap(), 1);
        assert_eq!(delete_category(&pool, "c1").await.unwrap(), 1);
        assert_eq!(list_categories(&pool).await.unwrap().len(), 1);
        assert!(list_categories_by_photo(&pool, "p1")
            .await
            .unwrap()
            .is_empty());
        // 二次删：分类行 0（幂等）；unlink 空联结 0 行。
        assert_eq!(delete_category(&pool, "c1").await.unwrap(), 0);
        assert_eq!(unlink_all_by_category(&pool, "c1").await.unwrap(), 0);
    }
}
