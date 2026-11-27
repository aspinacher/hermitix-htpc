#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api_client;
mod auth;
mod cache;
mod config;
#[cfg(windows)]
mod heic_preview;
mod i18n;
mod theme;

#[cfg(feature = "gui")]
mod gui;

/// 单实例端口锁（用户裁定：hermitix 桌面客户端一律单实例，重复启动唤起既有窗口）
/// GTK 的跨进程 remote 激活在 Windows 依赖 DBus 会话（本机缺失），故用 TCP 锁自行实现。
const SINGLE_INSTANCE_ADDR: &str = "127.0.0.1:47830";


/// panic 落盘（windows_subsystem=windows 下控制台不可见，崩溃必须留痕）
fn install_panic_logger() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let dir = std::env::var("LOCALAPPDATA")
            .map(|d| std::path::PathBuf::from(d).join("hermitix-vision"))
            .unwrap_or_else(|_| {
                std::env::current_exe()
                    .ok()
                    .and_then(|e| e.parent().map(|p| p.join(".panic")))
                    .unwrap_or_else(|| std::path::PathBuf::from(".panic"))
            });
        let _ = std::fs::create_dir_all(&dir);
        let line = format!(
            "[{}] panic: {}\nbacktrace:\n{}\n====\n",
            chrono_like_now(),
            info,
            std::backtrace::Backtrace::force_capture()
        );
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("panic.log"))
            .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
        default(info);
    }));
}

/// 应用生命周期日志（exe 同级 app.log）：启动/锁/退出全程留痕
pub fn log_app(msg: &str) {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let _ = std::fs::create_dir_all(&dir);
    let line = format!("[{}] {}\n", chrono_like_now(), msg);
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("app.log"))
        .and_then(|mut f| std::io::Write::write_all(&mut f, line.as_bytes()));
}

fn chrono_like_now() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .to_string()
}

fn main() {
    install_panic_logger();
    log_app("process start");
    #[cfg(feature = "gui")]
    {
        match std::net::TcpListener::bind(SINGLE_INSTANCE_ADDR) {
            // 主实例：持锁并监听唤起命令
            Ok(listener) => {
                log_app("single-instance lock ACQUIRED (primary instance)");
                let (tx, rx) = async_channel::unbounded::<gui::ExternalMsg>();
                std::thread::spawn(move || {
                    use std::io::Read;
                    for stream in listener.incoming().flatten() {
                        let mut s = stream;
                        let mut buf = [0u8; 16];
                        let n = s.read(&mut buf).unwrap_or(0);
                        if n > 0 && buf[..n].starts_with(b"show") {
                            let _ = tx.try_send(gui::ExternalMsg::Present);
                        }
                    }
                });
                gui::run(rx);
                log_app("gui::run returned (app exiting)");
            }
            // 第二实例：唤起既有窗口后退出
            Err(_) => {
                log_app("second instance: lock held, sending show and exiting");
                use std::io::Write;
                if let Ok(mut s) = std::net::TcpStream::connect(SINGLE_INSTANCE_ADDR) {
                    let _ = s.write_all(b"show");
                    let _ = s.flush();
                }
                return;
            }
        }
    }

    #[cfg(not(feature = "gui"))]
    {
        // 无头模式预留（VC-9 打包/CI 用）
        println!("hermitix-vision headless core: not implemented yet");
    }
}
