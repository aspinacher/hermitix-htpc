//! 歌单双表仓储（03 卷 §4.3，迁移 0008）：music_playlists（镜像 + MUS-03 家庭共建 LWW 实体）
//! 与 music_playlist_tracks（本地累积态 + D-MUS-03 忠实镜像）。
//! LWW 口径：`updated_at` 为主比较键（games 同款 §5.3），所有写路径（rename/set_shared/
//! soft_delete/镜像刷新）一律 MAX(旧值, now) 单调不回退；`shared=1` 家庭共建多 Profile 同写。
//! D-MUS-02：服务端写路由无属主校验 → 客户端不做越权兜底（服务端行为照实反射）；
//! 本地侧 RT-9 收紧：读口一律 `user_id=?` 属主过滤（shared=1 家庭共建面按设计放行
//! ——MUS-24 多 Profile 同写），写口（rename/set_shared/soft_delete/add_track/remove_track）
//! 同样按属主/共建面收敛，防本地镜像跨用户污染（本地卫生，非服务端策略覆写）。
//! D-MUS-03：曲目可重复入队、`DELETE /tracks/{trackId}` 一次删全部同曲目行
//! → **不建 (playlist_id,track_id) 唯一索引**（idx_music_plt_track 非唯一正是服务该删除语义），
//! `idx_music_plt_list` 按 position 保序；position 从 1 递增=max+1（重复入队各自占位）。
//! T-MUS-03：无读取端点 → 写入即本地累积为展示源，dirty=1 标记待服务端确认（重推后清零）。
//! upsert=整批单语句多行 INSERT（常量拼头+逐行占位，绝不拼值）；ON CONFLICT(id) 幂等锚。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

// ====== music_playlists（镜像 + LWW） ======

/// music_playlists 镜像行（fetched_at/updated_at 由 DB 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PlaylistRow {
    pub id: String,
    /// 归属（D-MUS-02 仅读取侧过滤与 LWW 归属，不做越权兜底）。
    pub user_id: String,
    pub name: String,
    /// 1=家庭共建（多 Profile 同写；冲突合并走 §5.3 LWW）。
    pub shared: bool,
    /// 服务端 createdAt 镜像（随镜像刷新）。
    pub created_at: Option<String>,
    /// 本地 tombstone（服务端软删投影）。
    pub deleted: bool,
    pub deleted_at: Option<String>,
}

const UPSERT_HEAD: &str = "INSERT INTO music_playlists( \
     id, user_id, name, shared, created_at, deleted, deleted_at, updated_at) VALUES";

/// 单行 7 个业务列占位（created_at 走 COALESCE(?, TXT_NOW)：镜像缺省不落 NULL；
/// updated_at 走 MAX(COALESCE(旧值,''),now)：LWW 主比较键单调不回退，新行无旧值时退化为 now）；
/// 按行数重复生成，绝不拼值。
const UPSERT_ROW: &str = "(?,?,?,?, COALESCE(?, strftime('%Y-%m-%dT%H:%M:%fZ','now')),?,?, \
     MAX(COALESCE((SELECT updated_at FROM music_playlists WHERE id = ?), ''), \
     strftime('%Y-%m-%dT%H:%M:%fZ','now')))";

const UPSERT_TAIL: &str = " \
     ON CONFLICT(id) DO UPDATE SET \
     user_id = excluded.user_id, name = excluded.name, shared = excluded.shared, \
     created_at = COALESCE(excluded.created_at, created_at), deleted = excluded.deleted, \
     deleted_at = excluded.deleted_at, \
     updated_at = MAX(updated_at, strftime('%Y-%m-%dT%H:%M:%fZ','now'))";

const SELECT_COLS: &str = "SELECT id, user_id, name, shared, created_at, deleted, deleted_at \
     FROM music_playlists";

/// 整批镜像 upsert（服务端刷新语义，updated_at 单调不回退，二次执行幂等；空批直接 0 不查库）。
pub async fn upsert_playlists<'e, E>(executor: E, rows: &[PlaylistRow]) -> Result<u64, sqlx::Error>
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
            .bind(&r.user_id)
            .bind(&r.name)
            .bind(r.shared)
            .bind(r.created_at.as_deref())
            .bind(r.deleted)
            .bind(r.deleted_at.as_deref())
            // 第 8 个占位 = UPSERT_ROW 子查询里的 id（新行无旧值，MAX 退化为 now）。
            .bind(&r.id);
    }
    let res = q.execute(executor).await?;
    Ok(res.rows_affected())
}

