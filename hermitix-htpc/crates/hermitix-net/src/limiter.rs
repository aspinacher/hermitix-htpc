//! DomainLimiter 四队列限流（04 §6.5）。
//!
//! 硬规则：一切 reqwest 调用经 `acquire` 取队列后执行；`acquire(queue, 500ms)`
//! 超时返回 `NetError::Busy`，UI 走防抖不堆积。Auth 队列单在飞=串行化保护
//! token 轮换（login/pair/refresh/logout 不得并发）。

use std::time::Duration;

use tokio::sync::{Mutex, Semaphore};
use tokio::time::timeout;

use crate::error::NetError;

/// 限流队列（消费者分层，04 §6.5 表）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Queue {
    /// UI 直接触发的列表/详情/搜索/写。
    Interactive,
    /// 扫库/刮削/预取（叠 IoPriorityGuard::low）。
    Background,
    /// 播放心跳、WS 重连探测。
    Heartbeat,
    /// login/pair/refresh/logout（串行化保护轮换）。
    Auth,
}

impl Queue {
    /// QPS 配额（04 §6.5）。quota 口径【待确认：与 QA mockito 限流用例期望值对齐】。
    pub fn qps(self) -> u32 {
        match self {
            Queue::Interactive => 20,
            Queue::Background => 5,
            Queue::Heartbeat => 10,
            Queue::Auth => 5,
        }
    }

    /// 单在飞上限。
    pub fn max_in_flight(self) -> usize {
        match self {
            Queue::Interactive => 8,
            Queue::Background => 2,
            Queue::Heartbeat => 1,
            Queue::Auth => 1,
        }
    }
}

/// 单队列状态：QPS 令牌桶（存量 f64，按时间补充，容量=burst）+ 在飞信号量。
struct QueueState {
    qps: u32,
    bucket: Mutex<Bucket>,
    in_flight: Semaphore,
}

struct Bucket {
    tokens: f64,
    last: tokio::time::Instant,
}

impl QueueState {
    fn new(queue: Queue) -> Self {
        QueueState {
            qps: queue.qps(),
            bucket: Mutex::new(Bucket {
                tokens: 1.0, // burst=1：首请求免等，之后按 QPS 均匀放行
                last: tokio::time::Instant::now(),
            }),
            in_flight: Semaphore::new(queue.max_in_flight()),
        }
    }
}

/// 四队列限流器（进程级单例语义，经 `ApiClient` 持有）。
pub struct DomainLimiter {
    interactive: QueueState,
    background: QueueState,
    heartbeat: QueueState,
    auth: QueueState,
}

/// 队列租约：持有期间占一个在飞名额；Drop 自动归还（含 panic 路径）。
pub struct Permit<'a> {
    _limiter: &'a DomainLimiter,
    _sem: tokio::sync::SemaphorePermit<'a>,
}

impl DomainLimiter {
    pub fn new() -> Self {
        DomainLimiter {
            interactive: QueueState::new(Queue::Interactive),
            background: QueueState::new(Queue::Background),
            heartbeat: QueueState::new(Queue::Heartbeat),
            auth: QueueState::new(Queue::Auth),
        }
    }

    fn state(&self, queue: Queue) -> &QueueState {
        match queue {
            Queue::Interactive => &self.interactive,
            Queue::Background => &self.background,
            Queue::Heartbeat => &self.heartbeat,
            Queue::Auth => &self.auth,
        }
    }

