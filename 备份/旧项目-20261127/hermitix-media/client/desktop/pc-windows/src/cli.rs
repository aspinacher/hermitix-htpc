//! 无头模式：按真实播放链路执行一次端到端验证。
//!
//! 1. mDNS 自动发现服务端（5 秒超时，失败时读 HERMIT_SERVER）
//! 2. 请求服务信息 /api/discover
//! 3. 扫码一键登录：生成 pair -> 轮询绑定状态（等待 60 秒）
//! 4. 拉取媒体列表
//! 5. 对首个视频调用 /play 并用 mpv 播放
//!
//! 该模式让网络、发现、鉴权、播放链路在没有 GTK 的机器上也能验证。

use crate::api_client::ApiClient;
use crate::auth;
use crate::cache;
use crate::discovery::{self, ServerInfo};
use crate::library;
use crate::player::Player;
use crate::qr;

use std::time::Duration;

#[allow(dead_code)]
pub fn run() {
    println!("== Hermit Media 客户端（无头模式）==");

    let base = match resolve_server() {
        Some(u) => u,
        None => {
            eprintln!("未找到服务端。请确认：");
            eprintln!("  1. 服务端已启动（java -jar hermitix-media-server.jar）");
            eprintln!("  2. 客户端与服务端在同一局域网（mDNS 可发现）");
            eprintln!("  3. 或设置环境变量 HERMIT_SERVER，如 http://192.168.1.10:8080");
            std::process::exit(2);
        }
    };
    println!("服务端: {}", base);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("创建 tokio 运行失败");

    let result = rt.block_on(run_flow(base));
    if let Err(e) = result {
        eprintln!("流程失败: {}", e);
        std::process::exit(1);
    }
}

/// 依次尝试：本地缓存 -> mDNS 发现 -> HERMIT_SERVER 环境变量
#[allow(dead_code)]
fn resolve_server() -> Option<String> {
    // 1. 上次连接过的服务端（秒连）
    if let Some(cached) = cache::last_server() {
        println!("使用缓存的服务端: {}", cached);
        return Some(cached);
    }

    // 2. mDNS 自动发现
    let (_stop, rx) = discovery::start_discovery();
    if let Ok(ServerInfo { addr, port }) = rx.recv_timeout(Duration::from_secs(8)) {
        let url = format!("http://{}:{}", addr, port);
        println!("mDNS 发现服务端: {}", url);
        cache::remember_server(&url);
        return Some(url);
    }

    // 3. 环境变量兜底
    if let Ok(env) = std::env::var("HERMIT_SERVER") {
        if !env.trim().is_empty() {
            return Some(env.trim().to_string());
        }
    }
    None
}

#[allow(dead_code)]
async
fn run_flow(base: String) -> Result<(), String> {
    // 注意：token 在登录后才拿到，因此这里必须可变，并在拿到后 set_token ——
    // 否则后续 get_play_url 会以匿名身份请求 /play 而返回 401（2026-11-17 无头运行实测发现）。
    let mut client = ApiClient::new(base.clone());

    println!("-- 服务信息 --");
    let info = client.discover().await.map_err(|e| e.to_string())?;
    println!("{}", info);

    println!("-- 扫码一键登录 --");
    println!("请用手机 App 扫描下方二维码完成绑定（等待 60 秒，深色终端需浅色字）:");
    let pair_id = auth::request_pair(&base).await.map_err(|e| e.to_string())?;
    println!("  pair_id = {}", pair_id);
    println!("{}", qr::ascii(&format!("hermitix://pair/{}", pair_id)));

    let token = loop {
        let (status, token) = auth::poll_pair(&base, &pair_id)
            .await
            .map_err(|e| e.to_string())?;
        match status.as_str() {
            "bound" => break token.unwrap_or_default(),
            "expired" => return Err("配对已过期，请重试".to_string()),
            _ => tokio::time::sleep(Duration::from_secs(2)).await,
        }
    };
    println!("登录成功，access_token = {}", token);
    client.set_token(token.clone());

    println!("-- 媒体列表 --");
    let items = library::fetch_library(&base, &token).await.map_err(|e| e.to_string())?;
    println!("共 {} 个媒体", items.len());
    for (i, it) in items.iter().take(10).enumerate() {
        println!("  {}. {} ({})", i + 1, it.title(), it.id);
    }
    if items.is_empty() {
        println!("（媒体库为空：先用 POST /api/media 登记对象存储中的视频）");
        return Ok(());
    }

    println!("-- 播放首个视频 --");
    let first = &items[0];
    let play = client.get_play_url(&first.id).await.map_err(|e| e.to_string())?;
    println!("直链: {}", play.url);
    println!("代理: {}", play.proxy_url);

    let mut player = Player::new();
    if let Err(e) = player.play_direct(&play.url) {
        eprintln!("启动 mpv 失败: {}（请确认已安装 mpv 播放器）", e);
        return Ok(());
    }
    println!("播放中……（退出 mpv 窗口或按 Ctrl+C 结束）");
    while player.is_running() {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    // 退出播放后上报续播位置（与 TV 端、Web 播放页行为对齐；同一 user+item 为 upsert）
    if let Some((pos, dur)) = player.position() {
        let pos = pos.round() as i64;
        let dst = if dur > 0.0 { Some(dur.round() as i64) } else { None };
        match client.record_playback(&first.id, pos, dst).await {
            Ok(()) => println!("已上报续播位置 {}s / 总时长 {:?}s", pos, dst),
            Err(e) => eprintln!("续播上报失败（不影响退出）: {}", e),
        }
    } else {
        println!("未取得播放进度（mpv 未输出状态行），跳过续播上报");
    }

    Ok(())
}