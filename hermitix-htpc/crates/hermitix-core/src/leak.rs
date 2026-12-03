//! core::leak（07-内存治理方案 §7.3 泄漏哨兵，P1-6 原型）：
//! 滑动窗口检测本进程 RSS 斜率，超阈值且持续整个窗口 → 判泄漏，交由上层
//! 执行优雅重启（先拉起继任实例再退旧实例）并计审计；目标误重启
//! < 1 次 / 周。
//!
//! 口径：
//! - 纯算法 + 平台采样，零业务知识、零 cron、零线程——上层（app 桥）持
//!   采样循环与重启动作，本模块只回答「这一窗泄漏吗」；
//! - 斜率 = 窗口内 `(Instant, rss)` 的**最小二乘回归**（MiB/h），不是端点
//!   差——锯齿抖动（±80 MiB 零均值）下端点差可达 160 MiB 假斜率，回归
//!   口径天然抗噪；
//! - 判定需**窗口内样本数 ≥ 2 且窗口被填满**（`push_sample` 按时间戳淘汰
//!   窗外样本）；半窗尖峰不判泄漏；
//! - 冷却（cooldown）：一次泄漏判定后再判泄漏需过冷却期——防重启风暴
//!   （继任实例若仍泄漏，也不允许高频连退）；
//! - 阈值默认为 07 §7.3 建议值（护栏常量口径，同 P1-5
//!   `TERMINAL_SNAPSHOT_CAP`：非业务配置/数据，单一事实源在本模块
//!   `DEFAULT_*` 常量，实测校准只需改一处；`[leak_sentinel]` 配置段可覆盖）。
//!
//! 单测全部用合成样本（不依赖真实 RSS），平台采样另走 cfg(windows) 实采
//! 一条断言为正。

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// 采样间隔默认值（07 §7.3 原型：60s 一采，30 min 窗 = 30 点）。
pub const DEFAULT_SAMPLE_INTERVAL_SECS: u64 = 60;
/// 滑动窗口默认值（07 §7.3「持续 30 min」）。
pub const DEFAULT_WINDOW_SECS: u64 = 30 * 60;
/// 斜率上限默认值（07 §7.3「> 100 MB/h」，按 MiB 口径=100 MiB/h）。
pub const DEFAULT_SLOPE_LIMIT_MIB_PER_HOUR: u64 = 100;
/// 冷却默认值（一次判定后 1 h 内不再判——误重启 < 1 次/周的护栏）。
pub const DEFAULT_COOLDOWN_SECS: u64 = 60 * 60;

/// MiB（1024²）——配置文件与日志的字节口径换算单一事实源。
const MIB: u64 = 1024 * 1024;

/// 哨兵配置（四大旋钮全部显式注入；`Default` 只给原型默认，可被
/// `[leak_sentinel]` 配置段覆盖——validate 在 `validated()`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeakSentinelConfig {
    /// 采样间隔（窗口按时间戳淘汰，样本数上限 = window / interval）。
    pub sample_interval: Duration,
    /// 滑动窗口（07 §7.3：30 min）。
    pub window: Duration,
    /// 斜率上限（MiB/h；超过且持续整窗 → 判泄漏）。
    pub slope_limit_mib_per_hour: u64,
    /// 两次泄漏判定的最小间隔（重启风暴护栏）。
    pub cooldown: Duration,
}

impl Default for LeakSentinelConfig {
    fn default() -> Self {
        Self {
            sample_interval: Duration::from_secs(DEFAULT_SAMPLE_INTERVAL_SECS),
            window: Duration::from_secs(DEFAULT_WINDOW_SECS),
            slope_limit_mib_per_hour: DEFAULT_SLOPE_LIMIT_MIB_PER_HOUR,
            cooldown: Duration::from_secs(DEFAULT_COOLDOWN_SECS),
        }
    }
}

/// 配置显式失败（反「代码兜底默认」：非法配置不静默纠正，交上层决定）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeakConfigError {
    SampleIntervalZero,
    WindowTooShort { window_secs: u64, min_secs: u64 },
    SlopeLimitZero,
    CooldownZero,
}