/// 全列回读（单 id；不存在返 None；含 tombstone 行，供 UI 层兜底展示）。
/// 写路径原语——**无属主过滤**（upsert 前置 existing 合并本地列、删除后回读等）；
/// 用户可见读口一律走 `get_playlist_visible`。
pub async fn get_playlist<'e, E>(executor: E, id: &str) -> Result<Option<PlaylistRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<PlaylistRow> = sqlx::query_as(&format!("{SELECT_COLS} WHERE id = ?"))
        .bind(id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

/// 属主可见读口（单 id：`id = ? AND user_id = ?`；他人歌单 None=不可见，
/// 服务端 SEC 族 404 语义客户端镜像；含 tombstone 行——tombstone 仍属原属主）。
/// shared 家庭共建面的他人歌单不经本口（读口按属主；共建列表面见 list_shared_playlists）。
pub async fn get_playlist_visible<'e, E>(
    executor: E,
    user_id: &str,
    id: &str,
) -> Result<Option<PlaylistRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<PlaylistRow> =
        sqlx::query_as(&format!("{SELECT_COLS} WHERE id = ? AND user_id = ?"))
            .bind(id)
            .bind(user_id)
            .fetch_optional(executor)
            .await?;
    Ok(row)
}

/// 我的歌单（命中 idx_music_pl_user；排 deleted；updated_at 倒序=LWW 最新态在前）。
pub async fn list_playlists<'e, E>(
    executor: E,
    user_id: &str,
) -> Result<Vec<PlaylistRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<PlaylistRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE user_id = ? AND deleted = 0 ORDER BY updated_at DESC"
    ))
    .bind(user_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 家庭共建歌单（命中 idx_music_pl_shared：shared=1、排 deleted；MUS-03 多 Profile 同写面）。
pub async fn list_shared_playlists<'e, E>(executor: E) -> Result<Vec<PlaylistRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<PlaylistRow> = sqlx::query_as(&format!(
        "{SELECT_COLS} WHERE shared = 1 AND deleted = 0 ORDER BY updated_at DESC"
    ))
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 重命名（LWW 写路径：updated_at=MAX(旧值,now) 单调不回退；仅命中存活行，返 1/0）。
/// RT-9：`user_id=?` 属主收敛——他人歌单改名不得经本口发生（命中 0=越权不可见）。
pub async fn rename_playlist<'e, E>(
    executor: E,
    user_id: &str,
    id: &str,
    name: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE music_playlists SET name = ?, \
         updated_at = MAX(updated_at, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
         WHERE id = ? AND user_id = ? AND deleted = 0",
    )
    .bind(name)
    .bind(id)
    .bind(user_id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 共享开关（LWW 写路径同上；MUS-03 家庭共建开关）。
/// RT-9：`user_id=?` 属主收敛——共建开关权归属主（他人不得经本口翻改）。
pub async fn set_playlist_shared<'e, E>(
    executor: E,
    user_id: &str,
    id: &str,
    shared: bool,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE music_playlists SET shared = ?, \
         updated_at = MAX(updated_at, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
         WHERE id = ? AND user_id = ? AND deleted = 0",
    )
    .bind(shared)
    .bind(id)
    .bind(user_id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 本地 tombstone（deleted=1 + deleted_at=now + updated_at 单调；仅命中存活行；幂等返 0）。
/// RT-9：`user_id=?` 属主收敛——他人歌单本地 tombstone 不得经本口发生（服务端行为
/// 由 D-MUS-02 照实反射；本地镜像卫生防跨用户污染）。
pub async fn soft_delete_playlist<'e, E>(
    executor: E,
    user_id: &str,
    id: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE music_playlists SET deleted = 1, \
         deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = MAX(updated_at, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
         WHERE id = ? AND user_id = ? AND deleted = 0",
    )
    .bind(id)
    .bind(user_id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

// ====== music_playlist_tracks（本地累积态 + D-MUS-03 忠实镜像） ======

/// music_playlist_tracks 行（created_at/updated_at 由 DB TXT_NOW 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PlaylistTrackRow {
    /// 行 id（AUTOINCREMENT；D-MUS-03 语境下唯一可单条定位的键）。
    pub id: i64,
    pub playlist_id: String,
    pub track_id: String,
    /// 从 1 递增=max+1（重复入队各自占位）。
    pub position: i64,
    /// 1=本地已写、待服务端确认（写后即累积；重推后清零）。
    pub dirty: bool,
}

/// 歌单曲目清单的 JOIN 投影（t. 前缀消歧义：music_playlists 同有 id 列）。
const TRACK_JOIN_SELECT_COLS: &str = "SELECT t.id, t.playlist_id, t.track_id, t.position, \
     t.dirty FROM music_playlist_tracks t";

/// 追加曲目（position=max+1；**允许重复 track_id**——D-MUS-03 忠实镜像，无唯一约束）。
/// dirty=1 标记本地已写待服务端确认；返回新行 id。
/// RT-9：歌单可见面 `user_id=? OR shared=1`（属主 + MUS-24 家庭共建多 Profile 同写）——
/// 歌单不可见（他人私有/不存在/已 tombstone）返 None，本地不落行（防跨用户写入）。
pub async fn add_track<'e, E>(
    executor: E,
    user_id: &str,
    playlist_id: &str,
    track_id: &str,
) -> Result<Option<i64>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<i64> = sqlx::query_scalar(
        "INSERT INTO music_playlist_tracks(playlist_id, track_id, position, dirty) \
         SELECT ?, ?, (SELECT COALESCE(MAX(position), 0) + 1 \
                       FROM music_playlist_tracks WHERE playlist_id = ?), 1 \
         WHERE EXISTS( \
             SELECT 1 FROM music_playlists \
             WHERE id = ? AND deleted = 0 AND (user_id = ? OR shared = 1) \
         ) \
         RETURNING id",
    )
    .bind(playlist_id)
    .bind(track_id)
    .bind(playlist_id)
    .bind(playlist_id)
    .bind(user_id)
    .fetch_optional(executor)
    .await?;
    Ok(row)
}

