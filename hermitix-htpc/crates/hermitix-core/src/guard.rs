//! core::guard（02 §5.1 Guard 抢占仲裁；02-529 裁决三层 Guard；05 §4.1 UX 契约）。
//!
//! 铁律（R6）：**core 禁 `use gtk`**——FullscreenGuard 持 `gtk::ApplicationWindow`
//! 的外壳归 `ui::guards`，本模块只做**纯所有权仲裁**：三类能力的持有者表 +
//! RAII 释放 + 降级判决，零平台依赖（std::sync 唯一）。
//!
//! 异步抢占流程（force_acquire 的宽限轮询 + `request_shutdown`）由 app 层
//! `DomainRegistry` 按 02 §5.1 伪代码驱动；core 只提供三原语：
//! `try_acquire`（非阻塞快路径）/ `holder_of`（只读持有者域名）/
//! `degraded`（宽限耗尽的降级共享凭证）。宽限耗尽**降级共享而非 panic**
//! （02-529 补条①；05 §4.1 Toast 文案由上层渲染）。

use std::fmt;
use std::sync::Mutex;

/// 硬件能力三类（02-529 裁决：单持有者；force_acquire 后到者胜）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GuardKind {
    /// 硬解/渲染管线（MED-18 影院 = GPU+音频+全屏；游戏 = GPU+音频+全屏）。
    Gpu,
    /// 音频输出独占（音乐独占 vs 影院后到者胜；朗读/可视化共享）。
    Audio,
    /// 全屏接管（屏保 COM-14 到点抢占；gtk 窗口外壳在 `ui::guards`）。
    Fullscreen,
}

impl GuardKind {
    /// 三类遍历（unload 的 release_all 路径）。
    pub const ALL: [GuardKind; 3] = [GuardKind::Gpu, GuardKind::Audio, GuardKind::Fullscreen];
}

impl fmt::Display for GuardKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            GuardKind::Gpu => "gpu",
            GuardKind::Audio => "audio",
            GuardKind::Fullscreen => "fullscreen",
        };
        f.write_str(s)
    }
}

/// 持有形态（02 §5.1 降级条款）：独占 or 宽限耗尽后的降级共享。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ownership {
    /// 独占持有（Drop 即释放槽位）。
    Exclusive,
    /// 降级共享（宽限耗尽路径；**不持有槽位**，Drop 不动持有者表）。
    DegradedShared,
}

/// 抢占宽限（02-529：500ms 单次宽限即降级，禁 panic；上层循环节奏参数）。
pub const SWITCH_GRACE_MS: u64 = 500;
/// 宽限轮询步进（02 §5.1 伪代码 50ms）。
pub const GRACE_POLL_MS: u64 = 50;

/// RAII 持有凭证（02 表 N4：Drop 毫秒级、100 次切换无泄漏）。
///
/// 单持有者语义：同一 `GuardKind` 全局最多一把 Exclusive 凭证；
/// 降级凭证不与持有者表耦合（`ownership() == DegradedShared` 时 Drop 为 no-op）。
pub struct GuardHandle<'a> {
    hub: &'a GuardHub,
    kind: GuardKind,
    holder: String,
    ownership: Ownership,
}

impl<'a> GuardHandle<'a> {
    pub fn kind(&self) -> GuardKind {
        self.kind
    }

    pub fn holder(&self) -> &str {
        &self.holder
    }

    pub fn ownership(&self) -> Ownership {
        self.ownership
    }

    /// 宽限耗尽降级路径判定（上层据此渲染 05 §4.1 Toast）。
    pub fn is_degraded(&self) -> bool {
        self.ownership == Ownership::DegradedShared
    }
}

impl Drop for GuardHandle<'_> {
    fn drop(&mut self) {
        if self.ownership == Ownership::Exclusive {
            self.hub.release(self.kind, &self.holder);
        }
    }
}