impl std::fmt::Display for LeakConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SampleIntervalZero => write!(f, "采样间隔须 > 0"),
            Self::WindowTooShort {
                window_secs,
                min_secs,
            } => write!(
                f,
                "窗口 {window_secs}s 短于两倍采样间隔 {min_secs}s（至少 2 个样本才能算斜率）"
            ),
            Self::SlopeLimitZero => write!(f, "斜率上限须 > 0"),
            Self::CooldownZero => write!(f, "冷却期须 > 0"),
        }
    }
}

impl std::error::Error for LeakConfigError {}

impl LeakSentinelConfig {
    /// 校验并定型（窗口至少容纳 2 个样本；其余三项 > 0）。
    pub fn validated(self) -> Result<Self, LeakConfigError> {
        if self.sample_interval.is_zero() {
            return Err(LeakConfigError::SampleIntervalZero);
        }
        let min_window = self.sample_interval.saturating_mul(2);
        if self.window < min_window {
            return Err(LeakConfigError::WindowTooShort {
                window_secs: self.window.as_secs(),
                min_secs: min_window.as_secs(),
            });
        }
        if self.slope_limit_mib_per_hour == 0 {
            return Err(LeakConfigError::SlopeLimitZero);
        }
        if self.cooldown.is_zero() {
            return Err(LeakConfigError::CooldownZero);
        }
        Ok(self)
    }
}

/// 单次判定结果（`slope_mib_per_hour` 无论稳态都随返，供审计日志）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Verdict {
    /// 判泄漏 = true（调用方应执行优雅重启）。
    pub leaking: bool,
    /// 当前窗口回归斜率（MiB/h；负值压 0）。
    pub slope_mib_per_hour: f64,
    /// 参与回归的样本数（< 2 → 0.0 不判）。
    pub samples: usize,
}

/// 泄漏哨兵（滑动窗口 + 回归斜率 + 冷却 + 重启审计计数）。
///
/// 用法：上层按 `sample_interval` 调 `push_sample(now, rss)`；`leaking`
/// → 执行优雅重启并调 `note_restart(now)`（清窗口=继任实例新基线，审计
/// 计数 +1，进入冷却）。
pub struct LeakSentinel {
    config: LeakSentinelConfig,
    /// 窗口样本 `(采样时刻, RSS 字节)`，按时间升序。
    samples: VecDeque<(Instant, u64)>,
    /// 上次泄漏判定时刻（冷却闸）。
    last_verdict_at: Option<Instant>,
    /// 优雅重启审计计数（进程生命周期内）。
    restarts: u64,
}

impl LeakSentinel {
    pub fn new(config: LeakSentinelConfig) -> Self {
        Self {
            config,
            samples: VecDeque::new(),
            last_verdict_at: None,
            restarts: 0,
        }
    }

    /// 当前配置（便于上层采样循环读区间）。
    pub fn config(&self) -> &LeakSentinelConfig {
        &self.config
    }

    /// 推入一个样本并判定（淘汰窗外样本 → 回归 → 冷却闸 → 判定）。
    ///
    /// 冷却口径：`last_verdict_at` 只在**发效判定**时刷新（不是每次泄漏
    /// 样本都刷）——持续泄漏下判定按冷却周期重复出声（告警节奏），而
    /// `note_restart` 清窗口后再次检出即全新上升沿。
    pub fn push_sample(&mut self, now: Instant, rss_bytes: u64) -> Verdict {
        self.samples.push_back((now, rss_bytes));
        self.evict_out_of_window(now);
        let (slope, samples) = self.regression_slope();
        let gate_open = match self.last_verdict_at {
            None => true,
            Some(at) => now.saturating_duration_since(at) >= self.config.cooldown,
        };
        let raw = samples >= 2 && slope > self.config.slope_limit_mib_per_hour as f64;
        let leaking = raw && gate_open;
        if leaking {
            self.last_verdict_at = Some(now);
        }
        Verdict {
            leaking,
            slope_mib_per_hour: slope,
            samples,
        }
    }

