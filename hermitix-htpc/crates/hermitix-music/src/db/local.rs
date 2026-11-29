//! 本地非同步三表仓储（03 卷 §4.3，迁移 0008）：music_play_queues（MUS-25 运行时队列持久化快照，
//! 恢复上次队列；队列语义运行时、快照跨重启、不同步）+ lyrics_cache（MUS-15 歌词客户端兜底，
//! 服务端端点已删；LRC 内嵌标签/同目录 .lrc；纯本地、不同步、不入 outbox）+
//! music_scan_state（scan 域级单行：态 + 最近一次计数，无独立同步对象）。
//! scan 语义警示：本域 scan **同步返回计数**（响应即含 {prefix,objects,added,refreshed,skipped}），
//! 与 vision scan `{paths?}→{started}` 异步态**不同构**（注释/状态机严禁互抄）；单行 id=1 约束
//! （同 meta.update_state），status 仅 idle/running 两态闭集。
//! 全部函数泛型 Executor：调用方可传 &pool 或 &mut tx，兑现 P1 同库同事务红线。

// ====== music_play_queues（MUS-25 队列快照；PK=user_id 单行每用户） ======

/// music_play_queues 行（created_at/updated_at 由 DB TXT_NOW 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct QueueRow {
    pub user_id: String,
    /// 有序 track_id 数组 + 上下文（来源 album/playlist）JSON。
    pub items_json: Option<String>,
    pub current_index: i64,
}

const QUEUE_SELECT_COLS: &str = "SELECT user_id, items_json, current_index \
     FROM music_play_queues";

/// 队列快照 items_json 序列化（有序 track_id 数组 → JSON 串；存储格式契约收在仓储层一处，
/// 调用方不自行拼串）。序列化不可失败（&[&str] 无自定义 Serialize），失败兜底空数组串。
pub fn encode_queue_items(track_ids: &[&str]) -> String {
    serde_json::to_string(track_ids).unwrap_or_else(|_| "[]".to_string())
}

/// 队列快照 items_json 反序列化（JSON 数组 → track_id 列表；解析失败/非数组返空表=当作无队列，
/// 不抛错——本地快照损坏不应阻断播放器启动）。
pub fn decode_queue_items(items_json: &str) -> Vec<String> {
    serde_json::from_str(items_json).unwrap_or_default()
}

/// 队列快照 upsert（按 user_id 单行；current_index 一并落盘；created_at 不动）。
pub async fn upsert_queue<'e, E>(
    executor: E,
    user_id: &str,
    items_json: Option<&str>,
    current_index: i64,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO music_play_queues(user_id, items_json, current_index) VALUES(?,?,?) \
         ON CONFLICT(user_id) DO UPDATE SET \
         items_json = excluded.items_json, current_index = excluded.current_index, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .bind(user_id)
    .bind(items_json)
    .bind(current_index)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 读队列快照（user_id 精确匹配；不存在返 None=无历史队列）。
pub async fn load_queue<'e, E>(executor: E, user_id: &str) -> Result<Option<QueueRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<QueueRow> = sqlx::query_as(&format!("{QUEUE_SELECT_COLS} WHERE user_id = ?"))
        .bind(user_id)
        .fetch_optional(executor)
        .await?;
    Ok(row)
}

// ====== lyrics_cache（MUS-15 本地歌词兜底；纯本地、不同步） ======

/// lyrics_cache 行（fetched_at/created_at/updated_at 由 DB TXT_NOW 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct LyricsRow {
    pub track_id: String,
    /// LRC 来源：embedded=内嵌标签 / sidecar=同目录 .lrc（DB CHECK 闭集）。
    pub source: String,
    pub lrc_text: Option<String>,
    pub offset_ms: Option<i64>,
}

const LYRICS_SELECT_COLS: &str = "SELECT track_id, source, lrc_text, offset_ms \
     FROM lyrics_cache";

/// 歌词兜底 upsert（source 仅允许 embedded/sidecar，越界由 DB CHECK 拒收；二次刷新幂等）。
pub async fn upsert_lyrics<'e, E>(
    executor: E,
    track_id: &str,
    source: &str,
    lrc_text: Option<&str>,
    offset_ms: Option<i64>,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO lyrics_cache(track_id, source, lrc_text, offset_ms) VALUES(?,?,?,?) \
         ON CONFLICT(track_id) DO UPDATE SET \
         source = excluded.source, lrc_text = excluded.lrc_text, offset_ms = excluded.offset_ms, \
         fetched_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .bind(track_id)
    .bind(source)
    .bind(lrc_text)
    .bind(offset_ms)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 读歌词兜底（track_id 精确匹配；不存在返 None=无内嵌/同目录歌词）。
