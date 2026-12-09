// net download rate limiting (rule-22 split)
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use std::collections::{HashMap, VecDeque};
#[allow(unused_imports)]
use std::time::{Duration, Instant};
#[allow(unused_imports)]
use tokio::sync::Mutex;
#[allow(unused_imports)]
use tracing::{debug, info, warn};

/// 单令牌池状态（存量 f64，按时间补充，容量=burst）。
struct Pool {
    tokens: f64,
    last: Instant,
}

impl Pool {
    fn new(capacity: f64) -> Self {
        Pool {
            tokens: capacity,
            last: Instant::now(),
        }
    }

    /// 按速率补充；`headroom`=本次请求量：请求超过 burst 容量时补充上限随之放宽，
    /// 否则大请求永远等不到足额令牌（死锁）。
    fn refill(&mut self, rate: f64, capacity: f64, headroom: f64, now: Instant) {
        if rate <= 0.0 || !capacity.is_finite() {
            self.last = now;
            return;
        }
        let cap = capacity.max(headroom);
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * rate).min(cap);
        self.last = now;
    }
}

struct Buckets {
    global: Pool,
    background: Pool,
}

/// 下载令牌桶（04 §6.3）。
///
/// 设计取舍（自选并注释）：**全局桶 + Background 子桶双层**，而非多优先级加权
/// 排队——两层都是「存量按速率补充」的经典桶，全局桶保证总带宽不超账户配额，
/// Background 子桶（默认 4MB/s）保证后台任务不占满管道。M1 不做严格优先级
/// FIFO 出队排序（那需要跨任务等待队列，留待 M2 加权公平队列）；高优先级抢占
/// 由桶容量 burst（首个 8MB 段立即可得）近似。
pub struct TokenBucket {
    /// 全局账户带宽 bytes/s（0=不限）。
    ///
    /// ⑳轮（Q-P27）：改 **`AtomicU64`（存 f64 的 bits）** → **运行时可改**（原型限速滑杆
    /// 要求即时生效）。`acquire` 每次取快照（读开销相对网络 IO 可忽略）。
    global_bps: std::sync::atomic::AtomicU64,
    /// Background 子配额 bytes/s（0=不限）。
    background_bps: f64,
    /// 全局桶 burst 容量（随速率重算；同 `global_bps` 的原子存法）。
    capacity_global: std::sync::atomic::AtomicU64,
    capacity_background: f64,
    state: Mutex<Buckets>,
}

/// f64 → 原子存法（bits）。
fn f64_to_bits(value: f64) -> u64 {
    value.to_bits()
}

/// 原子存法 → f64。
fn bits_to_f64(bits: u64) -> f64 {
    f64::from_bits(bits)
}

/// 原子读 f64。
fn load_f64(cell: &std::sync::atomic::AtomicU64) -> f64 {
    bits_to_f64(cell.load(std::sync::atomic::Ordering::Relaxed))
}

/// 原子写 f64。
fn store_f64(cell: &std::sync::atomic::AtomicU64, value: f64) {
    cell.store(f64_to_bits(value), std::sync::atomic::Ordering::Relaxed);
}

impl std::fmt::Debug for TokenBucket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenBucket")
            .field("global_bps", &load_f64(&self.global_bps))
            .field("background_bps", &self.background_bps)
            .finish()
    }
}

impl TokenBucket {
    /// 按账户带宽（kbps，0=不限）构造；Background 默认限 `BACKGROUND_CAP_BYTES_PER_SEC`。
    pub fn new(bandwidth_limit_kbps: u32) -> Self {
        let global_bps = kbps_to_bytes_per_sec(bandwidth_limit_kbps);
        let background_bps = BACKGROUND_CAP_BYTES_PER_SEC as f64;
        // burst 容量 = min(1 秒带宽, 一个 8MB 段)：小块免等、大队列不一次性放行超量。
        let capacity_global = if global_bps > 0.0 {
            global_bps.min(SEGMENT_SIZE as f64)
        } else {
            f64::INFINITY
        };
        let capacity_background = if background_bps > 0.0 {
            background_bps.min(SEGMENT_SIZE as f64)
        } else {
            f64::INFINITY
        };
        TokenBucket {
            global_bps: std::sync::atomic::AtomicU64::new(f64_to_bits(global_bps)),
            background_bps,
            capacity_global: std::sync::atomic::AtomicU64::new(f64_to_bits(capacity_global)),
            capacity_background,
            state: Mutex::new(Buckets {
                global: Pool::new(capacity_global),
                background: Pool::new(capacity_background),
            }),
        }
    }