impl fmt::Debug for GuardHandle<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GuardHandle")
            .field("kind", &self.kind)
            .field("holder", &self.holder)
            .field("ownership", &self.ownership)
            .finish()
    }
}

/// Guard 仲裁中枢（进程内每 Profile 一份；`Mutex` 仅护持有者表，临界区无 await）。
pub struct GuardHub {
    slots: Mutex<[Option<String>; 3]>,
}

impl GuardHub {
    pub fn new() -> Self {
        GuardHub {
            slots: Mutex::new([None, None, None]),
        }
    }

    fn slot_index(kind: GuardKind) -> usize {
        match kind {
            GuardKind::Gpu => 0,
            GuardKind::Audio => 1,
            GuardKind::Fullscreen => 2,
        }
    }

    /// 非阻塞快路径（02 §5.1 伪代码 `try_acquire`）：槽位空闲 → Exclusive 凭证；
    /// 已被任何域名持有（含自己）→ None（单持有者语义，重入由上层组合而非叠凭证）。
    pub fn try_acquire(&self, kind: GuardKind, holder: &str) -> Option<GuardHandle<'_>> {
        let mut slots = self.slots.lock().expect("guard 表锁中毒（临界区无 panic）");
        let slot = &mut slots[Self::slot_index(kind)];
        if slot.is_some() {
            return None;
        }
        *slot = Some(holder.to_string());
        Some(GuardHandle {
            hub: self,
            kind,
            holder: holder.to_string(),
            ownership: Ownership::Exclusive,
        })
    }

    /// 降级共享凭证（宽限耗尽路径；02 §5.1 `Self::degraded_shared(kind, cur)`）：
    /// **不写持有者表**——旧持有者仍占槽，本凭证 Drop 时无副作用。
    pub fn degraded(&self, kind: GuardKind, holder: &str) -> GuardHandle<'_> {
        GuardHandle {
            hub: self,
            kind,
            holder: holder.to_string(),
            ownership: Ownership::DegradedShared,
        }
    }

    /// 只读持有者域名（02 §5.1 伪代码 `holder_of`：read-side 直接复制快照，
    /// 上层据此调 `request_shutdown(cur)` 并可读渲染「视频正在释放资源」）。
    pub fn holder_of(&self, kind: GuardKind) -> Option<String> {
        self.slots.lock().expect("guard 表锁中毒（临界区无 panic）")[Self::slot_index(kind)].clone()
    }

    /// 显式释放（上层 `release_all`/手工路径）：仅当持有者匹配才清槽，
    /// 返回被释放的域名（None=本就不是该域持有，幂等无 panic）。
    pub fn release(&self, kind: GuardKind, holder: &str) -> Option<String> {
        let mut slots = self.slots.lock().expect("guard 表锁中毒（临界区无 panic）");
        let slot = &mut slots[Self::slot_index(kind)];
        match slot.as_deref() {
            Some(cur) if cur == holder => {
                *slot = None;
                Some(holder.to_string())
            }
            _ => None,
        }
    }

    pub fn is_held(&self, kind: GuardKind) -> bool {
        self.slots.lock().expect("guard 表锁中毒（临界区无 panic）")[Self::slot_index(kind)]
            .is_some()
    }
}

impl Default for GuardHub {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_kind_display_stable() {
        assert_eq!(GuardKind::Gpu.to_string(), "gpu");
        assert_eq!(GuardKind::Audio.to_string(), "audio");
        assert_eq!(GuardKind::Fullscreen.to_string(), "fullscreen");
    }

    #[test]
    fn grace_constants_sane() {
        // 编译期常量不变式用 const 断言表达（勿退化为运行期 assert!，clippy 1.100 会判常值断言）
        const _: () = assert!(SWITCH_GRACE_MS > 0);
        const _: () = assert!(GRACE_POLL_MS > 0);
        const _: () = assert!(GRACE_POLL_MS < SWITCH_GRACE_MS);
        const _: () = assert!(GuardKind::ALL.len() == 3);
    }

