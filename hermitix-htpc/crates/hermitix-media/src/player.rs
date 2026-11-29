//! player（M3-b 执行侧）：mpv 外挂进程播放（02 选型表行 15 沿用既有资产）。
//!
//! 契约锚点：`POST /api/media/{id}/play` → presign/proxy_url（04 §4.1 MEDIA-26）；
//! **mpv 无法带 Bearer → proxy_url 拼 `?token=`**（AuthFlow.java:40-46）；
//! presign TTL 与过期重取握手属 §9-13 联调项【缺口】（本模块实现 needs_renew 检查
//! 与重调 play 的循环，热替换时序待联调）。
//! xtask B1 机校：**禁 libmpv import**——mpv 是外挂进程不经库（02 选型表行 15）。

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::task::JoinHandle;

use crate::client::{MediaClient, MediaError};

/// mpv 可执行环境变量（设计口径；兼容旧仓 HERMIT_MPV 拼写）。
pub const MPV_ENV_VAR: &str = "HERMITIX_MPV";
pub const MPV_ENV_VAR_LEGACY: &str = "HERMIT_MPV";
/// 优雅退出宽限：quit 命令后等 mpv 自行退出（音频设备正常释放=无爆音，05 §4.1），
/// 超时才 kill 兜底。
pub const MPV_QUIT_GRACE: Duration = Duration::from_millis(2000);

// ---------- mpv 可执行解析（候选链纯函数；旧仓口径平移） ----------

/// mpv 可执行名（平台差异：Windows 需 .exe 后缀）。
pub fn mpv_exe_names() -> Vec<String> {
    if cfg!(windows) {
        vec![
            "mpv.exe".to_string(),
            "mpv.com".to_string(),
            "mpv.bat".to_string(),
        ]
    } else {
        vec!["mpv".to_string()]
    }
}

/// 常见安装位置（旧仓 player.rs 候选链：winget/scoop 安装**不写 PATH**，
/// 只按 PATH 查找会误报「未安装」，2026-11-17 旧仓实测口径）。
/// 四个入参均取环境变量原始值（None=缺失即跳过该组）。
pub fn common_candidates(
    program_files: Option<&str>,
    program_files_x86: Option<&str>,
    local_appdata: Option<&str>,
    userprofile: Option<&str>,
) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(pf) = program_files.filter(|s| !s.is_empty()) {
        // winget: shinchiro.mpv
        v.push(PathBuf::from(pf).join("MPV Player").join("mpv.exe"));
        v.push(PathBuf::from(pf).join("mpv").join("mpv.exe"));
    }
    if let Some(pf86) = program_files_x86.filter(|s| !s.is_empty()) {
        v.push(PathBuf::from(pf86).join("mpv").join("mpv.exe"));
    }
    if let Some(local) = local_appdata.filter(|s| !s.is_empty()) {
        v.push(
            PathBuf::from(local)
                .join("Programs")
                .join("mpv")
                .join("mpv.exe"),
        );
        v.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("WinGet")
                .join("Links")
                .join("mpv.exe"),
        );
    }
    if let Some(home) = userprofile.filter(|s| !s.is_empty()) {
        v.push(
            PathBuf::from(home)
                .join("scoop")
                .join("apps")
                .join("mpv")
                .join("current")
                .join("mpv.exe"),
        );
    }
    v
}

/// PATH 分隔符（Windows `;`，其余 `:`；std::env::split_paths 的纯字符串等价）。
fn path_dirs(path_env: &str) -> Vec<PathBuf> {
    let sep = if cfg!(windows) { ';' } else { ':' };
    path_env
        .split(sep)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .collect()
}

