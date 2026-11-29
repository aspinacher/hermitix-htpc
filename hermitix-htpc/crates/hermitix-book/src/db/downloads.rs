//! book_downloads 离线下载任务态仓储（03 卷 §4.4，迁移 0009）：BOO-25 离线下载。
//! 本体在 cache/downloads 由 net::download 管，本表只记任务与完成度（stage/bytes_done/
//! file_size/error/retry）；下载完成翻转 books.offline（镜像表标记，生命周期归本表）。
//! stage 四值闭集 queued/downloading/done/failed（DB CHECK）；状态机合法迁移：
//! queued→{downloading,failed}、downloading→{done,failed}、failed→{downloading}（重试重排）、
//! done 为终态（本地表无服务端对账，禁倒退造假）。local_path 为 §9 **敏感列**：禁入日志
//! （仓储层只落库不外泄；业务层日志/异常信息须脱敏，error 文案也不得夹带路径）。
//! upsert 幂等锚=ON CONFLICT(id)：镜像列 LWW（created_at=COALESCE 兜底、
//! updated_at=MAX(excluded, book_downloads) 单调不减）。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

/// book_downloads 行（created_at/updated_at 显式入投影以支撑 LWW 比较）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct DownloadRow {
    /// 客户端任务 id（UUIDv4，P6）。
    pub id: String,
    pub user_id: String,
    pub book_id: String,
    /// queued/downloading/done/failed 四值闭集（DB CHECK）。
    pub stage: String,
    pub bytes_done: i64,
    pub file_size: Option<i64>,
    /// §9 敏感列（绝对/相对本地路径；禁入日志）。
    pub local_path: Option<String>,
    pub error: Option<String>,
    pub retry: i64,
    pub created_at: Option<String>,
    /// LWW 显式 stamp（None → DB TXT_NOW；冲突时 MAX 防回退）。
    pub updated_at: Option<String>,
}

const SELECT_COLS: &str = "SELECT id, user_id, book_id, stage, bytes_done, file_size, \
     local_path, error, retry, created_at, updated_at FROM book_downloads";

/// upsert 一条下载任务（幂等锚 ON CONFLICT(id)；镜像列 LWW，二次执行不换 created_at、
/// updated_at 不回退）。本地任务态=末次写入为准（stage/进度/error 随行覆写）。
pub async fn upsert_download<'e, E>(executor: E, row: &DownloadRow) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO book_downloads(id, user_id, book_id, stage, bytes_done, file_size, \
         local_path, error, retry, created_at, updated_at) \
         VALUES(?,?,?,?,?,?,?,?,?, \
         COALESCE(?, strftime('%Y-%m-%dT%H:%M:%fZ','now')), \
         COALESCE(?, strftime('%Y-%m-%dT%H:%M:%fZ','now'))) \
         ON CONFLICT(id) DO UPDATE SET \
         user_id = excluded.user_id, book_id = excluded.book_id, stage = excluded.stage, \
         bytes_done = excluded.bytes_done, file_size = excluded.file_size, \
         local_path = excluded.local_path, error = excluded.error, retry = excluded.retry, \
         created_at = COALESCE(book_downloads.created_at, excluded.created_at), \
         updated_at = MAX(excluded.updated_at, book_downloads.updated_at)",
    )
    .bind(&row.id)
    .bind(&row.user_id)
    .bind(&row.book_id)
    .bind(&row.stage)
    .bind(row.bytes_done)
    .bind(row.file_size)
    .bind(row.local_path.as_deref())
    .bind(row.error.as_deref())
    .bind(row.retry)
    .bind(row.created_at.as_deref())
    .bind(row.updated_at.as_deref())
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None）。
pub async fn get_download<'e, E>(executor: E, id: &str) -> Result<Option<DownloadRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<DownloadRow> = sqlx::query_as(&format!("{SELECT_COLS} WHERE id = ?"))
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 按 stage 取任务（命中 idx_book_dl_stage；created_at 升序=先入先出；limit 截断队列消费）。
pub async fn list_by_stage<'e, E>(
    executor: E,
    stage: &str,
    limit: i64,
) -> Result<Vec<DownloadRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<DownloadRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE stage = ? ORDER BY created_at, id LIMIT ?"
    ))
    .bind(stage)
    .bind(limit)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 用户的下载任务（命中 idx_book_dl_user；updated_at 倒序）。
