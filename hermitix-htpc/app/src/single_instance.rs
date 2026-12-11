//! 单实例保护（㊿+13轮 · 用户实测「双窗口」根因：重复启动各开一窗）。
//!
//! 口径：
//! - **GUI 渠道**启动时对 `<profile_dir>/app.lock` 取**独占文件锁**（`File::try_lock`，Rust 1.89+ 稳定，
//!   **零新增依赖**）；已被别的进程持锁 → **不新开窗口**，提示后退出（exit code 0）；
//! - 锁文件落在 **Profile 数据目录**（**禁 OS 临时目录**，R8 合规）；Profile 切换 = 不同目录 = 互不阻塞；
//! - **headless 渠道不启用**（`#[cfg(not(feature = "headless"))]`）→ CI 并发 smoke 互不阻塞；
//! - 进程退出时 OS 自动释放锁（`File` drop → 句柄关闭），**禁**依赖手工清理锁文件。

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

/// 锁文件名（Profile 目录内）。
pub const LOCK_FILE_NAME: &str = "app.lock";

/// 已持锁的单实例哨兵（持锁期间文件句柄保持打开；句柄 drop 即释放锁）。
#[derive(Debug)]
pub struct InstanceLock {
    #[allow(dead_code)]
    file: File,
}

/// 尝试取得单实例锁。
///
/// - `Ok(lock)` = 本进程是唯一实例（锁随 `lock` drop 释放）；
/// - `Err(AlreadyRunning)` = 已有实例在跑（**调用方应提示并退出，不开第二个窗口**）；
/// - `Err(Io(error))` = 锁文件不可创建（如目录不可写）→ **不阻断启动**（降级为多实例，诚实记录）。
#[derive(Debug)]
pub enum AcquireError {
    /// 已有实例持锁。
    AlreadyRunning,
    /// 锁文件 IO 失败（**不阻断启动**）。
    Io(String),
}

/// 锁文件路径 = `<profile_dir>/app.lock`。
pub fn lock_path(profile_dir: &Path) -> PathBuf {
    profile_dir.join(LOCK_FILE_NAME)
}

/// 取得单实例锁（纯 IO；禁在此打印用户可见信息）。
pub fn acquire(profile_dir: &Path) -> Result<InstanceLock, AcquireError> {
    let path = lock_path(profile_dir);
    if let Some(parent) = path.parent() {
        if let Err(error) = std::fs::create_dir_all(parent) {
            return Err(AcquireError::Io(format!("创建 Profile 目录失败：{error}")));
        }
    }
    let file = match OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
    {
        Ok(file) => file,
        Err(error) => return Err(AcquireError::Io(format!("打开锁文件失败：{error}"))),
    };
    match file.try_lock() {
        Ok(()) => Ok(InstanceLock { file }),
        Err(_) => Err(AcquireError::AlreadyRunning),
    }
}

/// 单实例守卫（app 侧唯一调用点）：
///
/// - `Ok(Some(lock))` = 取得锁，继续启动；
/// - `Ok(None)` = 锁不可用但**不阻断启动**（降级多实例）；
/// - `Err(message)` = **已有实例在跑** → 调用方应提示并**不新开窗口**。
pub fn guard(profile: &hermitix_core::profile::Profile) -> Option<InstanceLock> {
    match acquire(&profile.dir()) {
        Ok(lock) => Some(lock),
        Err(AcquireError::AlreadyRunning) => {
            eprintln!(
                "Hermitix 已在运行（Profile {}）；本次启动不新开窗口。",
                profile.name()
            );
            // 已有实例 → **不新开窗口**直接退出（锁句柄随进程退出由 OS 释放）。
            std::process::exit(0);
        }
        Err(AcquireError::Io(message)) => {
            eprintln!("单实例锁不可用（不阻断启动）：{message}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 同一 Profile 目录**第二次**取锁必须失败（反例：双窗口根因）。
    #[test]
    fn second_acquire_on_same_profile_fails() {
        let dir = hermitix_core::tmp::unique("hermitix-si");
        let _ = std::fs::remove_dir_all(&dir);
        let first = acquire(&dir).expect("首次取锁应成功");
        let second = acquire(&dir);
        assert!(
            matches!(second, Err(AcquireError::AlreadyRunning)),
            "同一 Profile 第二次取锁必须判「已在运行」，实际：{second:?}"
        );
        drop(first);
        // 释放后应可再次取得（锁随句柄释放，不依赖删除锁文件）。
        let again = acquire(&dir);
        assert!(again.is_ok(), "释放后应能再次取得锁");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 锁文件落在 Profile 目录内（**禁 OS 临时目录**，R8 合规）。
    #[test]
    fn lock_file_lives_inside_profile_dir() {
        let dir = hermitix_core::tmp::unique("hermitix-si-path");
        let _ = std::fs::remove_dir_all(&dir);
        let path = lock_path(&dir);
        assert!(
            path.starts_with(&dir),
            "锁文件必须在 Profile 目录内：{path:?}"
        );
        assert_eq!(
            path.file_name().and_then(|n| n.to_str()),
            Some(LOCK_FILE_NAME)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
