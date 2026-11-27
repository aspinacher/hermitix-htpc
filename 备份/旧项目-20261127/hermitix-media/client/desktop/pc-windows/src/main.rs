#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// 无头构建（--no-default-features）：GUI 专用函数未被引用属预期（cli 验证模式
// 只走发现/配对/列表/播放链），仅在此构建形态豁免 dead_code；默认 GUI 构建
// 保持完整零警告纪律
#![cfg_attr(not(feature = "gui"), allow(dead_code))]

mod api_client;
mod auth;
#[cfg(feature = "gui")]
mod gui;
#[cfg(feature = "gui")]
mod i18n;
#[cfg(feature = "gui")]
mod theme;
#[cfg(feature = "gui")]
mod ui;
mod cache;
mod cli;
mod discovery;
mod library;
mod player;
mod qr;
mod transcode;
/// 单实例锁地址（避开 vision 的 47830）
#[cfg(feature = "gui")]
const SINGLE_INSTANCE_ADDR: &str = "127.0.0.1:47831";

fn main() {
    // B8：panic 落盘（windows_subsystem=windows 下控制台不可见，崩溃必须留痕）
    std::panic::set_hook(Box::new(|info| {
        let dir = std::env::var("LOCALAPPDATA")
            .ok()
            .filter(|v| !v.is_empty())
            .map(|b| format!("{}\\hermitix-media", b))
            .unwrap_or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|d| d.to_string_lossy().to_string()))
                    .unwrap_or_else(|| ".".to_string())
            });
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(format!("{}\\panic.log", dir))
        {
            use std::io::Write;
            let _ = writeln!(f, "[{}] panic: {}", std::process::id(), info);
        }
    }));
    #[cfg(feature = "gui")]
    #[cfg(feature = "gui")]
    {
        match std::net::TcpListener::bind(SINGLE_INSTANCE_ADDR) {
            // 主实例：持锁并监听唤起命令
            Ok(listener) => {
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
            }
            // 第二实例：唤起既有窗口后退出
            Err(_) => {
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
        // 无头模式：用于在没有 GTK 的环境下验证与播放链路
        cli::run();
    }
}
