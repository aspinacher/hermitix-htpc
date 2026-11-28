//! guard（M3-b 执行侧）：GPU/Audio Guard 域侧接线（布局稿 §4.1 media guard.rs）。
//!
//! 仲裁逻辑全部在 `core::guard`（02 §5.1 流程 T；02-529 三层 Guard 裁决）——本文件只做域侧三件事：
//! ① 域侧常量（持有者域名 / 降级持有人名 / Toast 文案，05 §4.1 Guard UX 契约表）；
//! ② MED-18 影院互斥 `force_acquire_audio`（后到者胜 → 50ms 步进 → 500ms 宽限耗尽降级共享）；
//! ③ `request_shutdown` 插桩点（`on_yield` 回调注入，禁直接依赖 DomainRegistry——app 层未建）。
//!
//! 宽限 500ms / 步进 50ms 取 `core::guard::SWITCH_GRACE_MS/GRACE_POLL_MS` 唯一定义，
//! 本文件禁硬编码第二份（常量已 re-export 引用，测试走参数化入口用小步进）。

use std::time::{Duration, Instant};

use hermitix_core::guard::{
    GuardHandle, GuardHub, GuardKind, Ownership, GRACE_POLL_MS, SWITCH_GRACE_MS,
};

/// media 域 Guard 持有者域名（02 §5.1 `holder_of` 返回值；UI 渲染「视频正在释放资源」）。
pub const MEDIA_HOLDER: &str = "media";

/// 宽限耗尽降级共享持有人名（05 §4.1 降级共享口径；降级凭证不占持有者表，
/// 此名仅作日志/UI 归因标签，与 core 单测中 music 降级名同构）。
pub const MEDIA_DEGRADED_HOLDER: &str = "media.shared";

/// Toast 文案（05 §4.1 Guard UX 契约表「force_acquire 宽限耗尽」行）。
pub const TOAST_AUDIO_DEGRADED: &str = "已切换为共享音频";
/// GPU 宽限耗尽降级软解（05 §4.1 同表）。
pub const TOAST_GPU_DEGRADED: &str = "已切换为软解，画面可能卡顿";
/// 全屏宽限耗尽退窗口（05 §4.1 同表；外壳归 ui::guards）。
pub const TOAST_FULLSCREEN_DEGRADED: &str = "已退出全屏，改为窗口播放";
/// 音乐让位通知（05 §4.1 MED-18 行；由 `on_yield` 消费方渲染，非本层 Toast）。
pub const TOAST_MUSIC_YIELDED: &str = "音乐已让位给影院模式，退出后可恢复";

/// force_acquire 结果（供上层 UI：ownership 判 Toast、handle 续持到域卸载）。
pub struct GuardOutcome<'a> {
    /// 仲裁凭证（Exclusive：Drop 即还槽；DegradedShared：Drop 无副作用）。
    pub handle: GuardHandle<'a>,
    pub kind: GuardKind,
    /// 被占路径下抢占前的原持有者域名（快路径直拿 = None）。
    pub previous_holder: Option<String>,
}

impl<'a> GuardOutcome<'a> {
    pub fn ownership(&self) -> Ownership {
        self.handle.ownership()
    }

    pub fn is_degraded(&self) -> bool {
        self.handle.is_degraded()
    }

    /// 降级共享的 Toast 文案（05 §4.1；独占返回 None，无需 Toast）。
    pub fn toast_message(&self) -> Option<&'static str> {
        if !self.is_degraded() {
            return None;
        }
        match self.kind {
            GuardKind::Audio => Some(TOAST_AUDIO_DEGRADED),
            GuardKind::Gpu => Some(TOAST_GPU_DEGRADED),
            GuardKind::Fullscreen => Some(TOAST_FULLSCREEN_DEGRADED),
        }
    }
}

/// force_acquire（02 §5.1 伪代码平移）：快路径 try_acquire → on_yield(cur) →
/// 50ms 步进轮询 → 500ms 宽限耗尽降级共享（禁 panic，02-529 补条①）。
///
/// `on_yield` = 上层 `DomainRegistry::request_shutdown(cur)` 插桩点：收到旧持有者
/// 域名即转发关停请求（传域名而非 id，UI 可读渲染，02 §5.1 要点②）。
pub async fn force_acquire<'a, F>(
    hub: &'a GuardHub,
    kind: GuardKind,
    on_yield: F,
) -> GuardOutcome<'a>
where
    F: Fn(&str),
{
    force_acquire_with(hub, kind, SWITCH_GRACE_MS, GRACE_POLL_MS, on_yield).await
}