    #[test]
    fn single_holder_exclusive_then_raii_release() {
        let hub = GuardHub::new();
        let media = hub
            .try_acquire(GuardKind::Audio, "media")
            .expect("空闲可拿");
        assert!(
            hub.try_acquire(GuardKind::Audio, "music").is_none(),
            "单持有者：异域后到被拒"
        );
        assert!(
            hub.try_acquire(GuardKind::Gpu, "music").is_some(),
            "异类能力互不阻塞"
        );
        assert_eq!(hub.holder_of(GuardKind::Audio).as_deref(), Some("media"));
        drop(media);
        assert!(!hub.is_held(GuardKind::Audio), "RAII Drop 即释放");
        assert!(hub.try_acquire(GuardKind::Audio, "music").is_some());
    }

    #[test]
    fn degraded_handle_does_not_own_slot() {
        let hub = GuardHub::new();
        let media = hub
            .try_acquire(GuardKind::Audio, "media")
            .expect("空闲可拿");
        // 宽限耗尽：music 拿降级凭证（MED-18 影院胜、音乐降级共享口径）。
        let music = hub.degraded(GuardKind::Audio, "music");
        assert_eq!(music.ownership(), Ownership::DegradedShared);
        assert!(music.is_degraded());
        assert_eq!(hub.holder_of(GuardKind::Audio).as_deref(), Some("media"));
        drop(music);
        assert_eq!(
            hub.holder_of(GuardKind::Audio).as_deref(),
            Some("media"),
            "降级凭证 Drop 不动持有者表"
        );
        drop(media);
        assert!(hub.holder_of(GuardKind::Audio).is_none());
    }

    #[test]
    fn release_matches_holder_and_is_idempotent() {
        let hub = GuardHub::new();
        let _lobby = hub.try_acquire(GuardKind::Gpu, "lobby").expect("空闲可拿");
        assert!(
            hub.release(GuardKind::Gpu, "media").is_none(),
            "异域误释放被拒"
        );
        let released = hub.try_acquire(GuardKind::Gpu, "lobby");
        // 同域二次 try_acquire 仍拒（单持有者），不制造第二把凭证。
        assert!(released.is_none());
        assert_eq!(
            hub.release(GuardKind::Gpu, "lobby").as_deref(),
            Some("lobby")
        );
        assert!(
            hub.release(GuardKind::Gpu, "lobby").is_none(),
            "重复释放幂等"
        );
        assert!(hub.holder_of(GuardKind::Gpu).is_none());
    }

    #[test]
    fn all_kinds_roundtrip() {
        let hub = GuardHub::new();
        for kind in GuardKind::ALL {
            assert!(!hub.is_held(kind));
            let handle = hub.try_acquire(kind, "media").expect("空闲可拿");
            assert_eq!(handle.kind(), kind);
            drop(handle);
            assert!(!hub.is_held(kind));
        }
    }

    #[test]
    fn handle_accessors_roundtrip() {
        let hub = GuardHub::new();
        let handle = hub
            .try_acquire(GuardKind::Fullscreen, "lobby")
            .expect("空闲可拿");
        assert_eq!(handle.kind(), GuardKind::Fullscreen);
        assert_eq!(handle.holder(), "lobby");
        assert_eq!(handle.ownership(), Ownership::Exclusive);
        assert!(!handle.is_degraded());
        // Debug 契约：三种能力域 + 持有形态可读（Debug 派生输出枚举变体名 Fullscreen，
        // 与 Display 的小写 "fullscreen" 不同——此处断言 Debug 形态）
        let dbg = format!("{handle:?}");
        assert!(dbg.contains("GuardHandle") && dbg.contains("Fullscreen"));
        assert!(dbg.contains("lobby") && dbg.contains("Exclusive"));
        drop(handle);
        assert!(!hub.is_held(GuardKind::Fullscreen));
    }
}