pub async fn list_by_user<'e, E>(
    executor: E,
    user_id: &str,
) -> Result<Vec<DownloadRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<DownloadRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE user_id = ? ORDER BY updated_at DESC, id"
    ))
    .bind(user_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 状态机迁移（单语句 CASE 守卫：合法边才放行；非法迁移/同 stage no-op/不存在 id 均返 0 行，
/// 不落库不损伤数据）。返 1=迁移成功并刷新 updated_at。
/// 合法边：queued→{downloading,failed}、downloading→{done,failed}、failed→{downloading}
/// （done 终态禁倒退、queued 禁跳步直达 done；DB CHECK 另有 stage 四值闭集兜底）。
pub async fn set_stage<'e, E>(executor: E, id: &str, stage: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE book_downloads SET stage = ?, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND CASE ? \
         WHEN 'downloading' THEN stage IN ('queued','failed') \
         WHEN 'done'        THEN stage = 'downloading' \
         WHEN 'failed'      THEN stage IN ('queued','downloading') \
         ELSE 0 END",
    )
    .bind(stage)
    .bind(id)
    .bind(stage)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}
/// 进度推进（bytes_done 只增不减 + file_size 随行刷新 + updated_at；单调防回退）。
pub async fn update_progress<'e, E>(
    executor: E,
    id: &str,
    bytes_done: i64,
    file_size: Option<i64>,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE book_downloads SET \
         bytes_done = MAX(bytes_done, ?), file_size = COALESCE(?, file_size), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ?",
    )
    .bind(bytes_done)
    .bind(file_size)
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 失败登记（stage=failed + error + retry+1；error 文案禁夹带 local_path，§9 敏感列脱敏）。
/// **状态机守卫**：仅 queued/downloading→failed 合法；done 终态禁倒退（重复 set_error 于
/// 终态行返 0，与 set_stage CASE 守卫/complete_download downloading 守卫同判据——
/// 迟到错误回调不得把已完成任务打回 failed）。
pub async fn set_error<'e, E>(executor: E, id: &str, error: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE book_downloads SET stage = 'failed', error = ?, retry = retry + 1, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') \
         WHERE id = ? AND stage <> 'done'",
    )
    .bind(error)
    .bind(id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 下载完成收敛（stage=done + local_path 落库 + error 清空；RETURNING book_id 供调用方
/// **同一事务内**再翻 books.offline（books::set_offline）——「本体在缓存、标记在镜像表」
/// 的双表一致由调用方以 pool.begin() 编排，兑现 P1 同库同事务红线。
/// 非 downloading 态/不存在 id 返 None（幂等：重复 complete 返 None）。
pub async fn complete_download<'e, E>(
    executor: E,
    id: &str,
    local_path: Option<&str>,
) -> Result<Option<String>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let book_id: Option<String> = sqlx::query_scalar(
        "UPDATE book_downloads SET stage = 'done', local_path = ?, error = NULL, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') \
         WHERE id = ? AND stage = 'downloading' RETURNING book_id",
    )
    .bind(local_path)
    .bind(id)
    .fetch_optional(executor)
    .await?;
    Ok(book_id)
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

    fn task(id: &str, book: &str) -> DownloadRow {
        DownloadRow {
            id: id.into(),
            user_id: "u1".into(),
            book_id: book.into(),
            stage: "queued".into(),
            bytes_done: 0,
            file_size: None,
            local_path: None,
            error: None,
            retry: 0,
            created_at: None,
            updated_at: None,
        }
    }

    /// upsert roundtrip + LWW：全列一致 + 二次幂等 + created_at 兜底保留 + stamp 防回退 +
    /// local_path 原样存取（§9 敏感列只落库，日志脱敏归业务层）。
    #[tokio::test]
    async fn download_upsert_roundtrip_and_lww() {
        let pool = pool().await;
        let mut t = task("d1", "b1");
        t.file_size = Some(8192);
        t.local_path = Some("cache/downloads/b1.pdf".into());
        assert_eq!(upsert_download(&pool, &t).await.unwrap(), 1);
        let read = get_download(&pool, "d1").await.unwrap().expect("应读到");
        // created_at/updated_at 由 DB TXT_NOW 自管（写入 None、回读 Some），归一后逐列等值。
        let expected = DownloadRow {
            created_at: read.created_at.clone(),
            updated_at: read.updated_at.clone(),
            ..t.clone()
        };
        assert_eq!(read, expected, "除 DB 自管时间戳外全列一致");
        assert_eq!(upsert_download(&pool, &t).await.unwrap(), 1, "二次幂等");
        // 同 stamp 幂等回写不换 created_at。
        let created_first = read.created_at.clone();
        upsert_download(&pool, &t).await.unwrap();
        assert_eq!(
            get_download(&pool, "d1").await.unwrap().unwrap().created_at,
            created_first
        );
        // LWW：未来 stamp 不回退。
        let future = DownloadRow {
            updated_at: Some("2030-01-01T00:00:00.000Z".into()),
            ..task("d2", "b2")
        };
        upsert_download(&pool, &future).await.unwrap();
        upsert_download(&pool, &task("d2", "b2")).await.unwrap();
        assert_eq!(
            get_download(&pool, "d2")
                .await
                .unwrap()
                .unwrap()
                .updated_at
                .as_deref(),
            Some("2030-01-01T00:00:00.000Z"),
            "MAX(excluded, book_downloads) 防回退"
        );
        assert!(get_download(&pool, "nope").await.unwrap().is_none());
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }

    /// 状态机：queued→downloading→进度→done 全合法 + complete_download 返 book_id 且
    /// 同事务内 books::set_offline 翻镜像 + 非法迁移（done→downloading / queued→done /
    /// downloading→queued 倒退）拒收返 0 + failed→downloading 重试重排 +
    /// 同 stage no-op + 不存在 id 返 0。
    #[tokio::test]
    async fn download_state_machine() {
        let pool = pool().await;
        upsert_download(&pool, &task("d1", "b1")).await.unwrap();
        assert_eq!(set_stage(&pool, "d1", "downloading").await.unwrap(), 1);
        assert_eq!(
            update_progress(&pool, "d1", 2048, Some(8192))
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            update_progress(&pool, "d1", 1024, None).await.unwrap(),
            1,
            "bytes_done 只增不减"
        );
        let mid = get_download(&pool, "d1").await.unwrap().unwrap();
        assert_eq!(mid.bytes_done, 2048);
        assert_eq!(mid.file_size, Some(8192));
        // downloading→done 合法；complete_download 返 book_id，同事务内翻镜像 offline。
        assert_eq!(set_stage(&pool, "d1", "done").await.unwrap(), 1);
        upsert_download(&pool, &task("d2", "b1")).await.unwrap();
        set_stage(&pool, "d2", "downloading").await.unwrap();
        // 同库同事务（P1）：任务态收敛 + 镜像 offline 翻转一次提交。
        let mut tx = pool.begin().await.unwrap();
        let flipped = complete_download(&mut *tx, "d2", Some("cache/downloads/b1.pdf"))
            .await
            .unwrap();
        assert_eq!(flipped.as_deref(), Some("b1"), "RETURNING book_id");
        crate::db::books::set_offline(&mut *tx, "b1", true)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            get_download(&pool, "d2").await.unwrap().unwrap().stage,
            "done"
        );
        assert_eq!(
            get_download(&pool, "d2")
                .await
                .unwrap()
                .unwrap()
                .local_path
                .as_deref(),
            Some("cache/downloads/b1.pdf")
        );
        // 幂等：重复 complete 返 None（stage 已非 downloading）。
        assert!(
            complete_download(&pool, "d2", None)
                .await
                .unwrap()
                .is_none(),
            "重复 complete 幂等"
        );
        // 非法迁移：done 为终态 + queued 不得直达 done。
        assert_eq!(
            set_stage(&pool, "d1", "downloading").await.unwrap(),
            0,
            "done 终态禁倒退"
        );
        upsert_download(
            &pool,
            &DownloadRow {
                id: "d4".into(),
                ..task("d4", "b4")
            },
        )
        .await
        .unwrap();
        assert_eq!(
            set_stage(&pool, "d4", "done").await.unwrap(),
            0,
            "queued 不得跳步直达 done"
        );
        // failed→downloading（重试重排）合法；set_error 置 failed + retry+1。
        assert_eq!(
            set_stage(&pool, "d4", "downloading").await.unwrap(),
            1,
            "queued→downloading 合法"
        );
        assert_eq!(
            set_stage(&pool, "d4", "queued").await.unwrap(),
            0,
            "downloading 禁倒退 queued"
        );
        assert_eq!(set_stage(&pool, "d4", "failed").await.unwrap(), 1);
        assert_eq!(set_error(&pool, "d4", "connection reset").await.unwrap(), 1);
        let failed = get_download(&pool, "d4").await.unwrap().unwrap();
        assert_eq!(failed.stage, "failed");
        assert_eq!(failed.retry, 1);
        assert_eq!(failed.error.as_deref(), Some("connection reset"));
        assert_eq!(
            set_stage(&pool, "d4", "downloading").await.unwrap(),
            1,
            "failed 重试重排"
        );
        // 同 stage 直达 no-op + 不存在 id 返 0。
        assert_eq!(set_stage(&pool, "d4", "downloading").await.unwrap(), 0);
        assert_eq!(set_stage(&pool, "ghost", "downloading").await.unwrap(), 0);
        // done 终态迟到错误回调不得打回 failed（set_error 状态机守卫）。
        upsert_download(&pool, &task("d5", "b5")).await.unwrap();
        set_stage(&pool, "d5", "downloading").await.unwrap();
        assert_eq!(
            complete_download(&pool, "d5", Some("cache/downloads/b5.pdf"))
                .await
                .unwrap()
                .as_deref(),
            Some("b5")
        );
        assert_eq!(
            set_error(&pool, "d5", "late failure").await.unwrap(),
            0,
            "done 终态禁倒退"
        );
        let done = get_download(&pool, "d5").await.unwrap().unwrap();
        assert_eq!(done.stage, "done");
        assert_eq!(done.retry, 0);
        assert_eq!(done.error, None);
        // 非法迁移与拒收均不损伤库。
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }

    /// 队列消费：list_by_stage（命中 idx_book_dl_stage，created_at FIFO）+ list_by_user 倒序。
    #[tokio::test]
    async fn download_queue_listing() {
        let pool = pool().await;
        upsert_download(
            &pool,
            &DownloadRow {
                id: "d1".into(),
                book_id: "b1".into(),
                ..task("d1", "b1")
            },
        )
        .await
        .unwrap();
        upsert_download(
            &pool,
            &DownloadRow {
                id: "d2".into(),
                book_id: "b2".into(),
                ..task("d2", "b2")
            },
        )
        .await
        .unwrap();
        upsert_download(
            &pool,
            &DownloadRow {
                id: "d3".into(),
                book_id: "b3".into(),
                ..task("d3", "b3")
            },
        )
        .await
        .unwrap();
        set_stage(&pool, "d2", "downloading").await.unwrap();
        let queued = list_by_stage(&pool, "queued", 10).await.unwrap();
        assert_eq!(
            queued.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(),
            vec!["d1", "d3"],
            "FIFO by created_at"
        );
        assert_eq!(list_by_stage(&pool, "queued", 1).await.unwrap().len(), 1);
        assert_eq!(
            list_by_stage(&pool, "downloading", 10).await.unwrap().len(),
            1
        );
        assert_eq!(list_by_user(&pool, "u1").await.unwrap().len(), 3);
        assert!(list_by_user(&pool, "u2").await.unwrap().is_empty());
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }
}
