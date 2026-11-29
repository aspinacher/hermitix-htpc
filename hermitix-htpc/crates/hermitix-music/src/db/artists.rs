//! music_artist_cache 镜像仓储（03 卷 §4.3，迁移 0008）：Artist {id,name,createdAt} 极简镜像。
//! 服务端无封面/描述字段（T-MUS-07）→ cover_key 本地派生列（目录约定 + meta.thumbnails，
//! 非投影列、不同步）；只拉不写（浏览树三级 artists→albums→tracks 的拉取入口）。
//! upsert=整批单语句多行 INSERT（常量拼头+逐行占位，绝不拼值）；ON CONFLICT(id) 幂等锚。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

/// music_artist_cache 镜像行（fetched_at/updated_at 由 DB TXT_NOW 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ArtistRow {
    pub id: String,
    pub name: String,
    /// 封面 key 本地派生（T-MUS-07；服务端无封面字段；非投影列、不同步）。
    pub cover_key: Option<String>,
    /// 服务端 createdAt 镜像（随镜像刷新）。
    pub created_at: Option<String>,
    /// 本地 tombstone（服务端软删投影）。
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const UPSERT_HEAD: &str = "INSERT INTO music_artist_cache( \
     id, name, cover_key, created_at, deleted, deleted_at, fetched_at, updated_at) VALUES";

/// 单行 6 个业务列占位（created_at 走 COALESCE(?, TXT_NOW)：镜像缺省不落 NULL；\
/// fetched_at/updated_at 走 strftime TXT_NOW）；按行数重复生成，绝不拼值。
const UPSERT_ROW: &str =
    "(?,?,?, COALESCE(?, strftime('%Y-%m-%dT%H:%M:%fZ','now')),?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const UPSERT_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     name = excluded.name, cover_key = excluded.cover_key, \
     created_at = COALESCE(excluded.created_at, created_at), deleted = excluded.deleted, \
     deleted_at = excluded.deleted_at, \
     fetched_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')";

const SELECT_COLS: &str = "SELECT id, name, cover_key, created_at, deleted, deleted_at \
     FROM music_artist_cache";

/// 整批镜像 upsert（服务端刷新语义，二次执行幂等；空批直接 0 不查库）。
pub async fn upsert_artists<'e, E>(executor: E, rows: &[ArtistRow]) -> Result<u64, sqlx::Error>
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
            .bind(r.cover_key.as_deref())
            .bind(r.created_at.as_deref())
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref());
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_artist<'e, E>(executor: E, id: &str) -> Result<Option<ArtistRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<ArtistRow> = sqlx::query_as(&format!("{SELECT_COLS} WHERE id = ?"))
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 艺人清单（命中 idx_music_artist_name；排 deleted；ORDER BY name = 服务端 artists 列表口径）。
pub async fn list_artists<'e, E>(executor: E) -> Result<Vec<ArtistRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<ArtistRow> =
        sqlx::query_as(&format!("{SELECT_COLS} WHERE deleted = 0 ORDER BY name"))
            .fetch_all(executor)
            .await?;
    Ok(rows)
}
