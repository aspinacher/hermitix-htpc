#![cfg(test)]
#[allow(unused_imports)]
use super::client::*;
#[allow(unused_imports)]
use super::config::*;
#[allow(unused_imports)]
use super::queue::*;
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use crate::error::NetError;
#[allow(unused_imports)]
use futures_util::{SinkExt, StreamExt};
#[allow(unused_imports)]
use serde_json::Value;
#[allow(unused_imports)]
use std::collections::VecDeque;
#[allow(unused_imports)]
use std::pin::Pin;
#[allow(unused_imports)]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};
#[allow(unused_imports)]
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
#[allow(unused_imports)]
use tokio::sync::futures::Notified;
#[allow(unused_imports)]
use tokio::sync::{mpsc, Notify};
#[allow(unused_imports)]
use tokio::task::JoinHandle;
#[allow(unused_imports)]
use tokio_tungstenite::tungstenite::Message;
#[allow(unused_imports)]
use tokio_tungstenite::WebSocketStream;
#[allow(unused_imports)]
use url::Url;

#[allow(unused_imports)]
use super::*;

/// P1-1 回归：命令队列满时丢最旧、留最新、按序可取，丢帧计数可读。
#[tokio::test]
async fn cmd_queue_full_drops_oldest_and_counts() {
    let q = CmdQueue::new();
    let total = CMD_CHANNEL_CAP + 8;
    for i in 0..total {
        q.push(serde_json::json!(i));
    }
    assert_eq!(q.len(), CMD_CHANNEL_CAP, "队列应封顶在 cap");
    assert_eq!(q.take_dropped(), 8, "应丢最旧 8 帧");
    assert_eq!(q.take_dropped(), 0, "计数取出后清零");
    for i in 8..total {
        assert_eq!(q.next().await, serde_json::json!(i), "留存帧应按插入序");
    }
}

/// P1-1 回归：消费者先于 push 进入 await 也不丢帧（存量优先 + 通知许可）。
#[tokio::test]
async fn cmd_queue_next_wakes_on_late_push() {
    let q = Arc::new(CmdQueue::new());
    let consumer = {
        let q = Arc::clone(&q);
        tokio::spawn(async move { q.next().await })
    };
    tokio::time::sleep(Duration::from_millis(30)).await; // 确保消费者已入 await
    q.push(serde_json::json!("late"));
    let got = tokio::time::timeout(Duration::from_secs(2), consumer)
        .await
        .expect("迟到的 push 应唤醒消费者")
        .expect("消费者任务不应 panic");
    assert_eq!(got, serde_json::json!("late"));
    // 连续多帧仅存 1 个许可时，第二帧须即时可得（存量优先，不经 await）。
    q.push(serde_json::json!(1));
    q.push(serde_json::json!(2));
    assert_eq!(q.next().await, serde_json::json!(1));
    assert_eq!(q.next().await, serde_json::json!(2));
}

/// P1-1 回归：会话退出置位后 send_frame 侧拒收（旧 Aborted 语义）。
#[tokio::test]
async fn cmd_queue_close_rejects_further_push() {
    let q = CmdQueue::new();
    q.push(serde_json::json!("before"));
    q.close();
    assert!(q.is_closed());
    q.push(serde_json::json!("after"));
    assert_eq!(q.len(), 1, "关闭后入队应被拒");
    assert_eq!(
        q.next().await,
        serde_json::json!("before"),
        "关闭前帧仍可取"
    );
}

/// P1-7 回归：队列深度 gauge + 累计丢帧（不回零）与增量计数（take_dropped
/// swap 归零）解耦——埋点要单调基线，事件只要增量。
#[tokio::test]
async fn cmd_queue_gauge_len_and_cumulative_dropped() {
    let q = CmdQueue::new();
    assert_eq!(q.len(), 0, "空队深度为 0");
    assert_eq!(q.dropped_total(), 0, "无丢帧累计为 0");
    for i in 0..CMD_CHANNEL_CAP {
        q.push(serde_json::json!(i));
    }
    assert_eq!(q.len(), CMD_CHANNEL_CAP, "depth 封顶 cap");
    assert_eq!(q.dropped_total(), 0, "未越顶不得计丢帧");
    q.push(serde_json::json!("overflow"));
    assert_eq!(q.len(), CMD_CHANNEL_CAP, "越顶丢弃最旧后 depth 仍封顶");
    assert_eq!(q.dropped_total(), 1, "累计计数越顶即 +1");
    // 增量取出归零（事件语义）不影响累计基线（埋点语义）
    assert_eq!(q.take_dropped(), 1);
    assert_eq!(q.take_dropped(), 0, "增量归零");
    assert_eq!(q.dropped_total(), 1, "累计不回零");
    // 消费一帧腾出空位后再越顶：depth 仍封顶、累计继续累加
    let _ = q.next().await;
    for i in 0..4 {
        q.push(serde_json::json!(i));
    }
    assert_eq!(q.len(), CMD_CHANNEL_CAP, "depth 仍封顶");
    assert_eq!(q.dropped_total(), 4, "累计跨消费窗口继续累加（1+3）");
}

