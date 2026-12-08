//! media_marks 仓储（MED-25 降级链）：片头片尾跳过点本地缓存。
//! 每影片一行：手动跳过点（auto_detected=0）优先，服务端章节标记（auto_detected=1）兜底。

/// 跳过点行（media_marks 全列）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct MediaMark {
    pub media_id: String,
    pub intro_secs: Option<i64>,
    pub outro_secs: Option<i64>,
    /// 1=来自服务端章节标记（intro_start/end）；0=用户手动设置。
    pub auto_detected: bool,
    pub updated_at: String,
}

/// 按 media_id 读跳过点（不存在返回 None）。
pub async fn get_mark<'e, E>(executor: E, media_id: &str) -> Result<Option<MediaMark>, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<MediaMark> = sqlx::query_as(
        "SELECT media_id, intro_secs, outro_secs, auto_detected, updated_at \
                        FROM media_marks WHERE media_id = ?",
    )
    .bind(media_id)
    .fetch_optional(executor)
    .await?;
    Ok(row)
}

/// 写入/覆写跳过点（MED-25 降级存储 upsert，updated_at 刷新为 now）。
pub async fn set_mark<'e, E>(
    executor: E,
    media_id: &str,
    intro_secs: Option<i64>,
    outro_secs: Option<i64>,
    auto_detected: bool,
) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query(
        "INSERT INTO media_marks(media_id, intro_secs, outro_secs, auto_detected, updated_at) \
         VALUES(?,?,?,?, strftime('%Y-%m-%dT%H:%M:%fZ','now')) \
         ON CONFLICT(media_id) DO UPDATE SET \
         intro_secs = excluded.intro_secs, outro_secs = excluded.outro_secs, \
         auto_detected = excluded.auto_detected, \
         updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .bind(media_id)
    .bind(intro_secs)
    .bind(outro_secs)
    .bind(auto_detected)
    .execute(executor)
    .await?;
    Ok(res.rows_affected())
}

/// 删除跳过点（返回是否删到行）。
pub async fn clear_mark<'e, E>(executor: E, media_id: &str) -> Result<u64, sqlx::Error>
where
    E: 'e + sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let res = sqlx::query("DELETE FROM media_marks WHERE media_id = ?")
        .bind(media_id)
        .execute(executor)
        .await?;
    Ok(res.rows_affected())
}

/// 自动跳过动作（MED-25 降级链 T3 语义：intro=auto_skip 强跳；outro=提示不强跳）。
#[derive(Debug, Clone, PartialEq)]
pub enum SkipAction {
    /// 片头：自动 seek 到片头出点（auto_skip）。
    SeekTo(i64),
    /// 片尾：进片尾区间仅提示（OSD 语义，不强跳）。
    ShowOutroHint,
}

/// FM-MED-25：播放位置→跳过动作判定（纯函数；幂等防重由上层 already_handled 持有）。
pub fn auto_skip_target(
    position_secs: i64,
    mark: &MediaMark,
    already_handled: bool,
) -> Option<SkipAction> {
    if already_handled {
        return None;
    }
    if let Some(intro) = mark.intro_secs {
        if intro > 0 && position_secs < intro {
            return Some(SkipAction::SeekTo(intro));
        }
    }
    if let Some(outro) = mark.outro_secs {
        if outro > 0 && position_secs >= outro {
            return Some(SkipAction::ShowOutroHint);
        }
    }
    None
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

    /// set→get 往返：含 None 列与 auto_detected 0/1 两态。
    #[tokio::test]
    async fn set_get_roundtrip_with_nullable_columns() {
        let pool = pool().await;
        assert!(get_mark(&pool, "m1").await.unwrap().is_none());
        // 仅设 outro、intro 为 NULL、手动档。
        set_mark(&pool, "m1", None, Some(180), false).await.unwrap();
        let got = get_mark(&pool, "m1").await.unwrap().unwrap();
        assert_eq!(got.intro_secs, None);
        assert_eq!(got.outro_secs, Some(180));
        assert!(!got.auto_detected);
        // 服务端章节档覆写。
        set_mark(&pool, "m1", Some(90), Some(180), true)
            .await
            .unwrap();
        let got2 = get_mark(&pool, "m1").await.unwrap().unwrap();
        assert_eq!(got2.intro_secs, Some(90));
        assert!(got2.auto_detected);
    }

    /// set 覆写 + clear 后 None。
    #[tokio::test]
    async fn set_overwrites_then_clear() {
        let pool = pool().await;
        set_mark(&pool, "m1", Some(30), None, false).await.unwrap();
        set_mark(&pool, "m1", Some(45), Some(120), false)
            .await
            .unwrap();
        let got = get_mark(&pool, "m1").await.unwrap().unwrap();
        assert_eq!(got.intro_secs, Some(45));
        assert_eq!(got.outro_secs, Some(120));
        assert_eq!(clear_mark(&pool, "m1").await.unwrap(), 1);
        assert!(get_mark(&pool, "m1").await.unwrap().is_none());
        // 重复 clear 不影响。
        assert_eq!(clear_mark(&pool, "m1").await.unwrap(), 0);
    }
}

