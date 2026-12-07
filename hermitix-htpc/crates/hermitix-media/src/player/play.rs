// media player play url (rule-22 split)
#[allow(unused_imports)]
use crate::client::{MediaClient, MediaError};
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::process::Stdio;
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};
#[allow(unused_imports)]
use std::time::Duration;
#[allow(unused_imports)]
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
#[allow(unused_imports)]
use tokio::process::{Child, ChildStdin, Command};
#[allow(unused_imports)]
use tokio::task::JoinHandle;

/// `POST /api/media/{id}/play` 回包（Raw 平铺 snake_case）。
#[derive(Debug, Clone, Deserialize)]
pub struct PlayResponse {
    /// presign 直链（签名自带鉴权；**禁拼 token、禁入日志**）。
    pub url: String,
    /// 服务端 Range 代理（含 HLS 转码产物改写；mpv 拼 `?token=` 走）。
    pub proxy_url: String,
    /// RFC3339；presign TTL 实测口径属 §9-13 联调项【缺口】。
    #[serde(default)]
    pub expires_at: Option<String>,
    /// 存在 DONE 转码任务（HLS 产物）时为 true，proxy_url 指向 `?profile=` 流。
    #[serde(default)]
    pub transcode_available: bool,
    #[serde(default)]
    pub transcode_profile: Option<String>,
}

/// 播放请求体（`{quality?,subtitle?,audio?}`；缺省字段不发送）。
#[derive(Debug, Clone, Serialize, Default)]
pub struct PlayOptionsBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<u32>,
}

/// 请求播放直链（404=媒体不存在）。
pub async fn request_play(
    client: &MediaClient,
    media_id: &str,
    opts: &PlayOptionsBody,
) -> Result<PlayResponse, MediaError> {
    client
        .post_json(
            &format!("/api/media/{media_id}/play"),
            opts,
            hermitix_net::Queue::Interactive,
        )
        .await
}

/// query token 拼装（`?token=` / `&token=` 二分支，纯函数）。
pub fn append_query_token(url: &str, token: &str) -> String {
    if url.contains('?') {
        format!("{url}&token={token}")
    } else {
        format!("{url}?token={token}")
    }
}

/// 选中直链 + 是否经代理标记。
#[derive(Debug, Clone, PartialEq)]
pub struct PlayUrl {
    pub url: String,
    pub via_proxy: bool,
}

/// proxy_url 归一（服务端回的是**相对路径** `/api/media/{id}/stream`，MediaEndpoints.java:390；
/// 旧仓 gui.rs:2340 同款 `format!("{}{}", server, proxy_url)`——mpv 无法解析相对 URL，
/// 必须拼 base_url；已是 http(s) 绝对地址时原样返回）。
pub fn resolve_proxy_url(base_url: &str, proxy_url: &str) -> String {
    if proxy_url.starts_with("http://") || proxy_url.starts_with("https://") {
        return proxy_url.to_string();
    }
    format!(
        "{}/{}",
        base_url.trim_end_matches('/'),
        proxy_url.trim_start_matches('/')
    )
}

/// token 可用性判据（choose_play_url 与 `MpvSession::via_proxy` 共用的唯一纯函数）：
/// None / 空白（含纯空白字符）均视同「无 token」→ 直链回落 presign 签名链、
/// via_proxy 报 false。读写两侧共用本判据，防「链接实际走了 presign 而 via_proxy
/// 报 true」的语义分叉（判据函数化自守，勿在两处各写一遍 trim 判据）。
pub fn usable_token(token: &str) -> bool {
    !token.trim().is_empty()
}

/// 直链选择（04 §4.1 MEDIA-26）：**proxy_url 拼 `?token=` 优行**——服务端代理承担
/// Range/HLS 转码（transcode_available 场景必须走代理），而 mpv 无法带 Bearer 头；
/// 无 access token（缺失或空白）时回落 presign 签名直链（签名自带鉴权，禁拼 token）。
pub fn choose_play_url(play: &PlayResponse, access_token: Option<&str>, base_url: &str) -> PlayUrl {
    if let Some(t) = access_token.filter(|t| usable_token(t)) {
        return PlayUrl {
            url: append_query_token(&resolve_proxy_url(base_url, &play.proxy_url), t.trim()),
            via_proxy: true,
        };
    }
    PlayUrl {
        url: play.url.clone(),
        via_proxy: false,
    }
}

// ---------- mpv 参数装配（纯函数；旧仓口径 + 契约新增项） ----------