pub async fn load_lyrics<'e, E>(
    executor: E,
    track_id: &str,
) -> Result<Option<LyricsRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<LyricsRow> =
        sqlx::query_as(&format!("{LYRICS_SELECT_COLS} WHERE track_id = ?"))
            .bind(track_id)
            .fetch_optional(executor)
            .await?;
    Ok(row)
}

// ====== music_scan_state（域级单行：态 + 最近一次计数；不同步） ======

/// scan 运行记录（单行 upsert 入参；status 仅 idle/running，越界由 DB CHECK 拒收）。
#[derive(Debug, Clone, PartialEq)]
pub struct ScanRun {
    pub status: String,
    /// 最近一次扫描前缀（music 库扫描范围口径）。
    pub last_prefix: Option<String>,
    /// {prefix,objects,added,refreshed,skipped} 五计数（ scan 同步返回，无独立同步对象）。
    pub last_objects: Option<i64>,
    pub last_added: Option<i64>,
    pub last_refreshed: Option<i64>,
    pub last_skipped: Option<i64>,
}

/// music_scan_state 行（id 恒 1；last_run_at/created_at/updated_at 由 DB TXT_NOW 自管，不入投影）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ScanStateRow {
    pub status: String,
    pub last_prefix: Option<String>,
    pub last_objects: Option<i64>,
    pub last_added: Option<i64>,
    pub last_refreshed: Option<i64>,
    pub last_skipped: Option<i64>,
    /// 最近一次 scan 时刻（TXT_NOW 自管）。
    pub last_run_at: String,
}

const SCAN_SELECT_COLS: &str = "SELECT status, last_prefix, last_objects, last_added, \
     last_refreshed, last_skipped, last_run_at FROM music_scan_state WHERE id = 1";

/// 单行 upsert（id 恒 1：ON CONFLICT(id) 为唯一写入路径；CHECK(id=1) 拒收第二行）。
/// last_run_at/updated_at 走 TXT_NOW；二次执行幂等。
pub async fn upsert_scan_state<'e, E>(executor: E, run: &ScanRun) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO music_scan_state(id, status, last_prefix, last_objects, last_added, \
         last_refreshed, last_skipped, last_run_at) \
         VALUES(1, ?, ?, ?, ?, ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
         ON CONFLICT(id) DO UPDATE SET \
         status = excluded.status, last_prefix = excluded.last_prefix, \
         last_objects = excluded.last_objects, last_added = excluded.last_added, \
         last_refreshed = excluded.last_refreshed, last_skipped = excluded.last_skipped, \
         last_run_at = strftime('%Y-%m-%dT%H:%M:%fZ','now'), \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .bind(&run.status)
    .bind(run.last_prefix.as_deref())
    .bind(run.last_objects)
    .bind(run.last_added)
    .bind(run.last_refreshed)
    .bind(run.last_skipped)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 读 scan 单行（id 恒 1；未跑过 scan 返 None）。