/// FM-MED-25 正例：position 在 intro 区间 → SeekTo(intro_secs)（auto_skip）。
#[test]
fn auto_skip_target_seeks_past_intro() {
    let mark = MediaMark {
        media_id: "m1".into(),
        intro_secs: Some(90),
        outro_secs: None,
        auto_detected: false,
        updated_at: String::new(),
    };
    assert_eq!(
        auto_skip_target(30, &mark, false),
        Some(SkipAction::SeekTo(90))
    );
}

/// 反例①：position 已出 intro 区间（≥intro）→ None（不重复跳）。
#[test]
fn auto_skip_target_none_when_past_intro() {
    let mark = MediaMark {
        media_id: "m1".into(),
        intro_secs: Some(90),
        outro_secs: None,
        auto_detected: false,
        updated_at: String::new(),
    };
    assert_eq!(auto_skip_target(90, &mark, false), None);
    assert_eq!(auto_skip_target(500, &mark, false), None);
}

/// 反例②：already_handled=true → None（幂等防重：同一次播放只处理一次）。
#[test]
fn auto_skip_target_idempotent_guard() {
    let mark = MediaMark {
        media_id: "m1".into(),
        intro_secs: Some(90),
        outro_secs: None,
        auto_detected: false,
        updated_at: String::new(),
    };
    assert_eq!(auto_skip_target(30, &mark, true), None);
}

/// 正例：position 进入 outro 区间（≥outro）→ ShowOutroHint（提示不强跳）。
#[test]
fn auto_skip_target_shows_outro_hint() {
    let mark = MediaMark {
        media_id: "m1".into(),
        intro_secs: None,
        outro_secs: Some(120),
        auto_detected: true,
        updated_at: String::new(),
    };
    assert_eq!(
        auto_skip_target(125, &mark, false),
        Some(SkipAction::ShowOutroHint)
    );
    // outro 边界前不提示。
    assert_eq!(auto_skip_target(119, &mark, false), None);
}

/// 反例③：无 mark（get_mark None 场景等价：intro/outro 均 None）→ None。
#[test]
fn auto_skip_target_none_without_marks() {
    let mark = MediaMark {
        media_id: "m1".into(),
        intro_secs: None,
        outro_secs: None,
        auto_detected: false,
        updated_at: String::new(),
    };
    assert_eq!(auto_skip_target(30, &mark, false), None);
}

/// 反例④：intro=0（零区间无效）→ None（intro>0 才启用，防空转死循环）。
#[test]
fn auto_skip_target_ignores_zero_intro() {
    let mark = MediaMark {
        media_id: "m1".into(),
        intro_secs: Some(0),
        outro_secs: None,
        auto_detected: false,
        updated_at: String::new(),
    };
    assert_eq!(auto_skip_target(0, &mark, false), None);
}
