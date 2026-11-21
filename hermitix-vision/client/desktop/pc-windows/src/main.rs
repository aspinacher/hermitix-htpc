#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api_client;
mod auth;
mod cache;
mod config;

#[cfg(feature = "gui")]
mod gui;

/// 单实例端口锁（用户裁定：hermitix 桌面客户端一律单实例，重复启动唤起既有窗口）
/// GTK 的跨进程 remote 激活在 Windows 依赖 DBus 会话（本机缺失），故用 TCP 锁自行实现。
const SINGLE_INSTANCE_ADDR: &str = "127.0.0.1:47830";

fn main() {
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
        // 无头模式预留（VC-9 打包/CI 用）
        println!("hermitix-vision headless core: not implemented yet");
    }
}