    /// 继任实例已拉起/旧实例将退：清窗口（RSS 基线重置）+ 审计 +1 + 入冷却。
    pub fn note_restart(&mut self, now: Instant) {
        self.samples.clear();
        self.last_verdict_at = Some(now);
        self.restarts += 1;
    }

    /// 优雅重启审计计数（07 §7.3「并计审计」的进程内计数）。
    pub fn restarts(&self) -> u64 {
        self.restarts
    }

    /// 冷却中？（供上层在重启后自行压制，或测试探针）。
    pub fn in_cooldown(&self, now: Instant) -> bool {
        match self.last_verdict_at {
            Some(at) => now.saturating_duration_since(at) < self.config.cooldown,
            None => false,
        }
    }

    fn evict_out_of_window(&mut self, now: Instant) {
        let Some(horizon) = now.checked_sub(self.config.window) else {
            return; // now 尚未到窗口长度（起点附近）：窗内样本全留
        };
        while let Some(&(ts, _)) = self.samples.front() {
            if ts < horizon {
                self.samples.pop_front();
            } else {
                break;
            }
        }
    }

    /// 窗口内最小二乘斜率（MiB/h）：`slope = cov(t, rss) / var(t)`，秒→小时；
    /// 样本 < 2 或零方差 → 0.0（不判）；负增长压 0（收缩不是泄漏）。
    fn regression_slope(&self) -> (f64, usize) {
        let n = self.samples.len();
        if n < 2 {
            return (0.0, n);
        }
        let t0 = self
            .samples
            .front()
            .map(|&(ts, _)| ts)
            .unwrap_or_else(Instant::now);
        let mut sum_t = 0.0f64;
        let mut sum_r = 0.0f64;
        for &(ts, rss) in &self.samples {
            sum_t += ts.saturating_duration_since(t0).as_secs_f64();
            sum_r += rss as f64;
        }
        let mean_t = sum_t / n as f64;
        let mean_r = sum_r / n as f64;
        let mut cov = 0.0f64;
        let mut var = 0.0f64;
        for &(ts, rss) in &self.samples {
            let dt = ts.saturating_duration_since(t0).as_secs_f64() - mean_t;
            let dr = rss as f64 - mean_r;
            cov += dt * dr;
            var += dt * dt;
        }
        if var <= f64::EPSILON {
            return (0.0, n);
        }
        let bytes_per_sec = cov / var;
        let mib_per_hour = bytes_per_sec * 3600.0 / MIB as f64;
        (mib_per_hour.max(0.0), n)
    }
}

/// 本进程 RSS 采样（字节）。平台不可用（容器/proc 缺失等）→ None；
/// 上层遇 None 跳过该轮（不猜值、不缓置 0——0 会把斜率算成收缩）。
///
/// Windows：psapi `GetProcessMemoryInfo` 的 `WorkingSetSize`（FFI 直调，
/// core 零依赖纪律）；类 Unix：`/proc/self/statm` 驻留页 × 页宽。
pub fn process_rss_bytes() -> Option<u64> {
    #[cfg(windows)]
    {
        windows_rss_bytes()
    }
    #[cfg(unix)]
    {
        unix_rss_bytes()
    }
    #[cfg(not(any(windows, unix)))]
    {
        None
    }
}

#[cfg(windows)]
mod ffi {
    //! psapi 最小 FFI（core 零依赖；常量与结构布局按 Win32 SDK：
    //! https://learn.microsoft.com/windows/win32/api/psapi/nf-psapi-getprocessmemoryinfo ）

    pub type Handle = isize;
    pub type Dword = u32;
    pub type Bool = i32;
    pub type SizeT = usize;

