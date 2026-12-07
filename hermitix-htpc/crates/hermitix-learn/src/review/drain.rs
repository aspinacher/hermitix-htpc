// learn review drain (rule-22 split)
#[allow(unused_imports)]
use super::session::post_grade;
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::client::{LearnClient, LearnError};
#[allow(unused_imports)]
use crate::db::outbox;
#[allow(unused_imports)]
use crate::decks::db_err;
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::time::Duration;

/// drain 结果（供上层/督导视图展示一次 flush 的战果）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DrainReport {
    /// 成功上报并 mark_pushed 的条数。
    pub pushed: usize,
    /// 失败条数（attempts+1；含其中已转死信者，死信条数见 `dead_lettered`）。
    pub retried: usize,
    /// attempts 达 8 次进死信的条数（pushed=-1，待人工）。
    pub dead_lettered: usize,
    /// 服务端 recompute 与本地计算不一致的条数（对账输入；>5% 触发 sm2 金样回归）。
    pub diverged: usize,
}

/// 退避时长（纯函数：Retry-After 优先，缺失走 500ms×2^(n-1) 指数、上限 60s）。
/// `attempts` = 本次失败后的累计尝试次数（≥1）。
pub fn backoff_delay(attempts: i64, retry_after_secs: Option<u64>) -> Duration {
    match retry_after_secs {
        Some(secs) => Duration::from_secs(secs),
        None => {
            let shift = (attempts - 1).clamp(0, 7) as u32;
            let ms = BACKOFF_BASE_MS
                .saturating_mul(1u64 << shift)
                .min(BACKOFF_CAP_MS);
            Duration::from_millis(ms)
        }
    }
}

/// review_outbox drain（逐条 POST 上报；成功 mark_pushed、失败 mark_attempt 退避、
/// 8 次死信）。一批内每条至多尝试一次；`max_sleep` 钳制实际睡眠（防 UI 线程久睡）。
///
/// 睡眠用途：失败后按退避节奏放缓后续取件节奏（不给故障中的服务端叠压）；
/// 重试发生在下一次 drain（重进同队列，pending 行按 id 升序天然续漏）。
pub async fn drain(
    client: &LearnClient,
    pool: &SqlitePool,
    max_sleep: Duration,
) -> Result<DrainReport, LearnError> {
    let pending = outbox::list_pending(pool, DRAIN_BATCH)
        .await
        .map_err(db_err)?;
    let mut report = DrainReport::default();
    for entry in &pending {
        let retry_after = match post_grade(client, &entry.card_id, entry.grade).await {
            Ok(ack) => {
                outbox::mark_pushed(pool, entry.id).await.map_err(db_err)?;
                report.pushed += 1;
                // 服务端 recompute 终态 vs 本地计算：口径一致=0 差异（差异计入对账）。
                if ack.ease != entry.client_computed_ease
                    || ack.interval_days != entry.client_computed_interval_days
                {
                    report.diverged += 1;
                }
                continue;
            }
            Err(LearnError::RateLimited { retry_after_secs }) => {
                // 429 同样登记一次尝试（重试预算照扣；否则限流会绕开 8 次死信闸）。
                outbox::mark_attempt(pool, entry.id, "429 请求过于频繁")
                    .await
                    .map_err(db_err)?;
                report.retried += 1;
                retry_after_secs
                    .map(Duration::from_secs)
                    .unwrap_or_else(|| backoff_delay(entry.attempts + 1, None))
            }
            Err(e) => {
                // last_error 供人工排障：空文案（如 Internal("")）兜底为 Debug 形态。
                let detail = {
                    let text = e.to_string();
                    if text.trim().is_empty() {
                        format!("{e:?}")
                    } else {
                        text
                    }
                };
                outbox::mark_attempt(pool, entry.id, &detail)
                    .await
                    .map_err(db_err)?;
                report.retried += 1;
                backoff_delay(entry.attempts + 1, None)
            }
        };
        // 退避睡眠（钳制后）；死信行不再睡眠。
        if entry.attempts + 1 >= OUTBOX_MAX_ATTEMPTS {
            outbox::dead_letter(pool, entry.id).await.map_err(db_err)?;
            report.dead_lettered += 1;
        } else {
            let sleep = retry_after.min(max_sleep);
            if !sleep.is_zero() {
                tokio::time::sleep(sleep).await;
            }
        }
    }
    Ok(report)
}