    /// 取队列许可：等在飞名额 → 等一个 QPS 令牌。总等待 > `wait` → `NetError::Busy`。
    pub async fn acquire(&self, queue: Queue, wait: Duration) -> Result<Permit<'_>, NetError> {
        match timeout(wait, self.acquire_inner(queue)).await {
            Ok(permit) => Ok(permit),
            Err(_) => {
                tracing::warn!(?queue, "限流队列获取超时（NetError::Busy）");
                Err(NetError::Busy)
            }
        }
    }

    async fn acquire_inner(&self, queue: Queue) -> Permit<'_> {
        let state = self.state(queue);
        // 1) 在飞名额（tokio 信号量公平排队；close 仅当 limiter drop，不会发生）。
        let sem = loop {
            match state.in_flight.acquire().await {
                Ok(p) => break p,
                // forget() 的自由实现理论上可零 permit；自旋等少量余量。
                Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        };
        // 2) QPS 令牌桶：取不到一个整令牌就睡到有令牌为止。
        loop {
            let now = tokio::time::Instant::now();
            let sleep_until = {
                let mut bucket = state.bucket.lock().await;
                bucket.tokens = (bucket.tokens
                    + now.saturating_duration_since(bucket.last).as_secs_f64()
                        * f64::from(state.qps))
                .min(1.0);
                bucket.last = now;
                if bucket.tokens >= 1.0 {
                    bucket.tokens -= 1.0;
                    None
                } else {
                    Some(
                        now + Duration::from_secs_f64((1.0 - bucket.tokens) / f64::from(state.qps)),
                    )
                }
            };
            match sleep_until {
                None => break,
                Some(t) => tokio::time::sleep_until(t).await,
            }
        }
        Permit {
            _limiter: self,
            _sem: sem,
        }
    }

    /// try_acquire：非阻塞路径（headless 批处理/探测场景），满即 Busy。
    pub async fn try_acquire(&self, queue: Queue) -> Result<Permit<'_>, NetError> {
        let state = self.state(queue);
        let sem = match state.in_flight.try_acquire() {
            Ok(p) => p,
            Err(_) => return Err(NetError::Busy),
        };
        let now = tokio::time::Instant::now();
        let mut bucket = state.bucket.lock().await;
        bucket.tokens = (bucket.tokens
            + now.saturating_duration_since(bucket.last).as_secs_f64() * f64::from(state.qps))
        .min(1.0);
        bucket.last = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(Permit {
                _limiter: self,
                _sem: sem,
            })
        } else {
            drop(sem);
            Err(NetError::Busy)
        }
    }
}

impl Default for DomainLimiter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_table_matches_spec() {
        assert_eq!(
            (Queue::Interactive.qps(), Queue::Interactive.max_in_flight()),
            (20, 8)
        );
        assert_eq!(
            (Queue::Background.qps(), Queue::Background.max_in_flight()),
            (5, 2)
        );
        assert_eq!(
            (Queue::Heartbeat.qps(), Queue::Heartbeat.max_in_flight()),
            (10, 1)
        );
        assert_eq!((Queue::Auth.qps(), Queue::Auth.max_in_flight()), (5, 1));
    }

    #[tokio::test]
    async fn acquire_fast_path_returns_permit() {
        let limiter = DomainLimiter::new();
        let p = limiter
            .acquire(Queue::Interactive, Duration::from_millis(500))
            .await;
        assert!(p.is_ok());
    }

    #[tokio::test]
    async fn auth_queue_serializes() {
        let limiter = std::sync::Arc::new(DomainLimiter::new());
        // 单在飞=1：首个租约持有期间第二个 100ms 内必 Busy。
        let first = limiter
            .acquire(Queue::Auth, Duration::from_millis(200))
            .await;
        assert!(first.is_ok());
        let second = limiter
            .acquire(Queue::Auth, Duration::from_millis(100))
            .await;
        assert!(matches!(second, Err(NetError::Busy)));
        drop(first);
        let third = limiter
            .acquire(Queue::Auth, Duration::from_millis(500))
            .await;
        assert!(third.is_ok());
    }

    #[tokio::test]
    async fn in_flight_cap_enforced() {
        let limiter = DomainLimiter::new();
        let mut held = Vec::new();
        for _ in 0..8 {
            held.push(
                limiter
                    .acquire(Queue::Interactive, Duration::from_millis(500))
                    .await
                    .unwrap(),
            );
        }
        // 在飞 8 已满 + burst 1 已耗尽 → 100ms 内 Busy。
        let over = limiter
            .acquire(Queue::Interactive, Duration::from_millis(100))
            .await;
        assert!(matches!(over, Err(NetError::Busy)));
    }
}