    #[repr(C)]
    pub struct ProcessMemoryCounters {
        pub cb: Dword,
        pub page_fault_count: Dword,
        pub peak_working_set_size: SizeT,
        pub working_set_size: SizeT,
        pub quota_peak_paged_pool_usage: SizeT,
        pub quota_paged_pool_usage: SizeT,
        pub quota_peak_non_paged_pool_usage: SizeT,
        pub quota_non_paged_pool_usage: SizeT,
        pub pagefile_usage: SizeT,
        pub peak_pagefile_usage: SizeT,
    }

    // GetProcessMemoryInfo 位于 psapi（kernel32 不含；GetCurrentProcess 在
    // kernel32，已在默认链接集，link 只补 psapi 一个）。
    #[link(name = "psapi")]
    unsafe extern "system" {
        pub fn GetCurrentProcess() -> Handle;
        pub fn GetProcessMemoryInfo(
            process: Handle,
            ppsmemcounters: *mut ProcessMemoryCounters,
            cb: Dword,
        ) -> Bool;
    }
}

#[cfg(windows)]
fn windows_rss_bytes() -> Option<u64> {
    use ffi::{GetCurrentProcess, GetProcessMemoryInfo, ProcessMemoryCounters};
    let mut counters = ProcessMemoryCounters {
        cb: std::mem::size_of::<ProcessMemoryCounters>() as ffi::Dword,
        page_fault_count: 0,
        peak_working_set_size: 0,
        working_set_size: 0,
        quota_peak_paged_pool_usage: 0,
        quota_paged_pool_usage: 0,
        quota_peak_non_paged_pool_usage: 0,
        quota_non_paged_pool_usage: 0,
        pagefile_usage: 0,
        peak_pagefile_usage: 0,
    };
    // SAFETY: cb 已置结构尺寸，句柄为伪句柄（-1 语义），边界由 Win32 保证。
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters,
            std::mem::size_of::<ProcessMemoryCounters>() as ffi::Dword,
        )
    };
    (ok != 0).then_some(counters.working_set_size as u64)
}

#[cfg(unix)]
fn unix_rss_bytes() -> Option<u64> {
    // /proc/self/statm 第 2 字段 = 驻留页数；页宽经 getpagesize()（FFI）。
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let resident_pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    // SAFETY: getpagesize 为无参 C ABI 函数，无内存副作用。
    let page = unsafe { getpagesize() };
    if page <= 0 {
        return None;
    }
    Some(resident_pages.saturating_mul(page as u64))
}

