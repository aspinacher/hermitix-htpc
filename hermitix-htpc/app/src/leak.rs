//! 泄漏哨兵 app 桥（P1-6，07-内存治理方案 §7.3）：后台线程按配置采本进程
//! RSS 交 hermitix-core::leak 判定；检出泄漏 → 审计 + 优雅重启。
//!
//! 接线口径：
//! - 启动期一次接线（run_gui），配置缺 `[leak_sentinel]` 段 → **哨兵不启动**
//!   （显式配置才启用；core 不自备 07 建议值）；
//! - 段存在而 validate 失败（零间隔/短窗/零斜率/零冷却）→ eprintln 显式
//!   失败、不兜底默认（反硬编码纪律）；
//! - 重启顺序=**先退后起**：APP_ID 单实例语义下「先起后退」会被旧主实例吞掉
//!   激活（继任进程转发信号后自退，旧实例再退=无人生还）；旧实例退出后
//!   `RESTART_SPAWN_DELAY` 延迟拉起继任实例（无壳引号、直起 exe）；
//! - 采样不可用（平台/proc 缺失）→ 当轮跳过，不猜值不置 0（0 会把斜率算成
//!   收缩，反向掩盖泄漏）。

use hermitix_core::config::ConfigStore;
use hermitix_core::leak::{process_rss_bytes, LeakSentinel, LeakSentinelConfig};
use std::cell::RefCell;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

/// 继任实例拉起延迟：旧实例退出释放 APP_ID 单实例注册的宽限（先起后退会被
/// 单实例语义吞激活——见模块 doc；2s 覆盖 GTK run loop 收尾到进程退尽）。
const RESTART_SPAWN_DELAY: Duration = Duration::from_secs(2);

/// 哨兵接线（run_gui 启动期调用一次）。段缺席/配置非法均不启动（前者静默、
/// 后者显式 eprintln），调用方无分支义务。
pub fn spawn_sentinel(store: &Rc<RefCell<ConfigStore>>) {
    let Some(prefs) = store.borrow().config().leak_sentinel else {
        return; // 无 [leak_sentinel] 段：哨兵不启用（显式配置才启动）
    };
    let config = LeakSentinelConfig {
        sample_interval: Duration::from_secs(prefs.sample_interval_secs),
        window: Duration::from_secs(prefs.window_secs),
        slope_limit_mib_per_hour: prefs.slope_limit_mib_per_hour,
        cooldown: Duration::from_secs(prefs.cooldown_secs),
    };
    let config = match config.validated() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("[leak-sentinel] 配置非法，哨兵不启动：{error}");
            return;
        }
    };
    let interval = config.sample_interval;
    let started = Instant::now();
    let sentinel = thread::Builder::new()
        .name("leak-sentinel".to_owned())
        .spawn(move || {
            let mut sentinel = LeakSentinel::new(config);
            loop {
                thread::sleep(interval);
                let Some(rss) = process_rss_bytes() else {
                    continue; // 平台不可采：当轮跳过
                };
                let now = Instant::now();
                let verdict = sentinel.push_sample(now, rss);
                if !verdict.leaking {
                    continue;
                }
                eprintln!(
                    "[leak-sentinel] 检出泄漏：斜率 {:.1} MiB/h > {} MiB/h（{} 样本，运行 {}s），优雅重启（进程内第 {} 次）",
                    verdict.slope_mib_per_hour,
                    sentinel.config().slope_limit_mib_per_hour,
                    verdict.samples,
                    started.elapsed().as_secs(),
                    sentinel.restarts() + 1,
                );
                graceful_restart(&mut sentinel, now);
            }
        });
    match sentinel {
        Ok(_) => {}
        Err(error) => eprintln!("[leak-sentinel] 采样线程创建失败，哨兵不启动：{error}"),
    }
}

/// 优雅重启：审计计数 + 清窗口（继任实例新基线）→ 旧实例退场 → 延迟拉起继任。
fn graceful_restart(sentinel: &mut LeakSentinel, now: Instant) {
    sentinel.note_restart(now);
    hermitix_ui::request_graceful_quit();
    thread::spawn(move || {
        thread::sleep(RESTART_SPAWN_DELAY);
        match std::env::current_exe() {
            Ok(exe) => match std::process::Command::new(exe).spawn() {
                Ok(child) => {
                    eprintln!("[leak-sentinel] 继任实例已拉起：pid {}", child.id())
                }
                Err(error) => eprintln!("[leak-sentinel] 继任实例拉起失败：{error}"),
            },
            Err(error) => eprintln!("[leak-sentinel] 当前可执行路径取失败：{error}"),
        }
    });
}