/// PATH 顺序查找（按目录顺序逐个试 exe 名）。
pub fn find_in_path(
    path_env: Option<&str>,
    exe_names: &[String],
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let path_env = path_env?;
    for dir in path_dirs(path_env) {
        for name in exe_names {
            let candidate = dir.join(name);
            if exists(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// 候选链解析（纯函数）：env 覆盖 > 常见安装目录 > PATH；前者命中即返回。
/// env 覆盖不验存在（旧仓口径：显式指定即信任，交由 spawn 报错）。
pub fn resolve_mpv_chain(
    env_override: Option<&str>,
    common: &[PathBuf],
    path_env: Option<&str>,
    exe_names: &[String],
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(p) = env_override.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(p));
    }
    for c in common {
        if exists(c) {
            return Some(c.clone());
        }
    }
    find_in_path(path_env, exe_names, exists)
}

/// 生产解析：读真实环境变量装配候选链（无命中返回 None，由上层报「未安装」）。
pub fn resolve_mpv_path() -> Option<PathBuf> {
    let env_override = std::env::var_os(MPV_ENV_VAR)
        .or_else(|| std::env::var_os(MPV_ENV_VAR_LEGACY))
        .map(|v| v.to_string_lossy().into_owned());
    let pf = std::env::var_os("ProgramFiles").map(|v| v.to_string_lossy().into_owned());
    let pf86 = std::env::var_os("ProgramFiles(x86)").map(|v| v.to_string_lossy().into_owned());
    let local = std::env::var_os("LOCALAPPDATA").map(|v| v.to_string_lossy().into_owned());
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|v| v.to_string_lossy().into_owned());
    let path_env = std::env::var_os("PATH").map(|v| v.to_string_lossy().into_owned());
    resolve_mpv_chain(
        env_override.as_deref(),
        &common_candidates(
            pf.as_deref(),
            pf86.as_deref(),
            local.as_deref(),
            home.as_deref(),
        ),
        path_env.as_deref(),
        &mpv_exe_names(),
        |p| p.is_file(),
    )
}

// ---------- play 链路（04 §4.1 MEDIA-26） ----------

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
fn usable_token(token: &str) -> bool {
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

/// mpv 启动参数（Input conf 口径：旧仓 player.rs 未用 input-conf，本模块不臆造，
/// 键盘/OSD 走 mpv 默认绑定 + 05 §4.1 OSD 控件映射）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MpvLaunch {
    /// 续播起点秒（--start=；None=从头播）。
    pub start_secs: Option<f64>,
    /// 窗口标题（--force-media-title=；OSD 显示片名）。
    pub title: Option<String>,
    /// mpv profile 名（--profile=；None=不加载）。
    pub profile: Option<String>,
    /// 硬解模式（--hwdec=；None=default auto-safe）。
    pub hwdec: Option<String>,
    /// 强制窗口（--force-window；无视频轨/音频-only 源仍出窗口）。
    pub force_window: bool,
    /// 字幕轨索引（--sid=；None=默认自动）。
    pub subtitle_track: Option<i64>,
    /// 音轨索引（--aid=；None=默认自动）。
    pub audio_track: Option<i64>,
}

/// 装配 mpv 参数向量（URL 由调用方追加为末位参数）。
/// 旧仓同款：缓存/预读/硬解/网络重试四项 + 标题/续播；契约新增 force-window/
/// profile/sid/aid。
pub fn build_mpv_args(l: &MpvLaunch) -> Vec<String> {
    let mut a = Vec::new();
    if let Some(t) = &l.title {
        a.push(format!("--force-media-title={}", t));
    }
    if l.force_window {
        a.push("--force-window".to_string());
    }
    if let Some(p) = &l.profile {
        a.push(format!("--profile={}", p));
    }
    if let Some(s) = l.start_secs.filter(|s| *s > 0.0) {
        a.push(format!("--start={}", s));
    }
    if let Some(sid) = l.subtitle_track {
        a.push(format!("--sid={}", sid));
    }
    if let Some(aid) = l.audio_track {
        a.push(format!("--aid={}", aid));
    }
    a.push(format!(
        "--hwdec={}",
        l.hwdec.as_deref().unwrap_or("auto-safe")
    ));
    // 旧仓 player.rs 同款：预缓冲 + 硬解优先 + 网络重试。
    a.push("--cache-secs=10".to_string());
    a.push("--demuxer-max-bytes=50M".to_string());
    a.push("--demuxer-readahead-secs=3".to_string());
    a.push("--network-timeout=10".to_string());
    a.push("--stream-lavf-o=reconnect_streamed=1".to_string());
    a
}

// ---------- 续播解析（旧仓算法平移：stdout 进度行 → 秒） ----------

/// 解析 mpv 状态行：`AV: 00:00:09 / 00:00:10 (99%) A-V: 0.000 Cache: 0.0s`
/// → (位置秒, 总时长秒)；非 AV 行返回 None。
pub fn parse_av(line: &str) -> Option<(f64, f64)> {
    let rest = line.trim_start().strip_prefix("AV: ")?;
    let mut it = rest.split('/');
    let cur = parse_hms(it.next()?.trim())?;
    let tot_txt = it.next()?.split_whitespace().next()?;
    let tot = parse_hms(tot_txt)?;
    Some((cur, tot))
}

/// mm:ss / hh:mm:ss / 纯秒 → f64 秒。
pub fn parse_hms(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    match parts.len() {
        1 => parts[0].parse::<f64>().ok(),
        2 => Some(parts[0].parse::<f64>().ok()? * 60.0 + parts[1].parse::<f64>().ok()?),
        3 => Some(
            parts[0].parse::<f64>().ok()? * 3600.0
                + parts[1].parse::<f64>().ok()? * 60.0
                + parts[2].parse::<f64>().ok()?,
        ),
        _ => None,
    }
}

/// 解析 `PlayResponse.expires_at`（RFC3339）→ epoch 秒；缺失/解析失败 → None
/// （不过期判定保守为「不重取」，由上层联调补口径，§9-13【缺口】）。
pub fn parse_expires_at_epoch(rfc3339: Option<&str>) -> Option<i64> {
    rfc3339
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp())
}