pub async fn read_scan_state<'e, E>(executor: E) -> Result<Option<ScanStateRow>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<ScanStateRow> = sqlx::query_as(SCAN_SELECT_COLS)
        .fetch_optional(executor)
        .await?;
    Ok(row)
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

    /// 队列快照 upsert→load roundtrip（PK=user_id 单行，二次 upsert 覆写不增行）。
    #[tokio::test]
    async fn play_queue_snapshot_roundtrip() {
        let pool = pool().await;
        assert!(load_queue(&pool, "local").await.unwrap().is_none());
        assert_eq!(
            upsert_queue(&pool, "local", Some("[\"t1\",\"t2\"]"), 1)
                .await
                .unwrap(),
            1
        );
        let q = load_queue(&pool, "local").await.unwrap().unwrap();
        assert_eq!(q.items_json.as_deref(), Some("[\"t1\",\"t2\"]"));
        assert_eq!(q.current_index, 1);
        assert_eq!(
            upsert_queue(&pool, "local", Some("[\"t3\"]"), 0)
                .await
                .unwrap(),
            1
        );
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_play_queues")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 1);
        let q2 = load_queue(&pool, "local").await.unwrap().unwrap();
        assert_eq!(q2.items_json.as_deref(), Some("[\"t3\"]"));
        assert_eq!(q2.current_index, 0);
        // 编解码助手：encode→upsert→load→decode roundtrip（格式契约收在仓储层）。
        assert_eq!(
            upsert_queue(
                &pool,
                "enc",
                Some(&encode_queue_items(&["t1", "t2", "t3"])),
                2
            )
            .await
            .unwrap(),
            1
        );
        let enc = load_queue(&pool, "enc").await.unwrap().unwrap();
        assert_eq!(
            decode_queue_items(enc.items_json.as_deref().unwrap()),
            vec!["t1", "t2", "t3"]
        );
        // 损坏 JSON：反序列化兜底空表，不抛错。
        assert_eq!(
            upsert_queue(&pool, "bad", Some("{not-json"), 0)
                .await
                .unwrap(),
            1
        );
        let bad = load_queue(&pool, "bad").await.unwrap().unwrap();
        assert!(decode_queue_items(bad.items_json.as_deref().unwrap()).is_empty());
        // 空 items（items_json 可空）。
        assert_eq!(upsert_queue(&pool, "local", None, -1).await.unwrap(), 1);
        let q3 = load_queue(&pool, "local").await.unwrap().unwrap();
        assert_eq!(q3.items_json, None);
        assert_eq!(q3.current_index, -1);
    }

    /// 歌词兜底 upsert→load + source 闭集负例（'net' 拒收）。
    #[tokio::test]
    async fn lyrics_cache_roundtrip_and_source_check() {
        let pool = pool().await;
        assert!(load_lyrics(&pool, "t1").await.unwrap().is_none());
        assert_eq!(
            upsert_lyrics(&pool, "t1", "sidecar", Some("[00:01]a"), Some(-200))
                .await
                .unwrap(),
            1
        );
        let ly = load_lyrics(&pool, "t1").await.unwrap().unwrap();
        assert_eq!(ly.source, "sidecar");
        assert_eq!(ly.lrc_text.as_deref(), Some("[00:01]a"));
        assert_eq!(ly.offset_ms, Some(-200));
        // 二次刷新幂等（同 track_id 覆写）。
        assert_eq!(
            upsert_lyrics(&pool, "t1", "embedded", Some("[00:02]b"), None)
                .await
                .unwrap(),
            1
        );
        let ly2 = load_lyrics(&pool, "t1").await.unwrap().unwrap();
        assert_eq!(ly2.source, "embedded");
        assert_eq!(ly2.offset_ms, None);
        // source 非闭集（'net'）被 DB CHECK 拒收，且不损伤库。
        assert!(upsert_lyrics(&pool, "t9", "net", None, None).await.is_err());
        assert!(load_lyrics(&pool, "t9").await.unwrap().is_none());
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }

    /// scan_state 单行 upsert→read；第二行插入被 CHECK(id=1) 拒收；status 越界拒收。
    #[tokio::test]
    async fn scan_state_single_row_and_checks() {
        let pool = pool().await;
        assert!(read_scan_state(&pool).await.unwrap().is_none());
        let run = ScanRun {
            status: "running".into(),
            last_prefix: Some("music://lib".into()),
            last_objects: Some(120),
            last_added: Some(7),
            last_refreshed: Some(3),
            last_skipped: Some(110),
        };
        assert_eq!(upsert_scan_state(&pool, &run).await.unwrap(), 1);
        let st = read_scan_state(&pool).await.unwrap().unwrap();
        assert_eq!(st.status, "running");
        assert_eq!(st.last_prefix.as_deref(), Some("music://lib"));
        assert_eq!(st.last_objects, Some(120));
        assert_eq!(st.last_added, Some(7));
        assert_eq!(st.last_refreshed, Some(3));
        assert_eq!(st.last_skipped, Some(110));
        assert!(!st.last_run_at.is_empty());
        // 单行覆写（id 恒 1，不增行）。
        let idle = ScanRun {
            status: "idle".into(),
            last_prefix: None,
            last_objects: None,
            last_added: None,
            last_refreshed: None,
            last_skipped: None,
        };
        assert_eq!(upsert_scan_state(&pool, &idle).await.unwrap(), 1);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM music_scan_state")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 1);
        assert_eq!(
            read_scan_state(&pool).await.unwrap().unwrap().status,
            "idle"
        );
        // 负例 1：第二行（id=2）被 CHECK(id = 1) 拒收。
        let second: Result<i64, _> = sqlx::query_scalar(
            "INSERT INTO music_scan_state(id, status) VALUES(2, 'idle') RETURNING id",
        )
        .fetch_one(&pool)
        .await;
        assert!(second.is_err());
        // 负例 2：status 越界（'paused'）被闭集 CHECK 拒收。
        let bad = ScanRun {
            status: "paused".into(),
            last_prefix: None,
            last_objects: None,
            last_added: None,
            last_refreshed: None,
            last_skipped: None,
        };
        assert!(upsert_scan_state(&pool, &bad).await.is_err());
        // 拒绝不损伤库：仍单行 idle。
        assert_eq!(
            read_scan_state(&pool).await.unwrap().unwrap().status,
            "idle"
        );
        assert_eq!(crate::db::quick_check(&pool).await.unwrap(), "ok");
    }
}
