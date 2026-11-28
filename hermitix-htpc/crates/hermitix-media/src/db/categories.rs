//! media_categories 投影仓储（03 卷 §4.1）：本地全缓存读模型。
//! 树形结构由上层按 parent_id 构建（域内树由服务端保证，客户端只读投影）。

/// media_categories 投影行。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct CategoryRow {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub icon: Option<String>,
    pub sort: i64,
    pub deleted: bool,
}

const UPSERT_HEAD: &str =
    "INSERT INTO media_categories(id, parent_id, name, icon, sort, deleted, updated_at) VALUES";

/// 单行 6 个业务列占位（updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const UPSERT_ROW: &str = "(?,?,?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const UPSERT_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     parent_id = excluded.parent_id, name = excluded.name, icon = excluded.icon, \
     sort = excluded.sort, deleted = excluded.deleted, \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

/// 整批投影 upsert（服务端刷新语义，created_at 不动，二次执行幂等）。
/// 单语句多行 INSERT：整批一次 execute（原子；executor 只消费一次，
/// &SqlitePool 与 &mut tx 均可传入，兑现 P1 同库同事务红线）。返回影响行数。
pub async fn refresh_categories<'e, E>(
    executor: E,
    rows: &[CategoryRow],
) -> Result<u64, sqlx::Error>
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
            .bind(r.parent_id.as_deref())
            .bind(&r.name)
            .bind(r.icon.as_deref())
            .bind(r.sort)
            .bind(r.deleted);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全量分类列表（按 sort, id 保序；树由上层按 parent_id 组装）。
pub async fn list_categories<'e, E>(executor: E) -> Result<Vec<CategoryRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<CategoryRow> = sqlx::query_as(
        "SELECT id, parent_id, name, icon, sort, deleted FROM media_categories \
                        ORDER BY sort, id",
    )
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 单行硬删（本地镜像服务端 MEDIA-33 硬删语义：服务端先清 MediaItem.category_id
/// 再删分类，本地缓存同调用收敛删除；幂等，不存在返 0 行）。
pub async fn delete_category<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM media_categories WHERE id = ?")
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

    fn cat(id: &str, parent_id: Option<&str>, name: &str, sort: i64) -> CategoryRow {
        CategoryRow {
            id: id.into(),
            parent_id: parent_id.map(Into::into),
            name: name.into(),
            icon: None,
            sort,
            deleted: false,
        }
    }

    /// 父子两级 upsert 后按 sort 保序读出；二次 refresh 幂等。
    #[tokio::test]
    async fn refresh_categories_parent_child_and_order() {
        let pool = pool().await;
        let rows = vec![
            cat("c2", Some("c1"), "动画", 20),
            cat("c1", None, "电影", 10),
        ];
        assert_eq!(refresh_categories(&pool, &rows).await.unwrap(), 2);
        assert_eq!(refresh_categories(&pool, &rows).await.unwrap(), 2);
        let listed = list_categories(&pool).await.unwrap();
        assert_eq!(
            listed.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec!["c1", "c2"]
        );
        assert_eq!(listed[1].parent_id.as_deref(), Some("c1"));
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM media_categories")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 2);
    }

    /// delete_category：硬删后列表不含该行；幂等（二次删 0 行）。
    #[tokio::test]
    async fn delete_category_hard_removes_row() {
        let pool = pool().await;
        let rows = vec![
            cat("c1", None, "电影", 10),
            cat("c2", Some("c1"), "动画", 20),
        ];
        refresh_categories(&pool, &rows).await.unwrap();
        assert_eq!(delete_category(&pool, "c1").await.unwrap(), 1);
        let listed: Vec<String> = list_categories(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(listed, vec!["c2".to_string()]);
        assert_eq!(delete_category(&pool, "c1").await.unwrap(), 0, "幂等");
    }
}