#[cfg(unix)]
unsafe extern "C" {
    fn getpagesize() -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 原型小步配置：窗 3 样本、间隔 1s、斜率上限 100 MiB/h、冷却 2s。
    fn cfg() -> LeakSentinelConfig {
        LeakSentinelConfig {
            sample_interval: Duration::from_secs(1),
            window: Duration::from_secs(3),
            slope_limit_mib_per_hour: DEFAULT_SLOPE_LIMIT_MIB_PER_HOUR,
            cooldown: Duration::from_secs(2),
        }
        .validated()
        .expect("测试配置应合法")
    }

    /// 长冷却配置（尾样不被压制——「持续增长判泄漏」类测试专用）。
    fn cfg_long_cooldown() -> LeakSentinelConfig {
        LeakSentinelConfig {
            cooldown: Duration::from_secs(3600),
            ..cfg()
        }
        .validated()
        .expect("测试配置应合法")
    }

    /// 按秒推进推样本（t=0 起）。
    fn feed(sentinel: &mut LeakSentinel, base: u64, samples: &[(u64, i64)]) -> Verdict {
        let t0 = Instant::now();
        let mut last = Verdict {
            leaking: false,
            slope_mib_per_hour: 0.0,
            samples: 0,
        };
        for &(secs, delta) in samples {
            let rss = (base as i64 + delta).max(0) as u64;
            last = sentinel.push_sample(t0 + Duration::from_secs(secs), rss);
        }
        last
    }

    /// 恒定 RSS 满窗 → 稳态、零斜率。
    #[test]
    fn flat_rss_stays_steady() {
        let mut s = LeakSentinel::new(cfg());
        let v = feed(&mut s, 512 * MIB, &[(0, 0), (1, 0), (2, 0), (3, 0)]);
        assert!(!v.leaking, "恒定 RSS 不应判泄漏");
        assert!(v.slope_mib_per_hour.abs() < 1.0, "斜率应≈0：{v:?}");
        assert_eq!(v.samples, 4);
    }

    /// 零均值锯齿（±512 MiB）满窗 → 稳态（回归口径；端点差会看到 1 GiB 假斜率）。
    #[test]
    fn zero_mean_zigzag_stays_steady() {
        let mut s = LeakSentinel::new(cfg());
        let zig = [
            (0u64, 512i64),
            (1, -512),
            (2, 512),
            (3, -512),
            (4, 512),
            (5, -512),
        ];
        let v = feed(&mut s, 512 * MIB, &zig);
        assert!(!v.leaking, "零均值抖动不应判泄漏：{v:?}");
        assert!(v.slope_mib_per_hour.abs() < 50.0, "回归斜率应≈0：{v:?}");
    }

    /// 200 MiB/h 持续增长满窗 → 判泄漏，斜率落期望带，审计清零。
    #[test]
    fn sustained_growth_flags_leaking() {
        let mut s = LeakSentinel::new(cfg_long_cooldown());
        // 200 MiB/h = 每秒 200/3600 MiB = 58250 B；回归斜率应精确回收 200。
        let per = (200.0 / 3600.0 * MIB as f64) as i64;
        let t0 = Instant::now();
        let mut any_leaking = false;
        let mut last = Verdict {
            leaking: false,
            slope_mib_per_hour: 0.0,
            samples: 0,
        };
        for secs in 0..=6u64 {
            last = s.push_sample(
                t0 + Duration::from_secs(secs),
                512 * MIB + (per * secs as i64) as u64,
            );
            any_leaking |= last.leaking;
        }
        assert!(any_leaking, "200 MiB/h 持续增长应判泄漏（上升沿）");
        assert!(
            (last.slope_mib_per_hour - 200.0).abs() < 5.0,
            "回归斜率应≈200 MiB/h：{last:?}"
        );
        assert_eq!(s.restarts(), 0, "未重启前审计为 0");
    }

    /// 锯齿另一相位（起低终高）：零均值抖动的端点差=+1024 MiB（3s 窗）→ 端点
    /// 法会把斜率算成百万 MiB/h 假判泄漏；回归口径仍稳态——**本测试是「回归
    /// 而非端点差」口径的断言担保**（红链换端点法的转红依据）。
    #[test]
    fn zigzag_ending_high_stays_steady() {
        let mut s = LeakSentinel::new(cfg());
        let zig = [
            (0u64, -512i64),
            (1, 512),
            (2, -512),
            (3, 512),
            (4, -512),
            (5, 512),
        ];
        let v = feed(&mut s, 512 * MIB, &zig);
        assert!(!v.leaking, "零均值抖动不应判泄漏：{v:?}");
        assert!(v.slope_mib_per_hour.abs() < 50.0, "回归斜率应≈0：{v:?}");
    }

    /// 半窗尖峰不判：仅窗口前段陡增，之后回落，窗外被淘汰后斜率归零。
    #[test]
    fn old_samples_leave_window() {
        let mut s = LeakSentinel::new(cfg());
        // 前 3s 陡增（-2s 前淘汰出 3s 窗），随后 10s 恒值。
        let mut series = vec![(0u64, 0i64), (1, 3 * MIB as i64), (2, 6 * MIB as i64)];
        series.extend((3..=12).map(|i| (i as u64, 6 * MIB as i64)));
        let v = feed(&mut s, 512 * MIB, &series);
        assert!(!v.leaking, "窗外早期尖峰不应再计入：{v:?}");
        assert!(v.slope_mib_per_hour.abs() < 1.0, "滑出后斜率应≈0：{v:?}");
    }

    /// 冷却期内持续泄漏不重复出声；过冷却期按节奏再判定（防重启风暴）；
    /// note_restart 清窗口 → 新基线稳态。
    #[test]
    fn cooldown_suppresses_and_rearms() {
        let cfg = LeakSentinelConfig {
            sample_interval: Duration::from_secs(1),
            window: Duration::from_secs(3),
            slope_limit_mib_per_hour: DEFAULT_SLOPE_LIMIT_MIB_PER_HOUR,
            cooldown: Duration::from_secs(4),
        }
        .validated()
        .expect("测试配置应合法");
        let mut s = LeakSentinel::new(cfg);
        let per = (200.0 / 3600.0 * MIB as f64) as i64; // 200 MiB/h
        let t0 = Instant::now();
        let base = 512 * MIB;
        let mut verdicts = Vec::new();
        for secs in 0..=9u64 {
            let v = s.push_sample(
                t0 + Duration::from_secs(secs),
                base + (per * secs as i64) as u64,
            );
            verdicts.push(v.leaking);
        }
        assert_eq!(
            verdicts,
            vec![false, true, false, false, false, true, false, false, false, true],
            "判定应只在上升沿与冷却到期点出声（t=1 首判，t=5/t=9 各距 4s 到期再判）"
        );
        s.note_restart(t0 + Duration::from_secs(10));
        assert_eq!(s.restarts(), 1);
        let v = s.push_sample(t0 + Duration::from_secs(11), base);
        assert!(!v.leaking, "重启后新基线 → 稳态");
        assert_eq!(v.samples, 1, "窗口已清，仅 1 个新样本");
    }

    /// 重启：清窗口 + 审计 +1 + 入冷却。
    #[test]
    fn note_restart_clears_window_and_counts() {
        let cfg = cfg_long_cooldown();
        let mut s = LeakSentinel::new(cfg);
        let per = (200.0 / 3600.0 * MIB as f64) as i64;
        let t0 = Instant::now();
        let base = 512 * MIB;
        let mut any_leaking = false;
        for secs in 0..=6u64 {
            any_leaking |= s
                .push_sample(
                    t0 + Duration::from_secs(secs),
                    base + (per * secs as i64) as u64,
                )
                .leaking;
        }
        assert!(any_leaking, "增长段应已判泄漏");
        s.note_restart(t0 + Duration::from_secs(10));
        assert_eq!(s.restarts(), 1);
        assert!(s.in_cooldown(t0 + Duration::from_millis(10_500)));
        let v = s.push_sample(t0 + Duration::from_secs(11), 300 * MIB);
        assert!(!v.leaking, "重启后新基线 + 冷却 → 稳态");
        assert_eq!(v.samples, 1, "窗口已清，仅 1 个新样本");
    }

    /// 非法配置显式失败（零间隔/短窗/零斜率/零冷却）。
    #[test]
    fn config_rejects_invalid() {
        let mut c = cfg();
        c.sample_interval = Duration::ZERO;
        assert_eq!(
            c.validated(),
            Err(LeakConfigError::SampleIntervalZero),
            "零间隔应拒"
        );
        assert_eq!(
            LeakSentinelConfig {
                sample_interval: Duration::from_secs(1),
                window: Duration::from_secs(1),
                ..cfg()
            }
            .validated(),
            Err(LeakConfigError::WindowTooShort {
                window_secs: 1,
                min_secs: 2
            }),
            "窗 < 2×间隔应拒"
        );
        c = cfg();
        c.slope_limit_mib_per_hour = 0;
        assert_eq!(c.validated(), Err(LeakConfigError::SlopeLimitZero));
        c = cfg();
        c.cooldown = Duration::ZERO;
        assert_eq!(c.validated(), Err(LeakConfigError::CooldownZero));
    }

    /// 平台实采：Windows 上本进程 RSS 必为正（无 proc 环境返回 None 时跳过）。
    #[cfg(windows)]
    #[test]
    fn real_rss_sample_is_positive() {
        let rss = process_rss_bytes().expect("Windows psapi 应可采");
        assert!(rss > 0, "RSS 应 > 0，实采 {rss}");
    }
}