// ---------- 外挂进程会话 ----------

/// mpv 外挂进程会话：stdout 进度行 → 续播位槽（旧仓同款，目标态 tokio 读任务）；
/// stderr 末 N 行环形缓冲仅作进程内诊断（**禁外发**：mpv 可能回显 URL，presign
/// 签名串禁入日志/上报链路）。
pub struct MpvSession {
    child: Child,
    stdin: Option<ChildStdin>,
    readers: Vec<JoinHandle<()>>,
    position: Arc<Mutex<Option<(f64, f64)>>>,
    stderr_tail: Arc<Mutex<Vec<String>>>,
    /// media_id + token + opts 供 renew 重调 play（§9-13 握手）。
    media_id: String,
    access_token: Option<String>,
    play_opts: PlayOptionsBody,
    play: PlayResponse,
}

const STDERR_TAIL_MAX: usize = 8;

impl MpvSession {
    async fn spawn(
        mpv_path: &Path,
        url: &str,
        args: &[String],
        media_id: String,
        access_token: Option<String>,
        play_opts: PlayOptionsBody,
        play: PlayResponse,
    ) -> Result<Self, std::io::Error> {
        let mut child = Command::new(mpv_path)
            .args(args)
            .arg(url)
            // stdin 管道：优雅退出走 quit 命令（无爆音）；stdout/stderr 接空，防占满阻塞 mpv。
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut readers = Vec::new();
        let position = Arc::new(Mutex::new(None));
        if let Some(out) = child.stdout.take() {
            let slot = Arc::clone(&position);
            readers.push(tokio::spawn(async move {
                let mut lines = BufReader::new(out).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Some(v) = parse_av(&line) {
                        if let Ok(mut g) = slot.lock() {
                            *g = Some(v);
                        }
                    }
                }
            }));
        }
        let stderr_tail: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        if let Some(err) = child.stderr.take() {
            let slot = Arc::clone(&stderr_tail);
            readers.push(tokio::spawn(async move {
                let mut lines = BufReader::new(err).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Ok(mut g) = slot.lock() {
                        if g.len() >= STDERR_TAIL_MAX {
                            g.remove(0);
                        }
                        g.push(line);
                    }
                }
            }));
        }
        // stdin 在装配结构体前取出（Child 移入结构体后不可再借）。
        let stdin = child.stdin.take();
        Ok(MpvSession {
            child,
            stdin,
            readers,
            position,
            stderr_tail,
            media_id,
            access_token,
            play_opts,
            play,
        })
    }

    /// 最近一次解析到的 (位置秒, 总时长秒)；mpv 未打印进度行 → None。
    pub fn position(&self) -> Option<(f64, f64)> {
        self.position
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .copied()
    }

    /// 进程是否仍在跑（已退出 → false；读任务收尾后 position 为最终位）。
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// stderr 末 N 行（诊断用；禁外发，presign 禁入日志）。
    pub fn stderr_tail(&self) -> Vec<String> {
        self.stderr_tail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn play(&self) -> &PlayResponse {
        &self.play
    }

    /// 本次播放选中的直链是否经服务端代理（proxy?token=）。
    ///
    /// 复述 spawn 前 `choose_play_url` 的决策结果而非独立判据：token 缺失/空白时
    /// 链接走 presign 直链，此处同步报 false（与 choose_play_url 共用 `usable_token`
    /// 判据，防读写两侧分叉——见该函数注释）。
    pub fn via_proxy(&self) -> bool {
        self.access_token.as_deref().is_some_and(usable_token)
    }

    pub fn expires_at_epoch(&self) -> Option<i64> {
        parse_expires_at_epoch(self.play.expires_at.as_deref())
    }

    /// presign 到期判定（net::download::needs_renew 口径：到期前 5 分钟即重取）。
    pub fn link_needs_renew(&self, now_epoch: i64) -> bool {
        crate::downloads::link_needs_renew(self.expires_at_epoch(), now_epoch)
    }

    /// 重取 play 直链（§9-13 握手：拿新 presign/proxy_url；是否热替换播放由上层
    /// 决定——mpv 重载会断流，热替换时序属联调项【缺口】）。
    pub async fn renew_link(&mut self, client: &MediaClient) -> Result<PlayUrl, MediaError> {
        self.play = request_play(client, &self.media_id, &self.play_opts).await?;
        Ok(choose_play_url(
            &self.play,
            self.access_token.as_deref(),
            client.base_url().as_str(),
        ))
    }

    /// 退出恢复无爆音（05 §4.1 FM-MED-18）：先向 stdin 写 `quit` 让 mpv 走正常
    /// 退出路径（音频设备优雅释放/淡出）→ 等 `MPV_QUIT_GRACE` → 未退才 kill 兜底
    /// → 回收读任务（stdout EOF 后自然结束，abort 兜底）。
    /// **禁止在 Drop 里静默 kill**：Drop 不能 await，必须显式调用本方法。
    pub async fn stop(&mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.write_all(b"quit\n").await;
            let _ = stdin.flush().await;
            drop(stdin); // EOF 亦是退出信号
        }
        match tokio::time::timeout(MPV_QUIT_GRACE, self.child.wait()).await {
            Ok(_) => {}
            Err(_) => {
                let _ = self.child.kill().await;
                let _ = self.child.wait().await; // 收尸防 zombie
            }
        }
        for r in self.readers.drain(..) {
            r.abort();
        }
    }
}

