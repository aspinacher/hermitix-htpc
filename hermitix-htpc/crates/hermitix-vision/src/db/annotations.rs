//! annotations 投影仓储（03 卷 §4.2/db-02 §3.3 六表之五）：VIS-16 解说/手动标注本地读模型。
//! kind ∈ text|rect|arrow（DB DEFAULT 'text'）；payload=JSON（DEFAULT '{}'）；软删列 deleted。

/// payload JSON 边界校验（DDL 声明 payload 为 JSON、DEFAULT '{}'）：
/// 客户端构造的 annotation payload 在写入前过 serde_json 解析，非法 JSON 直接拒绝，
/// 避免本地缓存落下读取侧无法解析的垃圾行。
fn validate_payload(payload: &str) -> Result<(), sqlx::Error> {
    serde_json::from_str::<serde_json::Value>(payload)
        .map(|_| ())
        .map_err(|e| sqlx::Error::Protocol(format!("annotation payload 非合法 JSON: {e}")))
}

/// annotations 投影行（id, photo_id, kind, payload, deleted + 时间列）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct AnnotationRow {
    pub id: String,
    pub photo_id: String,
    /// text | rect | arrow（DDL DEFAULT 'text'）。
    pub kind: String,
    /// JSON 负载（DDL DEFAULT '{}'）。
    pub payload: String,
    pub deleted: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// 新增标注（kind/payload 由调用方给；DB DEFAULT 兜底 text/'{}'）。
pub async fn insert_annotation<'e, E>(
    executor: E,
    id: &str,
    photo_id: &str,
    kind: &str,
    payload: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    validate_payload(payload)?;
    let res = sqlx::query(
        "INSERT INTO annotations(id, photo_id, kind, payload, created_at, updated_at) \
         VALUES(?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now'))",
    )
    .bind(id)
    .bind(photo_id)
    .bind(kind)
    .bind(payload)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 改标注内容（kind/payload 覆写，updated_at 刷新；不存在返 0 行）。
pub async fn update_annotation<'e, E>(
    executor: E,
    id: &str,
    kind: &str,
    payload: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    validate_payload(payload)?;
    let res = sqlx::query(
        "UPDATE annotations SET kind = ?, payload = ?, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ?",
    )
    .bind(kind)
    .bind(payload)
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 软删标注（deleted=1；不存在返 0 行；重复软删仍刷新 updated_at）。
pub async fn soft_delete_annotation<'e, E>(executor: E, id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE annotations SET deleted = 1, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ?",
    )
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 单条回读（含已软删行；不存在返 None）。
pub async fn get_annotation<'e, E>(
    executor: E,
    id: &str,
) -> Result<Option<AnnotationRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<AnnotationRow> = sqlx::query_as(
        "SELECT id, photo_id, kind, payload, deleted, created_at, updated_at \
         FROM annotations WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(executor)
    .await?;
    Ok(row)
}

/// 照片的有效标注列表（排 deleted；命中 idx_anno_photo；按 created_at 升序）。
pub async fn list_by_photo<'e, E>(
    executor: E,
    photo_id: &str,
) -> Result<Vec<AnnotationRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<AnnotationRow> = sqlx::query_as(
        "SELECT id, photo_id, kind, payload, deleted, created_at, updated_at \
         FROM annotations WHERE photo_id = ? AND deleted = 0 ORDER BY created_at",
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

    /// insert→get 往返：kind/payload 落库，默认列由 DB DEFAULT 生成时可显式覆写。
    #[tokio::test]
    async fn insert_then_get_roundtrip() {
        let pool = pool().await;
        assert!(get_annotation(&pool, "a1").await.unwrap().is_none());
        assert_eq!(
            insert_annotation(&pool, "a1", "p1", "rect", "{\"x\":1,\"y\":2}")
                .await
                .unwrap(),
            1
        );
        let row = get_annotation(&pool, "a1").await.unwrap().unwrap();
        assert_eq!(row.photo_id, "p1");
        assert_eq!(row.kind, "rect");
        assert_eq!(row.payload, "{\"x\":1,\"y\":2}");
        assert!(!row.deleted);
    }

    /// list_by_photo 排软删 + 按 created_at 升序；update 覆写内容。
    #[tokio::test]
    async fn list_by_photo_excludes_deleted_and_update_overwrites() {
        let pool = pool().await;
        insert_annotation(&pool, "a1", "p1", "text", "{\"t\":\"解说一\"}")
            .await
            .unwrap();
        insert_annotation(&pool, "a2", "p1", "arrow", "{}")
            .await
            .unwrap();
        insert_annotation(&pool, "a3", "p2", "text", "{}")
            .await
            .unwrap();
        let list = list_by_photo(&pool, "p1").await.unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "a1");
        assert_eq!(list[1].id, "a2");
        // update 覆写：a1 从 text 改为 rect。
        assert_eq!(
            update_annotation(&pool, "a1", "rect", "{\"x\":9}")
                .await
                .unwrap(),
            1
        );
        let row = get_annotation(&pool, "a1").await.unwrap().unwrap();
        assert_eq!(row.kind, "rect");
        assert_eq!(row.payload, "{\"x\":9}");
        // 不存在 id：0 行。
        assert_eq!(
            update_annotation(&pool, "nope", "text", "{}")
                .await
                .unwrap(),
            0
        );
    }

    /// 非法 JSON payload 在写入前被拒绝（边界校验），行不落库。
    #[tokio::test]
    async fn insert_rejects_malformed_json_payload() {
        let pool = pool().await;
        assert!(insert_annotation(&pool, "a1", "p1", "text", "not-json")
            .await
            .is_err());
        assert!(update_annotation(&pool, "a1", "text", "{oops}")
            .await
            .is_err());
        assert!(get_annotation(&pool, "a1").await.unwrap().is_none());
        // 合法 JSON（含空对象）通过。
        assert_eq!(
            insert_annotation(&pool, "a2", "p1", "text", "{}")
                .await
                .unwrap(),
            1
        );
    }

    /// 软删后 list 不含，但 get 仍可见（回收/审计视角）；幂等。
    #[tokio::test]
    async fn soft_delete_hides_from_list_but_get_visible() {
        let pool = pool().await;
        insert_annotation(&pool, "a1", "p1", "text", "{}")
            .await
            .unwrap();
        assert_eq!(soft_delete_annotation(&pool, "a1").await.unwrap(), 1);
        assert!(list_by_photo(&pool, "p1").await.unwrap().is_empty());
        let row = get_annotation(&pool, "a1").await.unwrap().unwrap();
        assert!(row.deleted);
        // 重复软删仍返回 1（行在，updated_at 刷新）；不存在 id 返 0。
        assert_eq!(soft_delete_annotation(&pool, "a1").await.unwrap(), 1);
        assert_eq!(soft_delete_annotation(&pool, "nope").await.unwrap(), 0);
    }
}
