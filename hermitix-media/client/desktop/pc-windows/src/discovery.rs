//! 局域网自动发现：通过 mDNS/DNS-SD 查找 Hermit Media 服务端。
//!
//! mdns crate 基于 async-std，因此放在独立线程中用 `block_on` 驱动，
//! 与主程序使用的 tokio 运行时互不干扰。

use futures_util::pin_mut;
use futures_util::stream::StreamExt;
use mdns::{Error, Record, RecordKind};
use std::net::IpAddr;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

/// 服务端在 mDNS 上注册的服务类型（与 discovery 插件 DiscoveryAnnouncement.SERVICE_TYPE 一致：
/// 旧 lobby/media 两类型已合并为统一 _hermitix._tcp.local.，此前沿用旧类型导致永远发现不了）
#[allow(dead_code)]
pub
const SERVICE_TYPE: &str = "_hermitix._tcp.local.";

/// 发现的服务器信息
#[derive(Debug, Clone)]
pub struct ServerInfo {
    pub addr: IpAddr,
    pub port: u16,
}

/// 在后台线程中持续监听 mDNS，返回通道接收端。
pub fn start_discovery() -> (Sender<()>, Receiver<ServerInfo>) {
    let (tx, rx) = channel::<ServerInfo>();
    let (stop_tx, stop_rx) = channel::<()>();

    std::thread::spawn(move || {
        async_std::task::block_on(listen_loop(tx, stop_rx));
    });

    (stop_tx, rx)
}

async fn listen_loop(tx: Sender<ServerInfo>, stop: Receiver<()>) {
    loop {
        if stop.try_recv().is_ok() {
            return;
        }
        match discover_once(&tx).await {
            Ok(()) => {}
            Err(e) => {
                eprintln!("mDNS 监听出错: {}", e);
                async_std::task::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}

async fn discover_once(tx: &Sender<ServerInfo>) -> Result<(), Error> {
    // 每轮监听 15 秒内的应答
    let stream = mdns::discover::all(SERVICE_TYPE, Duration::from_secs(15))?.listen();
    pin_mut!(stream);

    while let Some(Ok(response)) = stream.next().await {
        let addr = response.records().filter_map(to_ip_addr).next();
        let port = response
            .records()
            .filter_map(to_port)
            .next()
            .unwrap_or(8080);
        if let Some(addr) = addr {
            let info = ServerInfo { addr, port };
            // 接收端已关闭则退出
            if tx.send(info).is_err() {
                return Ok(());
            }
        }
    }
    Ok(())
}

fn to_ip_addr(record: &Record) -> Option<IpAddr> {
    match record.kind {
        RecordKind::A(addr) => Some(addr.into()),
        RecordKind::AAAA(addr) => Some(addr.into()),
        _ => None,
    }
}

fn to_port(record: &Record) -> Option<u16> {
    match record.kind {
        RecordKind::SRV { port, .. } => Some(port),
        _ => None,
    }
}