/// 移除曲目（按 playlist_id+track_id 一次删全部同曲目行——D-MUS-03 删除语义，
/// 非唯一索引 idx_music_plt_track 正是服务该语义）；返回删除行数（重复入队的行一并删）。
/// RT-9：歌单可见面同 add_track（`user_id=? OR shared=1`）——他人私有歌单内的行删不得。
pub async fn remove_track<'e, E>(
    executor: E,
    user_id: &str,
    playlist_id: &str,
    track_id: &str,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "DELETE FROM music_playlist_tracks WHERE playlist_id = ? AND track_id = ? \
         AND EXISTS( \
             SELECT 1 FROM music_playlists \
             WHERE id = ? AND deleted = 0 AND (user_id = ? OR shared = 1) \
         )",
    )
    .bind(playlist_id)
    .bind(track_id)
    .bind(playlist_id)
    .bind(user_id)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 歌单曲目清单（命中 idx_music_plt_list：playlist_id + position 升序）。
/// RT-9：JOIN 歌单可见面 `p.user_id = ? OR p.shared = 1`（属主 + 家庭共建面）——
/// 他人私有歌单内容不可见；tombstone 歌单行仍带出（本地累积态忠实保留，同写路径口径）。
pub async fn list_tracks<'e, E>(
    executor: E,
    user_id: &str,
    playlist_id: &str,
) -> Result<Vec<PlaylistTrackRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let rows: Vec<PlaylistTrackRow> = sqlx::query_as(&format!(
        "{TRACK_JOIN_SELECT_COLS} JOIN music_playlists p ON p.id = t.playlist_id \
         WHERE t.playlist_id = ? AND (p.user_id = ? OR p.shared = 1) ORDER BY t.position"
    ))
    .bind(playlist_id)
    .bind(user_id)
    .fetch_all(executor)
    .await?;
    Ok(rows)
}

