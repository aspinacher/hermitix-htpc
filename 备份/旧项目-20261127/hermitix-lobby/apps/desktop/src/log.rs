//! 客户端文件日志（GUI 子系统无控制台：GLib 写 stderr 会因 fd 无效而 fatal abort）。
//!
//! 三层职责（根因与证据链见 docs/执行计划/崩溃修复.md）：
//! ① 替换 GLib 默认 log writer —— 消息全部落文件，永不再碰 stderr fd；
//! ② 承接 Rust 侧诊断输出（替代 eprintln!，GUI 下写无效 stderr 会 panic）；
//! ③ panic hook 落盘 —— 崩溃留证据。

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static LOG: OnceLock<Mutex<File>> = OnceLock::new();
const ROTATE_BYTES: u64 = 5 * 1024 * 1024;
pub static LOW_MEM: AtomicBool = AtomicBool::new(false);

/// 日志文件路径：%APPDATA%\hermitix-lobby\client.log（与 hermit.db 同目录）。
pub fn path() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| String::from("."));
    std::path::Path::new(&base).join("hermitix-lobby").join("client.log")
}

/// 必须在 main() 最早处调用（先于 gtk 初始化与单实例锁）。
pub fn init() {
    if let Some(dir) = path().parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    rotate_if_large();
    if let Ok(f) = OpenOptions::new().create(true).append(true).open(path()) {
        let _ = LOG.set(Mutex::new(f));
    }
    line("---- 启动 ----");
    install_glib_writer();
    install_panic_hook();
    start_mem_watchdog();
}

/// 追加一行（线程安全；任何失败静默忽略——日志绝不能反过来弄垮程序）。
pub fn line(msg: &str) {
    let Some(m) = LOG.get() else { return };
    let Ok(mut f) = m.lock() else { return };
    let _ = writeln!(f, "{} {}", now_ms(), msg.replace('\n', " | "));
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn rotate_if_large() {
    let p = path();
    let Ok(meta) = std::fs::metadata(&p) else { return };
    if meta.len() < ROTATE_BYTES {
        return;
    }
    let mut old = p.clone().into_os_string();
    old.push(".old");
    let _ = std::fs::rename(&p, PathBuf::from(old));
}

fn install_glib_writer() {
    // GLib 消息（GTK/ADW/GDK 的 warning、critical 等）改写文件；返回 Handled
    // 使默认写入器（按 fd 打开 stderr —— GUI 下无效，g_error 必炸）不再执行。
    glib::log_set_writer_func(|level, fields| {
        let mut msg = String::new();
        for f in fields {
            if let Some(v) = f.value_str() {
                if !msg.is_empty() {
                    msg.push_str(" | ");
                }
                msg.push_str(f.key());
                msg.push('=');
                msg.push_str(v);
            }
        }
        line(&format!("glib[{level:?}] {msg}"));
        glib::LogWriterOutput::Handled
    });
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let bt = std::backtrace::Backtrace::force_capture();
        line(&format!("PANIC: {info}"));
        line(&format!("PANIC-BT: {bt}"));
    }));
}

/// 低内存降载开关：看门狗置位，重活入口（ROM 扫描等）先检查——
/// 内存不足时暂缓重活（先做别的工作），而不是放任分配失败把进程搞崩。
pub fn low_mem() -> bool {
    LOW_MEM.load(Ordering::Relaxed)
}

/// 纯函数：可用内存(MB)/系统负载(%) → (是否低内存, 说明)。
fn mem_verdict(avail_mb: u64, load_pct: u32) -> (bool, String) {
    if avail_mb < 256 {
        (true, format!("可用内存严重不足（{avail_mb}MB，负载 {load_pct}%）"))
    } else if avail_mb < 512 {
        (true, format!("可用内存不足（{avail_mb}MB，负载 {load_pct}%）"))
    } else {
        (false, format!("内存正常（可用 {avail_mb}MB，负载 {load_pct}%）"))
    }
}

#[repr(C)]
struct MemoryStatusEx {
    dw_length: u32,
    dw_memory_load: u32,
    ull_total_phys: u64,
    ull_avail_phys: u64,
    ull_total_page_file: u64,
    ull_avail_page_file: u64,
    ull_total_virtual: u64,
    ull_avail_virtual: u64,
    ull_avail_extended_virtual: u64,
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GlobalMemoryStatusEx(lpBuffer: *mut MemoryStatusEx) -> i32;
}

/// 每 30 秒查一次内存水位；状态翻转才记日志（避免刷屏）。
fn start_mem_watchdog() {
    glib::timeout_add_seconds_local(30, move || {
        check_mem_once();
        glib::ControlFlow::Continue
    });
    check_mem_once();
}

#[cfg(windows)]
fn check_mem_once() {
    let mut st = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut st) };
    if ok == 0 {
        return; // 查询失败不降载、不打扰
    }
    let avail_mb = (st.ull_avail_phys / (1024 * 1024)) as u64;
    let (low, why) = mem_verdict(avail_mb, st.dw_memory_load);
    let prev = LOW_MEM.swap(low, Ordering::Relaxed);
    if prev != low {
        line(&format!(
            "内存水位变化：{why}（重活{}）",
            if low { "已进入暂缓" } else { "已恢复" }
        ));
    }
}

#[cfg(not(windows))]
fn check_mem_once() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 路径落在_appdata_目录() {
        let p = path();
        let s = p.to_string_lossy();
        assert!(s.contains("hermitix-lobby"), "{s}");
        assert!(s.ends_with("client.log"), "{s}");
    }

    #[test]
    fn 初始化后可写行() {
        init();
        line("单测写入");
        assert!(std::fs::metadata(path()).is_ok());
    }
    #[test]
    fn 内存判定阈值() {
        let (low, _) = mem_verdict(600, 80);
        assert!(!low);
        let (low, why) = mem_verdict(400, 90);
        assert!(low && why.contains("不足"), "{why}");
        let (low, why) = mem_verdict(200, 97);
        assert!(low && why.contains("严重"), "{why}");
    }
}