/// presign 到期重取看门狗（MEDIA-26/D-MEDIA-03 §9-13【缺口】联调项）：
/// 每 `interval` 检查 `needs_renew`（`now` 参数化可测），命中即重调 play 并把
/// 新直链交给 `on_renew`（热替换/重启策略由上层定）。循环不自退——上层 spawn
/// 后按 `is_running()` 或 abort 终止。
pub async fn watch_play_link<N, F>(
    session: &mut MpvSession,
    client: &MediaClient,
    interval: Duration,
    now: N,
    mut on_renew: F,
) -> Result<(), MediaError>
where
    N: Fn() -> i64,
    F: FnMut(&PlayUrl),
{
    loop {
        tokio::time::sleep(interval).await;
        if !session.link_needs_renew(now()) {
            continue;
        }
        let url = session.renew_link(client).await?;
        on_renew(&url);
    }
}

/// 完整播放链路（MED-26）：request_play → 选直链（proxy?token= 优行）→
/// resolve mpv 候选链 → MpvLaunch 装配 → spawn → 读任务接进度。
/// `mpv_path` 显式指定（测试/自定义优先）；None=走候选链解析。
pub async fn play_media(
    client: &MediaClient,
    media_id: &str,
    launch: &MpvLaunch,
    opts: &PlayOptionsBody,
    mpv_path: Option<&Path>,
    access_token: Option<String>,
) -> Result<MpvSession, MediaError> {
    let play = request_play(client, media_id, opts).await?;
    let selected = choose_play_url(&play, access_token.as_deref(), client.base_url().as_str());
    let path = match mpv_path {
        Some(p) => p.to_path_buf(),
        None => resolve_mpv_path().ok_or_else(|| MediaError::External {
            service: "mpv".into(),
            message: "未找到 mpv 可执行（HERMITIX_MPV / 常见安装目录 / PATH 均未命中）".into(),
        })?,
    };
    let args = build_mpv_args(launch);
    MpvSession::spawn(
        &path,
        &selected.url,
        &args,
        media_id.to_string(),
        access_token,
        opts.clone(),
        play,
    )
    .await
    .map_err(|e| MediaError::External {
        service: "mpv".into(),
        message: format!("启动 mpv 进程失败: {e}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_play() -> PlayResponse {
        PlayResponse {
            url: "https://s3.example.com/bucket/key?X-Amz-Signature=SECRET".into(),
            proxy_url: "/api/media/m1/stream".into(),
            expires_at: Some("2026-11-28T12:00:00Z".into()),
            transcode_available: true,
            transcode_profile: Some("universal-mp4".into()),
        }
    }

    // ---------- mpv 候选链 ----------

    /// 优先级：env 覆盖 > 常见安装目录 > PATH（旧仓口径平移）。
    #[test]
    fn resolve_chain_priority() {
        let common = vec![PathBuf::from("/opt/mpv/mpv"), PathBuf::from("/common/mpv")];
        // PATH 分隔符按平台分流（Windows=';'）；此处用 ';'（win32 CI 口径）。
        // 1) env 覆盖最高（连存在性都不验——显式指定即信任）。
        let got = resolve_mpv_chain(
            Some("/custom/mpv"),
            &common,
            Some("/usr/bin;/bin"),
            &["mpv".into()],
            |_| true,
        );
        assert_eq!(got, Some(PathBuf::from("/custom/mpv")));

        // 2) 常见安装目录命中优先于 PATH。
        let got = resolve_mpv_chain(None, &common, Some("/usr/bin;/bin"), &["mpv".into()], |p| {
            p == Path::new("/common/mpv") || p == Path::new("/bin/mpv")
        });
        assert_eq!(got, Some(PathBuf::from("/common/mpv")));

        // 3) 常见目录全不中 → PATH 首个命中。
        let got = resolve_mpv_chain(None, &common, Some("/usr/bin;/bin"), &["mpv".into()], |p| {
            p == Path::new("/bin/mpv")
        });
        assert_eq!(got, Some(PathBuf::from("/bin/mpv")));

        // 4) 全不中 → None（上层报「未安装」）。
        let got = resolve_mpv_chain(
            None,
            &common,
            Some("/usr/bin;/bin"),
            &["mpv".into()],
            |_| false,
        );
        assert_eq!(got, None);
    }

    /// env 覆盖的空白/空串回落下一级（防 HERMITIX_MPV="" 误判为已配置）。
    #[test]
    fn env_override_blank_falls_through() {
        let got = resolve_mpv_chain(Some("   "), &[], Some("/bin"), &["mpv".into()], |p| {
            p == Path::new("/bin/mpv")
        });
        assert_eq!(got, Some(PathBuf::from("/bin/mpv")));
    }

    /// PATH 顺序 + 多 exe 名顺序（Windows 三后缀按序）。
    #[test]
    fn find_in_path_order() {
        // 目录顺序优先：/a 缺失、/b 命中。
        let names = vec!["mpv.exe".to_string(), "mpv.com".to_string()];
        let got = find_in_path(Some(r"C:/a;C:/b"), &names, |p| {
            p == Path::new(r"C:/b/mpv.exe")
        });
        assert_eq!(got, Some(PathBuf::from(r"C:/b/mpv.exe")));
        // 同目录内 exe 名顺序：.exe 缺失 → .com 命中。
        let got = find_in_path(Some(r"C:/mpv"), &names, |p| {
            p == Path::new(r"C:/mpv/mpv.com")
        });
        assert_eq!(got, Some(PathBuf::from(r"C:/mpv/mpv.com")));
        assert_eq!(find_in_path(None, &names, |_| true), None);
        assert_eq!(find_in_path(Some(""), &names, |_| true), None);
    }

    /// 常见安装目录覆盖 winget/scoop 六探测点（旧仓实测口径）。
    #[test]
    fn common_candidates_windows_paths() {
        let cs = common_candidates(
            Some(r"C:/Program Files"),
            Some(r"C:/Program Files (x86)"),
            Some(r"C:/Users/u/AppData/Local"),
            Some(r"C:/Users/u"),
        );
        assert!(cs.contains(&PathBuf::from(r"C:/Program Files/MPV Player/mpv.exe")));
        assert!(cs.contains(&PathBuf::from(r"C:/Program Files/mpv/mpv.exe")));
        assert!(cs.contains(&PathBuf::from(r"C:/Program Files (x86)/mpv/mpv.exe")));
        assert!(cs.contains(&PathBuf::from(
            r"C:/Users/u/AppData/Local/Microsoft/WinGet/Links/mpv.exe"
        )));
        assert!(cs.contains(&PathBuf::from(r"C:/Users/u/scoop/apps/mpv/current/mpv.exe")));
        assert!(cs.len() >= 6);
    }

    // ---------- token 拼装与直链选择 ----------

    /// `?token=` / `&token=` 二分支（proxy_url 可能已带 profile 查询）。
    #[test]
    fn append_query_token_branches() {
        assert_eq!(
            append_query_token("/api/media/m1/stream", "abc"),
            "/api/media/m1/stream?token=abc"
        );
        assert_eq!(
            append_query_token("/api/media/m1/stream?profile=hls", "abc"),
            "/api/media/m1/stream?profile=hls&token=abc"
        );
    }

    /// proxy_url 相对路径拼 base_url + token 优行；无 token 回落 presign；presign 禁拼 token。
    #[test]
    fn choose_play_url_policy() {
        let play = sample_play();
        let picked = choose_play_url(&play, Some("tok-123"), "http://127.0.0.1:47850/");
        assert!(picked.via_proxy);
        // 服务端 proxy_url 是相对路径（MediaEndpoints.java:390），必须拼 base_url。
        assert_eq!(
            picked.url,
            "http://127.0.0.1:47850/api/media/m1/stream?token=tok-123"
        );

        // HLS 转码场景：proxy_url 已带 ?profile= → token 走 & 分支。
        let hls = PlayResponse {
            proxy_url: "/api/media/m1/stream?profile=universal-mp4".into(),
            ..sample_play()
        };
        assert_eq!(
            choose_play_url(&hls, Some("tok-123"), "http://h:47850").url,
            "http://h:47850/api/media/m1/stream?profile=universal-mp4&token=tok-123"
        );

        // 空/空白 token 视同无 → presign 直链（禁拼 token）。
        let picked = choose_play_url(&play, Some("  "), "http://h:47850");
        assert!(!picked.via_proxy);
        assert_eq!(picked.url, play.url);

        let picked = choose_play_url(&play, None, "http://h:47850");
        assert!(!picked.via_proxy);
        assert_eq!(picked.url, play.url);
        assert!(!picked.url.contains("token="));
        assert!(picked.url.contains("X-Amz-Signature=SECRET"));
    }

    /// via_proxy 判据与 choose_play_url 汇合（D17 回归）：None/空白 token 两侧同报
    /// 「不经代理」（回落 presign 直链），非空 token 两侧同报 true——读写同判据。
    /// MpvSession 无法单测构造（私有字段 + spawn 真实进程），判据函数化后其调用点
    /// 由本测试经纯函数层覆盖（组装函数自守范式）。
    #[test]
    fn via_proxy_predicate_joins_choose_play_url() {
        let play = sample_play();
        for token in [None, Some(""), Some("   "), Some("\t\n")] {
            let picked = choose_play_url(&play, token, "http://h:47850");
            assert_eq!(
                picked.via_proxy,
                token.is_some_and(usable_token),
                "token={token:?}：choose_play_url 与 usable_token 判据必须一致"
            );
            if !picked.via_proxy {
                assert_eq!(picked.url, play.url, "不经代理=presign 直链");
                assert!(!picked.url.contains("token="), "不经代理时禁拼 token");
            }
        }
        let picked = choose_play_url(&play, Some("tok-123"), "http://h:47850");
        assert!(picked.via_proxy && picked.url.contains("token=tok-123"));
    }

    /// proxy_url 归一：相对路径拼 base；绝对地址原样。
    #[test]
    fn resolve_proxy_url_join() {
        assert_eq!(
            resolve_proxy_url("http://h:47850/", "/api/media/m1/stream"),
            "http://h:47850/api/media/m1/stream"
        );
        assert_eq!(
            resolve_proxy_url("http://h:47850", "api/media/m1/stream"),
            "http://h:47850/api/media/m1/stream"
        );
        assert_eq!(
            resolve_proxy_url("http://h:47850", "https://other/x?token=y"),
            "https://other/x?token=y"
        );
    }

    // ---------- mpv 参数装配 ----------

    /// 全要素装配矩阵（续播/音轨/字幕/标题/profile/force-window + 旧仓固定项）。
    #[test]
    fn mpv_args_matrix() {
        let args = build_mpv_args(&MpvLaunch {
            start_secs: Some(95.0),
            title: Some("片名".into()),
            profile: Some("fast".into()),
            hwdec: Some("no".into()),
            force_window: true,
            subtitle_track: Some(2),
            audio_track: Some(1),
        });
        assert!(args.contains(&"--force-media-title=片名".to_string()));
        assert!(args.contains(&"--force-window".to_string()));
        assert!(args.contains(&"--profile=fast".to_string()));
        assert!(args.contains(&"--start=95".to_string()));
        assert!(args.contains(&"--sid=2".to_string()));
        assert!(args.contains(&"--aid=1".to_string()));
        assert!(args.contains(&"--hwdec=no".to_string()));
        // 旧仓 player.rs 同款固定项。
        assert!(args.contains(&"--cache-secs=10".to_string()));
        assert!(args.contains(&"--demuxer-max-bytes=50M".to_string()));
        assert!(args.contains(&"--demuxer-readahead-secs=3".to_string()));
        assert!(args.contains(&"--network-timeout=10".to_string()));
        assert!(args.contains(&"--stream-lavf-o=reconnect_streamed=1".to_string()));
        // 无续播/无音轨时不出现对应参数（None=不显式指定）。
        assert!(
            !args.iter().any(|a| a.starts_with("--http-header-fields")),
            "proxy token 走 URL query，禁 Authorization 头残留"
        );
    }

    /// 默认装配：hwdec 缺省 auto-safe；start 缺省/<=0 不出现（从头播）。
    #[test]
    fn mpv_args_defaults() {
        let args = build_mpv_args(&MpvLaunch::default());
        assert!(args.contains(&"--hwdec=auto-safe".to_string()));
        assert!(!args.iter().any(|a| a.starts_with("--start=")));
        assert!(!args.iter().any(|a| a.starts_with("--force-window")));
        assert!(!args.iter().any(|a| a.starts_with("--profile=")));
        // start=0 属于「从头播」，不产生参数（过滤 >0）。
        let args0 = build_mpv_args(&MpvLaunch {
            start_secs: Some(0.0),
            ..Default::default()
        });
        assert!(!args0.iter().any(|a| a.starts_with("--start=")));
    }

    // ---------- 续播解析（旧仓算法平移） ----------

    /// mpv stdout 进度行样例（AV: hh:mm:ss / mm:ss）。
    #[test]
    fn parse_av_samples() {
        assert_eq!(
            parse_av("AV: 00:00:09 / 00:00:10 (99%) A-V: 0.000 Cache: 0.0s"),
            Some((9.0, 10.0))
        );
        assert_eq!(parse_av("AV: 01:30 / 05:00 (30%)"), Some((90.0, 300.0)));
        assert_eq!(parse_av("AV: 00:00 / 00:00 (0%)"), Some((0.0, 0.0)));
        // 非 AV 行/坏行 → None（不炸）。
        assert_eq!(parse_av("Playing: x.mkv"), None);
        assert_eq!(parse_av("AV: garbage"), None);
        assert_eq!(parse_hms("90"), Some(90.0));
        assert_eq!(parse_hms("01:02:03"), Some(3723.0));
        assert_eq!(parse_hms("bad"), None);
    }

    // ---------- presign 到期判定（§9-13 联调项：判定层先落地） ----------

    /// expires_at 解析 + needs_renew 边界组合（到期前 5 分钟重取；无/坏值不重取）。
    #[test]
    fn expires_at_renew_boundaries() {
        assert_eq!(
            parse_expires_at_epoch(Some("2026-11-28T12:00:00Z")),
            Some(
                chrono::DateTime::parse_from_rfc3339("2026-11-28T12:00:00Z")
                    .unwrap()
                    .timestamp()
            )
        );
        assert_eq!(parse_expires_at_epoch(None), None);
        assert_eq!(parse_expires_at_epoch(Some("not-a-time")), None);

        let base = parse_expires_at_epoch(Some("2026-11-28T12:00:00Z")).unwrap();
        // 到期前 6 分钟：不重取；前 4 分钟：重取；已过期：重取。
        assert!(!crate::downloads::link_needs_renew(Some(base), base - 360));
        assert!(crate::downloads::link_needs_renew(Some(base), base - 240));
        assert!(crate::downloads::link_needs_renew(Some(base), base + 1));
        // 无 expires_at（None）：不触发重取。
        assert!(!crate::downloads::link_needs_renew(None, base));
    }

    /// MpvLaunch 默认值：全 None + 无 force_window（从头播 + 默认绑定）。
    #[test]
    fn mpv_launch_default() {
        let l = MpvLaunch::default();
        assert_eq!(
            l,
            MpvLaunch {
                start_secs: None,
                title: None,
                profile: None,
                hwdec: None,
                force_window: false,
                subtitle_track: None,
                audio_track: None,
            }
        );
    }
}