/// 参数化宽限/步进入口：生产代码只走 `force_acquire`（core 常量唯一），
/// 单测用小步进防慢；`on_yield` 同步回调（app 层可自转异步，本层不持 Runtime）。
pub async fn force_acquire_with<'a, F>(
    hub: &'a GuardHub,
    kind: GuardKind,
    grace_ms: u64,
    poll_ms: u64,
    on_yield: F,
) -> GuardOutcome<'a>
where
    F: Fn(&str),
{
    let deadline = Instant::now() + Duration::from_millis(grace_ms);
    let mut previous_holder: Option<String> = None;
    loop {
        // 非阻塞快路径（02 §5.1 伪代码 try_acquire）。
        if let Some(handle) = hub.try_acquire(kind, MEDIA_HOLDER) {
            return GuardOutcome {
                handle,
                kind,
                previous_holder,
            };
        }
        // holder_of 只读（不改持有者表）：拿旧持有者域名交上层关停。
        let cur = hub.holder_of(kind);
        if let Some(cur) = &cur {
            on_yield(cur);
        }
        // 记首个被占持有者（供 UI/日志归因；快路径恒为 None）。
        if previous_holder.is_none() {
            previous_holder = cur;
        }
        tokio::time::sleep(Duration::from_millis(poll_ms)).await;
        if Instant::now() > deadline {
            // 宽限耗尽：降级共享而非 panic（02-529 补条①；05 §4.1 Toast 由上层渲染）。
            let handle = hub.degraded(kind, MEDIA_DEGRADED_HOLDER);
            return GuardOutcome {
                handle,
                kind,
                previous_holder,
            };
        }
    }
}

/// MED-18 影院模式 force_acquire(Audio)（持有矩阵：影院 = GPU+Audio+Fullscreen；
/// 本入口只抢音频互斥——GPU 由播放渲染管线侧抢，Fullscreen 外壳归 ui::guards）。
pub async fn force_acquire_audio<'a, F>(hub: &'a GuardHub, on_yield: F) -> GuardOutcome<'a>
where
    F: Fn(&str),
{
    force_acquire(hub, GuardKind::Audio, on_yield).await
}