#[test]
fn push_parse_sync_item_shape() {
    let push = WsPush::parse(
        r#"{"entity":"game","entity_id":"42","op":"upsert","payload":{"title":"h"}}"#,
    )
    .expect("结构化帧应可解析");
    assert_eq!(push.entity, "game");
    assert_eq!(push.entity_id, "42");
    assert_eq!(push.op, "upsert");
    assert_eq!(push.payload, serde_json::json!({"title": "h"}));
}

#[test]
fn push_parse_type_aliases_and_bare_object() {
    // 04 §5.2 ws::Event{type,payload} 兼容键
    let typed = WsPush::parse(r#"{"type":"library_changed","payload":{"id":7}}"#).unwrap();
    assert_eq!(typed.entity, "library_changed");
    assert_eq!(typed.payload, serde_json::json!({"id": 7}));
    // 无 payload 键 → 负载取整帧
    let bare = WsPush::parse(r#"{"entity":"media","entity_id":"a1","op":"delete"}"#).unwrap();
    assert_eq!(bare.op, "delete");
    assert_eq!(bare.payload["entity"], "media");
    // 数字 id
    let numeric = WsPush::parse(r#"{"entity":"game","entity_id":42,"op":"delete"}"#).unwrap();
    assert_eq!(numeric.entity_id, "42");
}

#[test]
fn push_parse_rejects_non_json_and_non_object() {
    assert!(WsPush::parse("hello relay").is_none());
    assert!(WsPush::parse("[1,2,3]").is_none());
    assert!(WsPush::parse("not-json").is_none());
}

#[test]
fn build_url_rewrites_scheme_and_puts_token_in_query_only() {
    let cfg = WsConfig::new("http://hermitix.local:8080");
    let url = build_url(&cfg, "tok-123").unwrap();
    assert_eq!(url.scheme(), "ws");
    assert_eq!(url.path(), "/ws/sync");
    assert_eq!(url.query(), Some("token=tok-123"));
    // token 百分号编码（含特殊字符不外泄/不破坏 URL）
    let enc = build_url(&cfg, "a b&c=d").unwrap();
    // form 编码口径：空格 → '+'，& → %26，= → %3D（query_pairs 标准序列化）。
    assert_eq!(enc.query(), Some("token=a+b%26c%3Dd"));
    // https → wss
    let tls = WsConfig::new("https://hermitix.local");
    assert_eq!(build_url(&tls, "t").unwrap().scheme(), "wss");
    // 空/坏 base_url → Err
    assert!(build_url(&WsConfig::default(), "t").is_err());
    assert!(build_url(&WsConfig::new("ftp://x"), "t").is_err());
}

#[test]
fn host_of_never_leaks_token() {
    let url = build_url(&WsConfig::new("http://h:9"), "secret-token").unwrap();
    let host = host_of(&url);
    assert_eq!(host, "h:9");
    assert!(!host.contains("secret"));
}

#[test]
fn backoff_grows_and_caps_with_jitter() {
    let d1 = backoff_delay(1, 1, 30);
    assert!(d1 >= Duration::from_millis(1000) && d1 <= Duration::from_millis(1200));
    let d2 = backoff_delay(2, 1, 30);
    assert!(d2 >= Duration::from_millis(2000) && d2 <= Duration::from_millis(2400));
    let d9 = backoff_delay(9, 1, 30);
    // 封顶 30s + 20% jitter；1<<9 已远超封顶
    assert!(d9 >= Duration::from_secs(30) && d9 <= Duration::from_millis(36_000));
    // 下限 50ms：0 初始也不空转
    assert!(backoff_delay(1, 0, 30) >= MIN_BACKOFF);
    assert!(backoff_delay(1, 0, 0) >= MIN_BACKOFF);
}

#[test]
fn backoff_extreme_max_secs_never_panics_and_bounded() {
    // D11 回归：旧 `(base/5) * nanos` 的 Duration*u32 在 base>92s 时可溢出
    // panic（jitter_up_to u128 饱和后修复）。构造 base 越过 92s 的组合
    // （attempt 抬升 × 大 max 封顶），退避值仍须落在 [base, base+base/5]
    // 有界区间，任何 subsec_nanos 抽签都不许 panic。
    for max in [93u64, 1_000, 1_000_000_000] {
        for attempt in [1u32, 8, 20] {
            let cap_secs = 1u64 << (attempt - 1).min(20);
            let base = Duration::from_secs(cap_secs)
                .min(Duration::from_secs(max.max(1)))
                .max(MIN_BACKOFF);
            let d = backoff_delay(attempt, 1, max);
            assert!(d >= base, "max={max} attempt={attempt} 不小于 base");
            assert!(
                d <= base + base / 5,
                "max={max} attempt={attempt} 不超 base+20%"
            );
        }
    }
    // 默认域值行为不变：1s/2s/30s 封顶 + jitter 区间回归
    assert!(backoff_delay(1, 1, 30) <= Duration::from_millis(1200));
    assert!(backoff_delay(9, 1, 30) <= Duration::from_millis(36_000));
}