/// 取消行待推标记（服务端确认后 dirty 清零；仅命中 dirty=1 行；幂等返 0）。
pub async fn clear_dirty<'e, E>(executor: E, row_id: i64) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "UPDATE music_playlist_tracks SET dirty = 0, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ? AND dirty = 1",
    )
    .bind(row_id)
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

    fn pl(id: &str, name: &str, shared: bool) -> PlaylistRow {
        pl_as(id, "u1", name, shared)
    }

    /// 属主可变夹具（RT-9 隔离断言用：u2 行对 u1 读口不可见）。
    fn pl_as(id: &str, user_id: &str, name: &str, shared: bool) -> PlaylistRow {
        PlaylistRow {
            id: id.into(),
            user_id: user_id.into(),
            name: name.into(),
            shared,
            created_at: Some("2026-10-01T00:00:00.000Z".into()),
            deleted: false,
            deleted_at: None,
        }
    }

    async fn updated_at(pool: &SqlitePool, id: &str) -> String {
        sqlx::query_scalar("SELECT updated_at FROM music_playlists WHERE id = ?")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    /// 歌单镜像 upsert + LWW updated_at 单调（rename/set_shared/soft_delete 均不回退）+ 列表过滤。
    #[tokio::test]
    async fn playlist_upsert_and_lww_monotone() {
        let pool = pool().await;
        assert_eq!(
            upsert_playlists(&pool, &[pl("p1", "夜跑", false)])
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            upsert_playlists(&pool, &[pl("p1", "夜跑", false)])
                .await
                .unwrap(),
            1
        );
        assert_eq!(upsert_playlists(&pool, &[]).await.unwrap(), 0);
        let first = updated_at(&pool, "p1").await;
        assert!(!first.is_empty(), "upsert 新行 updated_at 不得为 NULL");
        // rename / set_shared：updated_at 单调不回退（LWW 主比较键）。
        assert_eq!(
            rename_playlist(&pool, "u1", "p1", "夜跑二号")
                .await
                .unwrap(),
            1
        );
        let renamed = updated_at(&pool, "p1").await;
        assert!(renamed >= first, "LWW updated_at 单调不减");
        assert_eq!(
            set_playlist_shared(&pool, "u1", "p1", true).await.unwrap(),
            1
        );
        let shared_at = updated_at(&pool, "p1").await;
        assert!(shared_at >= renamed);
        assert_eq!(
            get_playlist(&pool, "p1").await.unwrap().unwrap(),
            PlaylistRow {
                id: "p1".into(),
                user_id: "u1".into(),
                name: "夜跑二号".into(),
                shared: true,
                created_at: Some("2026-10-01T00:00:00.000Z".into()),
                deleted: false,
                deleted_at: None,
            }
        );
        // shared=1 后进家庭共建清单（idx_music_pl_shared）。
        assert_eq!(list_shared_playlists(&pool).await.unwrap().len(), 1);
        // soft_delete：列表排除、get 仍可见；重复删返 0。
        upsert_playlists(&pool, &[pl("p2", "通勤", false)])
            .await
            .unwrap();
        assert_eq!(list_playlists(&pool, "u1").await.unwrap().len(), 2);
        assert_eq!(soft_delete_playlist(&pool, "u1", "p1").await.unwrap(), 1);
        assert_eq!(soft_delete_playlist(&pool, "u1", "p1").await.unwrap(), 0);
        let live = list_playlists(&pool, "u1").await.unwrap();
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].id, "p2");
        assert!(get_playlist(&pool, "p1").await.unwrap().unwrap().deleted);
        assert!(list_playlists(&pool, "u2").await.unwrap().is_empty());
        assert_eq!(
            rename_playlist(&pool, "u1", "p1", "x").await.unwrap(),
            0,
            "tombstone 行不可改名"
        );
        // RT-9 属主收敛：u2 的行 u1 写口全打不中（越权不可见=0）。
        upsert_playlists(&pool, &[pl_as("po", "u2", "他人", false)])
            .await
            .unwrap();
        assert_eq!(rename_playlist(&pool, "u1", "po", "x").await.unwrap(), 0);
        assert_eq!(
            set_playlist_shared(&pool, "u1", "po", true).await.unwrap(),
            0
        );
        assert_eq!(soft_delete_playlist(&pool, "u1", "po").await.unwrap(), 0);
        assert!(get_playlist_visible(&pool, "u1", "po")
            .await
            .unwrap()
            .is_none());
        assert!(get_playlist_visible(&pool, "u2", "po")
            .await
            .unwrap()
            .is_some());
        // 写路径原语 get_playlist 无过滤（upsert 前置/删除后回读）。
        assert!(get_playlist(&pool, "po").await.unwrap().is_some());
    }

    /// D-MUS-03 忠实镜像：重复入队两条同曲目行（无唯一索引）+ 一次删全部同曲目行 + position 递增。
    #[tokio::test]
    async fn playlist_tracks_duplicates_and_remove_all() {
        let pool = pool().await;
        upsert_playlists(&pool, &[pl("p1", "夜跑", false)])
            .await
            .unwrap();
        let r1 = add_track(&pool, "u1", "p1", "t1")
            .await
            .unwrap()
            .expect("属主歌单应插得入");
        let r2 = add_track(&pool, "u1", "p1", "t2")
            .await
            .unwrap()
            .expect("属主歌单应插得入");
        let r3 = add_track(&pool, "u1", "p1", "t1")
            .await
            .unwrap()
            .expect("属主歌单应插得入");
        assert!(r1 < r2 && r2 < r3, "AUTOINCREMENT 单调");
        let rows = list_tracks(&pool, "u1", "p1").await.unwrap();
        assert_eq!(
            rows.iter().map(|r| r.track_id.as_str()).collect::<Vec<_>>(),
            vec!["t1", "t2", "t1"],
            "重复入队各自占位（D-MUS-03 无唯一约束）"
        );
        assert_eq!(
            rows.iter().map(|r| r.position).collect::<Vec<_>>(),
            vec![1, 2, 3],
            "position=max+1 从 1 递增"
        );
        assert!(rows.iter().all(|r| r.dirty), "本地已写、待服务端确认");
        // remove_track：按 playlist_id+track_id 一次删全部同曲目行（返删除行数）。
        assert_eq!(remove_track(&pool, "u1", "p1", "t1").await.unwrap(), 2);
        assert_eq!(remove_track(&pool, "u1", "p1", "t1").await.unwrap(), 0);
        assert_eq!(remove_track(&pool, "u1", "p1", "t9").await.unwrap(), 0);
        let rest = list_tracks(&pool, "u1", "p1").await.unwrap();
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].track_id, "t2");
        // clear_dirty 幂等（仅命中 dirty=1 行）。
        assert_eq!(clear_dirty(&pool, rest[0].id).await.unwrap(), 1);
        assert_eq!(clear_dirty(&pool, rest[0].id).await.unwrap(), 0);
        assert!(!list_tracks(&pool, "u1", "p1").await.unwrap()[0].dirty);
        // 另一歌单隔离。
        assert!(list_tracks(&pool, "u1", "p9").await.unwrap().is_empty());
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }

    /// RT-9 歌单曲目属主隔离：他人私有歌单 add/remove/list 全不可见（None/0/空）；
    /// shared=1 家庭共建面按设计放行（MUS-24 多 Profile 同写同读）。
    #[tokio::test]
    async fn playlist_tracks_owner_isolation_with_shared_face() {
        let pool = pool().await;
        upsert_playlists(
            &pool,
            &[
                pl_as("po", "u2", "他人私有", false),
                pl_as("ps", "u2", "家庭共建", true),
            ],
        )
        .await
        .unwrap();
        // 他人私有：add 返 None（不落行）+ remove 0 + list 空。
        assert!(add_track(&pool, "u1", "po", "t1").await.unwrap().is_none());
        assert_eq!(remove_track(&pool, "u1", "po", "t1").await.unwrap(), 0);
        assert!(list_tracks(&pool, "u1", "po").await.unwrap().is_empty());
        // 不存在歌单同样 None。
        assert!(add_track(&pool, "u1", "ghost", "t1")
            .await
            .unwrap()
            .is_none());
        // shared 共建面：u1 可写可读（MUS-24 设计内跨用户语义）。
        let row = add_track(&pool, "u1", "ps", "t1")
            .await
            .unwrap()
            .expect("共建歌单应插得入");
        assert!(row > 0);
        assert_eq!(list_tracks(&pool, "u1", "ps").await.unwrap().len(), 1);
        assert_eq!(list_tracks(&pool, "u2", "ps").await.unwrap().len(), 1);
        assert_eq!(remove_track(&pool, "u1", "ps", "t1").await.unwrap(), 1);
        // 属主 u2 对自己私有歌单照常可写。
        assert!(add_track(&pool, "u2", "po", "t1").await.unwrap().is_some());
        assert_eq!(list_tracks(&pool, "u2", "po").await.unwrap().len(), 1);
    }
}