/// 影院模式三件套抢占（02 流程 T `load(registry)` 路径；逐个 force，异类能力互不阻塞）。
pub async fn acquire_cinema<'a, F>(hub: &'a GuardHub, on_yield: F) -> [GuardOutcome<'a>; 3]
where
    F: Fn(&str) + Copy,
{
    let gpu = force_acquire(hub, GuardKind::Gpu, on_yield).await;
    let audio = force_acquire(hub, GuardKind::Audio, on_yield).await;
    let fullscreen = force_acquire(hub, GuardKind::Fullscreen, on_yield).await;
    [gpu, audio, fullscreen]
}

/// 域卸载 release_all（02 流程 T：unload → guards.release_all() 三件 Drop）。
/// 只清本域槽位；幂等（非本域持有时 release 静默 None）。
pub fn release_all(hub: &GuardHub) {
    for kind in GuardKind::ALL {
        hub.release(kind, MEDIA_HOLDER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn counting_yield(counter: Arc<AtomicUsize>) -> impl Fn(&str) {
        move |_holder: &str| {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// 快路径：空闲直拿独占，不触发 on_yield；holder_of 只读可见本域。
    #[tokio::test]
    async fn fast_path_exclusive_without_callback() {
        let hub = GuardHub::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let out = force_acquire_audio(&hub, counting_yield(Arc::clone(&calls))).await;
        assert_eq!(out.ownership(), Ownership::Exclusive);
        assert!(!out.is_degraded());
        assert!(out.toast_message().is_none());
        assert!(out.previous_holder.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        // 单持有者：music 后到被拒（MED-18 后到者胜反过来也成立）。
        assert_eq!(
            hub.holder_of(GuardKind::Audio).as_deref(),
            Some(MEDIA_HOLDER)
        );
        assert!(hub.try_acquire(GuardKind::Audio, "music").is_none());
    }

    /// 被占且旧域按时让位：宽限内拿到独占（后到者胜），on_yield 收到旧域名。
    #[tokio::test]
    async fn preempted_holder_yields_within_grace() {
        let hub = GuardHub::new();
        let music = hub
            .try_acquire(GuardKind::Audio, "music")
            .expect("音乐先占");
        let calls = Arc::new(AtomicUsize::new(0));
        let c2 = Arc::clone(&calls);
        // 回调模拟 DomainRegistry::request_shutdown：首次调用即令旧域释放（会话移交不计时简化）。
        let on_yield = |holder: &str| {
            assert_eq!(holder, "music");
            c2.fetch_add(1, Ordering::SeqCst);
            hub.release(GuardKind::Audio, "music");
        };
        let out = force_acquire_with(&hub, GuardKind::Audio, 200, 10, on_yield).await;
        assert_eq!(
            out.ownership(),
            Ownership::Exclusive,
            "旧域让位后应拿到独占"
        );
        assert_eq!(out.previous_holder.as_deref(), Some("music"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        drop(out);
        drop(music); // 已被回调释放：Drop 走 release 幂等无 panic
        assert!(!hub.is_held(GuardKind::Audio));
    }

    /// 宽限耗尽：on_yield 无人让位 → 降级共享（禁 panic），槽位仍归旧域。
    #[tokio::test]
    async fn grace_exhausted_degrades_shared() {
        let hub = GuardHub::new();
        let music = hub
            .try_acquire(GuardKind::Audio, "music")
            .expect("音乐先占");
        let calls = Arc::new(AtomicUsize::new(0));
        // 40ms 宽限 / 10ms 步进（参数化入口，勿用 500ms 真宽限拖慢测试）。
        let out = force_acquire_with(
            &hub,
            GuardKind::Audio,
            40,
            10,
            counting_yield(Arc::clone(&calls)),
        )
        .await;
        assert_eq!(out.ownership(), Ownership::DegradedShared);
        assert!(out.is_degraded());
        assert_eq!(out.toast_message(), Some(TOAST_AUDIO_DEGRADED));
        assert_eq!(out.previous_holder.as_deref(), Some("music"));
        // 降级凭证不占槽：音乐仍在表；Drop 不动持有者表。
        assert_eq!(hub.holder_of(GuardKind::Audio).as_deref(), Some("music"));
        drop(out);
        assert_eq!(hub.holder_of(GuardKind::Audio).as_deref(), Some("music"));
        drop(music);
        assert!(!hub.is_held(GuardKind::Audio));
        assert!(
            calls.load(Ordering::SeqCst) >= 1,
            "宽限内至少请求过一次让位"
        );
    }

    /// 释放后重拿：media RAII Drop 还槽 → music 可再拿（02 表 N4 无泄漏语义）。
    #[tokio::test]
    async fn release_then_reacquire() {
        let hub = GuardHub::new();
        let h = force_acquire_audio(&hub, |_| {}).await;
        assert!(hub.is_held(GuardKind::Audio));
        drop(h);
        assert!(!hub.is_held(GuardKind::Audio));
        assert!(hub.try_acquire(GuardKind::Audio, "music").is_some());
    }

    /// release_all：域卸载清三槽；幂等无 panic。
    #[test]
    fn release_all_cleans_three_slots() {
        let hub = GuardHub::new();
        let _a = hub
            .try_acquire(GuardKind::Audio, MEDIA_HOLDER)
            .expect("空闲可拿");
        let _g = hub
            .try_acquire(GuardKind::Gpu, MEDIA_HOLDER)
            .expect("空闲可拿");
        let _f = hub
            .try_acquire(GuardKind::Fullscreen, MEDIA_HOLDER)
            .expect("空闲可拿");
        release_all(&hub);
        assert!(!hub.is_held(GuardKind::Audio));
        assert!(!hub.is_held(GuardKind::Gpu));
        assert!(!hub.is_held(GuardKind::Fullscreen));
        release_all(&hub); // 幂等
    }

    /// 降级 Toast 文案矩阵（05 §4.1 三类能力各自文案）。
    #[test]
    fn degraded_toast_matrix() {
        let hub = GuardHub::new();
        for (kind, expected) in [
            (GuardKind::Audio, TOAST_AUDIO_DEGRADED),
            (GuardKind::Gpu, TOAST_GPU_DEGRADED),
            (GuardKind::Fullscreen, TOAST_FULLSCREEN_DEGRADED),
        ] {
            let h = hub.degraded(kind, MEDIA_DEGRADED_HOLDER);
            let out = GuardOutcome {
                handle: h,
                kind,
                previous_holder: None,
            };
            assert_eq!(out.toast_message(), Some(expected));
        }
    }
}
