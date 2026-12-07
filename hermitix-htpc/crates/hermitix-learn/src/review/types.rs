// learn review types (rule-22 split)
#[allow(unused_imports)]
use crate::cards::CardDto;
#[allow(unused_imports)]
use crate::client::LearnError;
#[allow(unused_imports)]
use crate::db::deck::{CardBrief, CardRow};
#[allow(unused_imports)]
use chrono::{DateTime, Utc};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::collections::HashSet;
#[allow(unused_imports)]
use std::time::Duration;

/// D-LEARN-01：服务端 GET /api/learn/review 的 limit **硬编码 50**、无客户端可控游标
/// （盘点 §4 实证：handler `int limit = 50`）→ 服务端响应只作「同步兜底批量」。
pub const SERVER_DUE_LIMIT: usize = 50;

/// 本地到期队列捞取上限（list_due/list_due_in_deck 的 LIMIT；再交 SESSION_CAP 截断）。
/// D-LEARN-01/02：本地按 due_at 全量排序为主，捞取量仅防一次读爆内存。
pub const LOCAL_DUE_SCAN: i64 = 5_000;

/// SC-L09 堆积保护：**单会话出示上限 100**（到期堆积时只出示最紧急的 100 张，
/// 其余留待下个会话；超出不假承诺「一次清完」）。
pub const SESSION_CAP: usize = 100;

/// §5.2 重试预算：attempts 达 8 次后进死信（pushed=-1，conflict_center 待人工）。
pub const OUTBOX_MAX_ATTEMPTS: i64 = 8;

/// drain 单批取件上限（list_pending 的 LIMIT；一批内每条至多尝试一次）。
pub const DRAIN_BATCH: i64 = 100;

/// 指数退避基数（毫秒）与单次上限（Retry-After 缺失时的兜底节奏）。
pub const BACKOFF_BASE_MS: u64 = 500;
pub const BACKOFF_CAP_MS: u64 = 60_000;

/// 一次会话内回退睡眠的硬上限（调用方传入 `max_sleep` 钳制；UI 线程友好 + 单测可压缩）。
pub const MAX_SLEEP_DEFAULT: Duration = Duration::from_millis(1_000);

/// 客户端 UUIDv4（依赖无关实现：learn 域 Cargo.toml 未列入 `uuid` crate，
/// R2 白名单纪律下**不自行加依赖** → 以 std `RandomState`（OS 熵密钥）+ 单调序号
/// 派生 122 随机位，按 RFC 4122 version-4 / variant-0b10 布局格式化）。
///
/// 用途仅**本地幂等键**（review_outbox.batch_id / review_log.id），可复现性无要求；
/// 若后续域内引入 uuid crate，本函数可整体替换为零改调用点。
pub fn new_client_uuid_v4() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    // 两次独立 SipHash 输出（RandomState 每实例 OS 随机密钥）各 64 位 = 128 位熵源。
    let entropy = |salt: u64| -> u64 {
        let state = RandomState::new();
        let mut hasher = state.build_hasher();
        hasher.write_u64(salt ^ seq);
        hasher.write_u64(seq.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        hasher.finish()
    };
    let hi = entropy(0x9E37_79B9_7F4A_7C15) as u128;
    let lo = entropy(0x0123_4567_89AB_CDEF) as u128;
    let mut bits = (hi << 64) | lo;
    // version 4：第 12 个十六进制位（bit 76..79）= 0100。
    bits &= !(0xF_u128 << 76);
    bits |= 4_u128 << 76;
    // variant：bit 62..63 = 0b10。
    bits &= !(0x3_u128 << 62);
    bits |= 0x2_u128 << 62;
    let hex = format!("{bits:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// ISO8601 归一（DB TXT_NOW `%Y-%m-%dT%H:%M:%fZ` 同格式：毫秒 + Z 后缀，字符串可比序）。
pub fn iso_utc(ts: DateTime<Utc>) -> String {
    ts.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// GET /api/learn/review 响应（盘点 §3：`{items:Card[],count}`，limit 50 硬编码、
/// 无 deck_id 维度）——`items` 与 cards 的 Card DTO 同构（Card.java 八列平铺）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DueQueueDto {
    pub items: Vec<CardDto>,
    #[serde(default)]
    pub count: Option<i64>,
}

/// POST /api/learn/review/{cardId} 响应（Sm2.java 服务端 recompute 终态：
/// `{cardId,grade,ease,intervalDays,dueAt}`；盘点 §3 记「camelCase + snake 混排」，
/// 故每列附 snake_case alias 容缺，双命名映射不炸）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GradeAckDto {
    #[serde(alias = "card_id")]
    pub card_id: String,
    #[serde(default)]
    pub grade: i64,
    #[serde(default)]
    pub ease: i64,
    #[serde(alias = "interval_days")]
    pub interval_days: i64,
    #[serde(default)]
    pub due_at: String,
}

/// POST /api/learn/review/{cardId} 请求体（盘点 §3：body 仅 `{grade}`）。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GradeBody {
    pub grade: i64,
}

/// 评级即时生效结果（本地 SM-2 计算 + 双写落证；供 UI 展示与对账）。
#[derive(Debug, Clone, PartialEq)]
pub struct GradeOutcome {
    pub card_id: String,
    pub grade: i64,
    /// 本地 SM-2 计算值（离线缓存排期；服务端 recompute 终态为重连后校准输入）。
    pub ease: i64,
    pub interval_days: i64,
    pub due_at: DateTime<Utc>,
    pub due_at_text: String,
    /// review_log 行 id（对账唯一真相的落点）。
    pub log_id: String,
    pub batch_id: String,
    /// 评级后队列剩余张数（未 advance 前的口径）。
    pub remaining: usize,
}

/// 单卡会话出示项（队列投影 + 翻卡取全文；纯本地，零网络）。
#[derive(Debug, Clone, PartialEq)]
pub struct SessionCard {
    pub card: CardRow,
}

/// 复习会话队列（到期堆积本地截断 + 断点续复 + 单会话上限）。
///
/// 生命周期：`open`/`resume` → 反复「翻 current/flip → 评 grade → 下一张 advance」→
/// `remaining()==0` 结束。评级只动当前卡；`advance` 才前移指针（三步显式分离，
/// 评后不翻页不会重复出示同一张——`graded_ids` 兜底）。
#[derive(Debug, Clone)]
pub struct SessionQueue {
    pub user_id: String,
    pub batch_id: String,
    pub deck_id: Option<String>,
    pub queue: Vec<CardBrief>,
    pub pos: usize,
    pub graded_ids: HashSet<String>,
}