    /// ⑳轮（Q-P27）：全局桶当前存量（只读观测口；供测试与诊断读存量）。
    ///
    /// 用途：验证「改速**不清桶存量**」（清零 = 奖励突发，违背限速语义）。
    pub async fn global_tokens(&self) -> f64 {
        self.state.lock().await.global.tokens
    }

    /// ⑳轮（Q-P27）：**运行时改限速**（kbps，0=不限速）——对全部下载任务生效。
    ///
    /// - **速率 + burst 容量同改**（与构造时同式：burst = min(1 秒带宽, 8MB 段)；0 → ∞）；
    /// - **桶存量不清零**（清零 = 奖励突发，违背「限速」语义）；
    /// - 已在途任务**下一次 acquire 即按新速率**（即时生效）。
    pub fn set_bandwidth_limit_kbps(&self, kbps: u32) {
        let global_bps = kbps_to_bytes_per_sec(kbps);
        let capacity_global = if global_bps > 0.0 {
            global_bps.min(SEGMENT_SIZE as f64)
        } else {
            f64::INFINITY
        };
        store_f64(&self.global_bps, global_bps);
        store_f64(&self.capacity_global, capacity_global);
    }

    /// 覆盖 Background 子配额（bytes/s；0=不限）。
    pub fn with_background_cap(mut self, bytes_per_sec: u64) -> Self {
        let background_bps = if bytes_per_sec == 0 {
            0.0
        } else {
            bytes_per_sec as f64
        };
        let capacity = if background_bps > 0.0 {
            background_bps.min(SEGMENT_SIZE as f64)
        } else {
            f64::INFINITY
        };
        self.background_bps = background_bps;
        self.capacity_background = capacity;
        self.state = Mutex::new(Buckets {
            global: Pool::new(load_f64(&self.capacity_global)),
            background: Pool::new(capacity),
        });
        self
    }

    pub fn bandwidth_limit_kbps(&self) -> u32 {
        let global_bps = load_f64(&self.global_bps);
        if global_bps <= 0.0 {
            return 0;
        }
        (global_bps * 8.0 / 1000.0).round() as u32
    }

    /// 取 `bytes` 个令牌（不足则睡到补足；账户不限 + 非 Background 受限时立即返回）。
    pub async fn acquire(&self, priority: DownloadPriority, bytes: u64) {
        let need = bytes.max(1) as f64;
        let bg_limited = priority == DownloadPriority::Background && self.background_bps > 0.0;
        loop {
            // ⑳轮（Q-P27）：**每轮取速率+容量快照**（运行时改速即时生效；
            // 速率与容量成对读，避免同一轮内不一致）。
            let global_bps = load_f64(&self.global_bps);
            let capacity_global = load_f64(&self.capacity_global);
            if global_bps <= 0.0 && !bg_limited {
                return; // 带宽不限：立即可得
            }
            let wait = {
                let now = Instant::now();
                let mut st = self.state.lock().await;
                st.global.refill(global_bps, capacity_global, need, now);
                if bg_limited {
                    st.background
                        .refill(self.background_bps, self.capacity_background, need, now);
                }
                let mut wait_secs: Option<f64> = None;
                let mut note = |deficit: f64, rate: f64| {
                    if deficit > 0.0 {
                        wait_secs =
                            Some(wait_secs.map_or(deficit / rate, |w: f64| w.max(deficit / rate)));
                    }
                };
                if global_bps > 0.0 {
                    note(need - st.global.tokens, global_bps);
                }
                if bg_limited {
                    note(need - st.background.tokens, self.background_bps);
                }
                match wait_secs {
                    None => {
                        if global_bps > 0.0 {
                            st.global.tokens -= need;
                        }
                        if bg_limited {
                            st.background.tokens -= need;
                        }
                        None
                    }
                    Some(w) => Some(w),
                }
            };
            match wait {
                None => return,
                Some(w) => tokio::time::sleep(Duration::from_secs_f64(w)).await,
            }
        }
    }
}

// ---------- 下载引擎 ----------

// ---------- TokenBucket 限速 ----------

/// kbps（千比特/秒）→ bytes/s（网络口径 ×1000/8；0=不限）。
fn kbps_to_bytes_per_sec(kbps: u32) -> f64 {
    if kbps == 0 {
        return 0.0;
    }
    f64::from(kbps) * 1000.0 / 8.0
}
