//! 冲突中心数据访问（T-E3-05）。
use sqlx::SqlitePool;

#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ConflictRow {
    pub id: i64,
    pub entity: String,
    pub entity_id: String,
    pub payload: Option<String>,
    pub created_at: String,
}

pub async fn list_conflicts(pool: &SqlitePool) -> Result<Vec<ConflictRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, entity, entity_id, payload, created_at FROM sync_conflicts ORDER BY id DESC",
    )
    .fetch_all(pool)
    .await
}

pub async fn delete_conflict(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM sync_conflicts WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}
