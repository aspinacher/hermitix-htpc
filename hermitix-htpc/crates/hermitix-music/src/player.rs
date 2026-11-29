//! music.player：播放器业务模块（MUS-15/16 + MED-18 插桩，M6-c 派工，stub 预置）。
//!
//! 范围（派工单口径，源=契约盘点.md + 01 卷 §4.4/SC-09 + 05 卷 §4.1 音频裁决族）：
//! - 流播：GET /api/music/track/{id}/stream 回 **presign JSON** {trackId,url,expiresInSeconds}
//!   ——非 206 二进制，Range 由客户端对 S3 直链自理；字节拉取经 net::download::DownloadEngine
//!   （B1 全域唯一下载实现，media downloads 同款）；曲目不存在 404；
//! - 时长兜底：T-MUS-08 扫描不写入 duration_seconds→本地解析兜底（格式探测，禁臆造端点）；
//! - 歌词 MUS-15（Must）：LRC 双轨兜底（embedded 内嵌标签 / sidecar 同目录 .lrc，lyrics_cache
//!   表 source CHECK 闭集、offset_ms 校准）；CaptionSync 模式复用（复用 VIS-16 模式≠crate 依赖）；
//!   无歌词资源不遮挡界面（FM-MUS-15 同步误差 ≤300ms 口径）；
//! - MUS-16 输出设备切换（Should 设备切换 / Won't WASAPI 独占；位完美口径=Q3 已终签裁剪、
//!   仅 AudioExclusiveGuard 插桩点）；切设备 ≤3s 同进度续播（SC-09）；
//! - MED-18 音频互斥正解=05 §4.1「影院 vs 音乐，force_acquire 后到者胜、降级共享+通知、
//!   退出恢复无爆音」——跨域 Guard 交互归 app/guard 层，本模块仅插桩点；
//! - BackgroundAudioSession 收敛 app 层（F12 裁决，本模块不持会话）。
//!
//! 范本：hermitix-media src/player.rs+downloads.rs+guard.rs（M3-b）、hermitix-vision src/viewer.rs（M4-c）。
//!
//! 边界纪律：**B1 禁 libmpv/禁自建 HTTP 下载**——本模块不含任何音频输出实现与字节引擎，
//! 只提供：presign 直链取换/过期决策、离线缓存任务装配（交 net 引擎）、时长探测端口
//! （trait 抽象，app 层注入真解码器）、LRC 歌词解析/同步引擎、设备切换端口与
//! AudioExclusiveGuard 插桩状态机（跨域裁决归 app/guard 层）。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use hermitix_net::download::{self, DownloadPriority, DownloadTask};
use hermitix_net::Queue;
use serde::Deserialize;
use sqlx::SqlitePool;

use crate::client::{MusicClient, MusicError};
use crate::db::local::{self, LyricsRow};
use crate::library::validate_id;

// ====== stream：presign JSON 直链（非 206 二进制；Range 客户端自理） ======

/// 服务端 presign TTL 缺省口径（T-MUS-09：MusicConfig 默认 900s；回包缺省时兜底）。
pub const PRESIGN_TTL_FALLBACK_SECS: i64 = 900;

/// stream 回包（盘点 §3：`{trackId,url,expiresInSeconds}`  camelCase 平铺）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamDto {
    pub track_id: String,
    pub url: String,
    #[serde(default = "default_ttl")]
    pub expires_in_seconds: i64,
}

fn default_ttl() -> i64 {
    PRESIGN_TTL_FALLBACK_SECS
}

/// 播放直链（presign 解析后的域层形态；expires_at_epoch 由取链时刻推算，
/// 供 net::download::needs_renew 域层同款过期判定使用）。
#[derive(Debug, Clone, PartialEq)]
pub struct StreamLink {
    pub track_id: String,
    /// S3 presign 直链（**禁入日志**：带签名查询参数）。
    pub url: String,
    pub expires_in_seconds: i64,
    pub expires_at_epoch: i64,
}

/// 当前 Unix epoch 秒（时钟异常兜底 0=当作 1970，过期判定从严）。
pub fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 取流播直链（GET /api/music/track/{id}/stream；空白 id 本地前置 400 收敛；
/// 曲目不存在 → MusicError::NotFound 由 client 映射，本层透传）。
pub async fn stream_link(client: &MusicClient, track_id: &str) -> Result<StreamLink, MusicError> {
    let track_id = validate_id(track_id, "曲目")?;
    let dto: StreamDto = client
        .get(
            &format!("/api/music/track/{track_id}/stream"),
            Queue::Interactive,
        )
        .await?;
    Ok(StreamLink {
        track_id: dto.track_id,
        url: dto.url,
        expires_in_seconds: dto.expires_in_seconds,
        // expiresInSeconds 是服务端回包值、值域不受信：i64::MIN/MAX 时加法溢出
        // （debug 构建 panic）→ 饱和运算收口（过期判定由 needs_renew 从严处理）。
        expires_at_epoch: now_epoch().saturating_add(dto.expires_in_seconds),
    })
}

/// 直链过期翻转判定（net::download::needs_renew 域层透出：到期前 5 分钟预刷即 true）。
pub fn link_needs_renew(link: &StreamLink, now_epoch_secs: i64) -> bool {
    download::needs_renew(link.expires_at_epoch, now_epoch_secs)
}

/// 到期重取决策（播放中热替换由调用方执行；本模块只出判定，media downloads 同款）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenewDecision {
    Keep,
    Refetch,
}

pub fn renew_decision(link: &StreamLink, now_epoch_secs: i64) -> RenewDecision {
    if link_needs_renew(link, now_epoch_secs) {
        RenewDecision::Refetch
    } else {
        RenewDecision::Keep
    }
}

// ====== 离线缓存任务装配（字节只经 net::download::DownloadEngine，B1） ======

/// 离线缓存任务装配（music cache/downloads 落盘路径由调用方给定；优先级 Background
/// =预取不抢播放交互；total 缺省由引擎从响应头推断；sha256 域层不预置——音乐镜像
/// 无服务端哈希字段，完整性强依赖引擎 .part 续传 + quick_check）。
pub fn offline_cache_task(link: &StreamLink, dest_path: impl Into<PathBuf>) -> DownloadTask {
    DownloadTask::new(link.url.clone(), dest_path, DownloadPriority::Background)
}

// ====== 时长兜底（T-MUS-08：扫描不写入 duration_seconds → 本地探测） ======

/// 时长探测端口（trait 抽象；app 层注入真解码器——B1 禁 libmpv，本 crate 不持输出栈）。
/// 入参=本地音频文件路径（离线缓存/本地库）；返回秒（None=探测失败/文件不可读）。
pub trait DurationProbe: Send + Sync {
    fn probe_duration_seconds(&self, path: &Path) -> Option<f64>;
}

/// 默认插桩探测器：恒 None（W4+ 真解码器落地前，时长展示走 "--:--" 不阻断播放）。
pub struct NoopProbe;

impl DurationProbe for NoopProbe {
    fn probe_duration_seconds(&self, _path: &Path) -> Option<f64> {
        None
    }
}

/// 时长消解（镜像列优先——服务端若补偿写入；否则本地探测兜底）。
pub fn resolve_duration(row_seconds: Option<i64>, probed: Option<f64>) -> Option<f64> {
    row_seconds.map(|s| s as f64).or(probed)
}

/// 秒 → "m:ss" 展示（分钟不封顶；None → "--:--" 占位，FM-MUS-15 同族不遮挡纪律）。
pub fn format_duration(seconds: Option<f64>) -> String {
    match seconds {
        Some(s) if s.is_finite() && s >= 0.0 => {
            let total = s.round() as i64;
            format!("{}:{:02}", total / 60, total % 60)
        }
        _ => String::from("--:--"),
    }
}

// ====== 歌词 MUS-15：LRC 双轨兜底（embedded 内嵌 / sidecar 同目录 .lrc） ======

/// lyrics_cache.source CHECK 闭集两值（越界由 DB CHECK 拒收；本地先行同款校验）。
pub const LYRICS_SOURCE_EMBEDDED: &str = "embedded";
pub const LYRICS_SOURCE_SIDECAR: &str = "sidecar";

/// source 本地闭集校验（与 DB CHECK 同口径；非法源不进缓存、不上抛）。
pub fn is_valid_lyrics_source(source: &str) -> bool {
    source == LYRICS_SOURCE_EMBEDDED || source == LYRICS_SOURCE_SIDECAR
}

/// LRC 时间行（time_ms=行起始毫秒；text 原样，禁解析语义）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LrcLine {
    pub time_ms: i64,
    pub text: String,
}

/// 解析单时间标签 `[mm:ss.xx]` / `[mm:ss]` / `[mm:ss.xxx]` → 毫秒。
/// 元数据标签（`[ti:]`/`[ar:]`/`[al:]`/`[by:]` 等含冒号内容）与非时间标签返 None。
pub fn parse_lrc_timestamp(tag: &str) -> Option<i64> {
    let inner = tag.strip_prefix('[')?.strip_suffix(']')?;
    if inner.contains(':') {
        // 形如 mm:ss(.xxx)；含字母/负号等一律拒。
        let (mm, rest) = inner.split_once(':')?;
        if mm.is_empty() || !mm.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (ss, frac) = match rest.split_once('.') {
            Some((s, f)) => (s, Some(f)),
            None => (rest, None),
        };
        if ss.is_empty() || !ss.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if ss.len() > 2 {
            return None; // 秒段超过两位非法（防 "1:234" 误吞）
        }
        let minutes: i64 = mm.parse().ok()?;
        let seconds: i64 = ss.parse().ok()?;
        if seconds >= 60 {
            return None;
        }
        let millis = match frac {
            Some(f) => {
                if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                // 截断/补足到三位：".5"→500，".50"→500，".567"→567，".5678"→567。
                let mut ms = String::from(f);
                ms.truncate(3);
                while ms.len() < 3 {
                    ms.push('0');
                }
                ms.parse::<i64>().ok()?
            }
            None => 0,
        };
        // minutes 穿透 parse() 后可达 i64::MAX 量级（18 位数字串）——*60/+seconds/*1000/+millis
        // 链在 debug 构建整型溢出 panic。checked 链：任一折算溢出的时间戳按非法行
        // 静默跳过（与「非法/空行跳过、解析失败不抛错」语义一致）。
        minutes
            .checked_mul(60)
            .and_then(|m| m.checked_add(seconds))
            .and_then(|s| s.checked_mul(1000))
            .and_then(|ms| ms.checked_add(millis))
    } else {
        None // 元数据标签（ti/ar/al/by/offset/re...）→ 非时间行
    }
}

/// 解析 LRC 全文 → 时间行表（支持一行多时间标签共享文本；乱序行按 time_ms 稳定排序；
/// 非法/空行静默跳过；解析失败不抛错=不阻断播放）。
pub fn parse_lrc(text: &str) -> Vec<LrcLine> {
    let mut out: Vec<LrcLine> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        // 收集行首连续时间标签；其后为歌词文本。
        let mut tags: Vec<i64> = Vec::new();
        let mut rest = line;
        while let Some(inner) = rest.strip_prefix('[') {
            match inner.find(']') {
                Some(end) => {
                    let (tag, tail) = inner.split_at(end);
                    if let Some(ms) = parse_lrc_timestamp(&format!("[{tag}]")) {
                        tags.push(ms);
                    }
                    rest = tail.trim_start_matches(']');
                }
                None => break,
            }
        }
        let text_part = rest.trim();
        if tags.is_empty() || text_part.is_empty() {
            continue;
        }
        for ms in tags {
            out.push(LrcLine {
                time_ms: ms,
                text: text_part.to_string(),
            });
        }
    }
    out.sort_by_key(|l| l.time_ms);
    out
}

/// 当前应激活歌词索引（position_ms - offset_ms 校准后取最后一个已到点行；
/// 首行未到/空表 → None=不遮挡界面，FM-MUS-15 纪律）。
pub fn active_lrc_index(lines: &[LrcLine], position_ms: i64, offset_ms: i64) -> Option<usize> {
    // offset_ms 来自本地歌词缓存行（用户 .lrc 派生或调用方注入）——i64::MIN 时
    // 普通减法下溢 panic → 饱和运算收口（超大 offset 使生效位置沉底，语义
    // 等价「歌词永远未到点/恒激活末行」，由调用方 UI 决定呈现）。
    let effective = position_ms.saturating_sub(offset_ms);
    lines.iter().rposition(|l| l.time_ms <= effective)
}

/// 同步取当前行（None=无歌词或首行未到；UI 据此不渲染歌词区，不遮挡）。
pub fn sync_line(lines: &[LrcLine], position_ms: i64, offset_ms: i64) -> Option<&LrcLine> {
    active_lrc_index(lines, position_ms, offset_ms).map(|i| &lines[i])
}

/// sidecar 歌词路径推导（同目录同名 .lrc：无扩展名则追加；纯函数可单测）。
pub fn sidecar_lrc_path(audio_path: &str) -> String {
    match Path::new(audio_path).extension() {
        Some(ext) if !ext.is_empty() => {
            let stem_len = audio_path.len() - ext.len() - 1;
            format!("{}.lrc", &audio_path[..stem_len])
        }
        _ => format!("{audio_path}.lrc"),
    }
}

/// 歌词兜底缓存写入（source 本地先行闭集校验；非法源 → Validation 不落库）。
pub async fn cache_lyrics(
    pool: &SqlitePool,
    track_id: &str,
    source: &str,
    lrc_text: Option<&str>,
    offset_ms: Option<i64>,
) -> Result<u64, MusicError> {
    if !is_valid_lyrics_source(source) {
        return Err(MusicError::Validation(format!(
            "歌词来源 {source} 不在闭集（embedded/sidecar）"
        )));
    }
    local::upsert_lyrics(pool, track_id, source, lrc_text, offset_ms)
        .await
        .map_err(|e| MusicError::Internal(format!("music db: {e}")))
}

/// 读歌词兜底缓存（不存在返 None=无内嵌/同目录歌词，UI 不遮挡）。
pub async fn load_lyrics_cached(
    pool: &SqlitePool,
    track_id: &str,
) -> Result<Option<LyricsRow>, MusicError> {
    local::load_lyrics(pool, track_id)
        .await
        .map_err(|e| MusicError::Internal(format!("music db: {e}")))
}

// ====== MUS-16 设备切换端口 + MED-18 AudioExclusiveGuard 插桩 ======

/// 输出设备描述（枚举/切换由 app 层后端填充；本模块只承载数据形态）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// 音频输出端口（trait 抽象；**B1 禁 libmpv**——真实现归 app 层后端，
/// 本 crate 不引入任何音频输出依赖）。切设备 ≤3s 同进度续播=SC-09 对实现方的约束。
pub trait AudioOutput: Send {
    /// 当前可选输出设备（默认设备置 is_default）。
    fn output_devices(&self) -> Vec<AudioDevice>;
    /// 切换输出设备（未知 id → Validation；实现方保证同进度续播 SC-09）。
    fn select_output_device(&mut self, device_id: &str) -> Result<(), MusicError>;
}

/// 切换输出设备（空白 id 本地前置收敛；未知 id 由端口实现判 Validation）。
pub fn switch_output(output: &mut dyn AudioOutput, device_id: &str) -> Result<(), MusicError> {
    let device_id = validate_id(device_id, "输出设备")?;
    output.select_output_device(&device_id)
}

/// MED-18 插桩互斥态（真实裁决归 app/guard 层；本模块只登记态与通知出口）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GuardMode {
    /// 共享态（影院/其他域也在播时的降级续播态；AudioExclusiveGuard 初态）。
    #[default]
    Shared,
    /// 互斥态（本域独占音频输出）。
    Exclusive,
}

/// 互斥请求结果（插桩语义：本模块不是真 Guard，只表达意图登记后的态迁移）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardDecision {
    /// 取得互斥（后到者胜：跨域抢占交互归 app/guard 层执行）。
    Granted,
    /// 降级共享续播（不抢、不静音、通知用户；05 §4.1 MED-18 正解第三条）。
    DegradedShared { reason: String },
}

/// Guard 通知汇（app/guard 层注入；退化/恢复都必须通知用户，禁静默）。
pub trait GuardSink: Send + Sync {
    fn on_degraded(&self, reason: &str);
    fn on_restored(&self);
}

/// AudioExclusiveGuard 插桩（**F12/05 §4.1：BackgroundAudioSession 收敛 app 层，
/// 本模块不持会话、不做跨域裁决**）：状态机 + 通知出口，供 app/guard 层回调驱动。
#[derive(Default)]
pub struct AudioExclusiveGuard {
    mode: GuardMode,
    sink: Option<Arc<dyn GuardSink>>,
}

impl AudioExclusiveGuard {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_sink(sink: Arc<dyn GuardSink>) -> Self {
        Self {
            mode: GuardMode::Shared,
            sink: Some(sink),
        }
    }

    pub fn mode(&self) -> GuardMode {
        self.mode
    }

    /// 请求互斥（意图登记；后到者胜语义的跨域执行归 app/guard 层）。
    pub fn request_exclusive(&mut self) -> GuardDecision {
        self.mode = GuardMode::Exclusive;
        GuardDecision::Granted
    }

    /// 被跨域抢占 → 降级共享续播 + 通知（MED-18：降级共享+通知）。
    pub fn notify_degraded(&mut self, reason: &str) {
        self.mode = GuardMode::Shared;
        if let Some(sink) = &self.sink {
            sink.on_degraded(reason);
        }
    }

    /// 他域退出 → 恢复互斥 + 通知（MED-18：退出恢复无爆音由实现方保证）。
    pub fn notify_restored(&mut self) {
        self.mode = GuardMode::Exclusive;
        if let Some(sink) = &self.sink {
            sink.on_restored();
        }
    }

    /// 主动退出 → 回共享态（不通知：本域主动让出非降级事件）。
    pub fn release(&mut self) {
        self.mode = GuardMode::Shared;
    }
}

impl std::fmt::Debug for AudioExclusiveGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioExclusiveGuard")
            .field("mode", &self.mode)
            .field("sink", &self.sink.is_some())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;
    use hermitix_net::UserInfo;
    use std::sync::Mutex;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    async fn logged_client(server: &mockito::Server) -> MusicClient {
        let client = MusicClient::connect(server.url().as_str())
            .await
            .expect("client");
        client
            .tokens()
            .apply(
                String::from("at-test"),
                Some(String::from("rt-test")),
                3600,
                Some(UserInfo {
                    user_id: String::from("u1"),
                    username: String::from("tester"),
                    ..Default::default()
                }),
            )
            .await;
        client
    }

    fn envelope(data: serde_json::Value) -> String {
        serde_json::json!({"code":"ok","message":"","traceId":"t-music","data":data}).to_string()
    }

    // ====== LRC 解析族 ======

    #[test]
    fn parse_lrc_timestamp_accepts_mm_ss_forms() {
        assert_eq!(parse_lrc_timestamp("[00:01.50]"), Some(1500));
        assert_eq!(parse_lrc_timestamp("[01:02]"), Some(62000));
        assert_eq!(parse_lrc_timestamp("[01:02.5]"), Some(62500));
        assert_eq!(parse_lrc_timestamp("[01:02.5678]"), Some(62567));
        // 元数据/非法标签一律 None。
        assert_eq!(parse_lrc_timestamp("[ti:夜行]"), None);
        assert_eq!(parse_lrc_timestamp("[offset:500]"), None);
        assert_eq!(parse_lrc_timestamp("[1:99]"), None);
        assert_eq!(parse_lrc_timestamp("[a:b]"), None);
        assert_eq!(parse_lrc_timestamp("00:01"), None); // 缺括号
    }

    #[test]
    fn parse_lrc_multi_tags_sorted_and_invalid_skipped() {
        let text = "[ti:歌名]\n[00:12.00][00:36.00]副歌\n[00:01.00]主歌\n\n坏行无标签\n[xx]";
        let lines = parse_lrc(text);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].time_ms, 1000);
        assert_eq!(lines[0].text, "主歌");
        assert_eq!(lines[1].time_ms, 12000);
        assert_eq!(lines[2].time_ms, 36000);
        assert_eq!(lines[1].text, "副歌");
        assert_eq!(lines[2].text, "副歌", "一行多标签共享文本");
    }

    #[test]
    fn active_lrc_applies_offset_and_never_past_first_line() {
        let lines = parse_lrc("[00:10.00]A\n[00:20.00]B\n[00:30.00]C");
        // 首行未到 → None（不遮挡）。
        assert_eq!(active_lrc_index(&lines, 5000, 0), None);
        assert_eq!(active_lrc_index(&lines, 10000, 0), Some(0));
        assert_eq!(active_lrc_index(&lines, 25000, 0), Some(1));
        // offset +5000（歌词整体晚 5s）→ 生效位置 = position - offset。
        assert_eq!(active_lrc_index(&lines, 25000, 5000), Some(1));
        assert_eq!(active_lrc_index(&lines, 35000, 5000), Some(2));
        assert!(sync_line(&[], 99999, 0).is_none(), "空表不遮挡");
        assert_eq!(sync_line(&lines, 25000, 0).unwrap().text, "B");
    }

    #[test]
    fn sidecar_path_swaps_or_appends_lrc() {
        assert_eq!(
            sidecar_lrc_path("cache/downloads/t1.mp3"),
            "cache/downloads/t1.lrc"
        );
        assert_eq!(sidecar_lrc_path("cache/noext"), "cache/noext.lrc");
    }

    #[test]
    fn lyrics_source_closed_set_guard() {
        assert!(is_valid_lyrics_source(LYRICS_SOURCE_EMBEDDED));
        assert!(is_valid_lyrics_source(LYRICS_SOURCE_SIDECAR));
        assert!(!is_valid_lyrics_source("web"));
    }

    #[tokio::test]
    async fn lyrics_cache_rejects_source_and_roundtrips() {
        let p = pool().await;
        assert!(matches!(
            cache_lyrics(&p, "t1", "web", Some("x"), None).await,
            Err(MusicError::Validation(_))
        ));
        assert_eq!(
            cache_lyrics(
                &p,
                "t1",
                LYRICS_SOURCE_EMBEDDED,
                Some("[00:01.00]A"),
                Some(-200)
            )
            .await
            .unwrap(),
            1
        );
        let row = load_lyrics_cached(&p, "t1").await.unwrap().unwrap();
        assert_eq!(row.source, "embedded");
        assert_eq!(row.lrc_text.as_deref(), Some("[00:01.00]A"));
        assert_eq!(row.offset_ms, Some(-200));
        assert!(load_lyrics_cached(&p, "nope").await.unwrap().is_none());
    }

    // ====== 时长兜底族 ======

    #[test]
    fn format_duration_and_resolve() {
        assert_eq!(format_duration(Some(65.4)), "1:05");
        assert_eq!(format_duration(Some(0.0)), "0:00");
        assert_eq!(format_duration(Some(3599.0)), "59:59");
        assert_eq!(format_duration(None), "--:--");
        assert_eq!(format_duration(Some(-1.0)), "--:--");
        assert_eq!(
            resolve_duration(Some(90), Some(12.0)),
            Some(90.0),
            "镜像列优先"
        );
        assert_eq!(resolve_duration(None, Some(12.5)), Some(12.5), "探测兜底");
        assert_eq!(
            resolve_duration(None, NoopProbe.probe_duration_seconds(Path::new("x"))),
            None
        );
    }

    // ====== stream presign 族 ======

    #[tokio::test]
    async fn stream_link_fetches_presign_and_computes_expiry() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/music/track/t1/stream")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "trackId":"t1","url":"https://s3.example.com/o?sig=abc","expiresInSeconds":900
            })))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let before = now_epoch();
        let link = stream_link(&client, "t1").await.unwrap();
        assert_eq!(link.track_id, "t1");
        assert_eq!(link.expires_in_seconds, 900);
        assert!(link.expires_at_epoch >= before + 900, "epoch=取链时刻+TTL");
        assert!(link.expires_at_epoch <= before + 902);
        // 900s  ahead → 预刷窗口（300s）外 → Keep。
        assert_eq!(renew_decision(&link, before), RenewDecision::Keep);
        m.assert_async().await;
    }

    #[tokio::test]
    async fn stream_link_blank_id_rejected_before_request() {
        let server = mockito::Server::new_async().await; // 零 mock：若发请求必 404
        let client = logged_client(&server).await;
        assert!(matches!(
            stream_link(&client, "   ").await,
            Err(MusicError::Validation(_))
        ));
    }

    #[test]
    fn parse_lrc_timestamp_extreme_minutes_never_panics() {
        // 穿透 parse() 的 18 位分钟串：*60 即溢出（旧实现 debug panic）。
        assert_eq!(parse_lrc_timestamp("[922337203685477580:59]"), None);
        // mm*60 恰不溢、+seconds 溢出（9223372036854775800+59 > i64::MAX）。
        assert_eq!(parse_lrc_timestamp("[153722867280912930:59]"), None);
        assert_eq!(parse_lrc_timestamp("[153722867280912929:59]"), None); // *1000 溢出
                                                                          // 正常域值不受影响。
        assert_eq!(parse_lrc_timestamp("[00:01.50]"), Some(1500));
        assert_eq!(parse_lrc_timestamp("[99:59.999]"), Some(5999999));
    }

    #[test]
    fn active_lrc_index_offset_extremes_saturate() {
        let lines = parse_lrc("[00:10.00]A\n[01:00.00]B");
        // offset=i64::MIN：effective 饱和至 MAX → 末行恒激活（不 panic）。
        assert_eq!(active_lrc_index(&lines, 0, i64::MIN), Some(1));
        // offset=i64::MAX：effective 饱和至 -MAX → 首行未到 → None（不 panic）。
        assert_eq!(active_lrc_index(&lines, 0, i64::MAX), None);
        assert_eq!(active_lrc_index(&lines, i64::MIN, i64::MAX), None);
        // 正常域值不变：30s 落在 10s~60s 之间 → A 行（index 0）。
        assert_eq!(active_lrc_index(&lines, 30_000, 0), Some(0));
        assert_eq!(active_lrc_index(&lines, 60_000, 0), Some(1));
        assert_eq!(active_lrc_index(&lines, 30_000, 5_000), Some(0));
    }

    #[tokio::test]
    async fn stream_link_extreme_ttl_saturates() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/music/track/t1/stream")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "trackId":"t1","url":"https://s3.example.com/o?sig=abc",
                "expiresInSeconds": i64::MAX
            })))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        // 旧实现 now+i64::MAX 必溢出 panic；新实现饱和至 i64::MAX。
        let link = stream_link(&client, "t1").await.unwrap();
        assert_eq!(link.expires_at_epoch, i64::MAX);
        assert_eq!(renew_decision(&link, now_epoch()), RenewDecision::Keep);
        m.assert_async().await;
    }

    #[test]
    fn renew_decision_flips_inside_lead_window() {
        let link = StreamLink {
            track_id: "t1".into(),
            url: "https://s3.example.com/o?sig=abc".into(),
            expires_in_seconds: 900,
            expires_at_epoch: 10_000,
        };
        // now+300s < 10000 → Keep；进入 300s 预刷窗（now≥9700）→ Refetch。
        assert_eq!(renew_decision(&link, 9_000), RenewDecision::Keep);
        assert_eq!(renew_decision(&link, 9_699), RenewDecision::Keep);
        assert_eq!(renew_decision(&link, 9_700), RenewDecision::Refetch);
        assert_eq!(renew_decision(&link, 12_000), RenewDecision::Refetch);
    }

    #[test]
    fn offline_cache_task_assembles_for_net_engine() {
        let link = StreamLink {
            track_id: "t1".into(),
            url: "https://s3.example.com/o?sig=abc".into(),
            expires_in_seconds: 900,
            expires_at_epoch: 10_000,
        };
        let task = offline_cache_task(&link, "cache/downloads/t1.mp3");
        assert_eq!(task.url, link.url);
        assert_eq!(task.dest_path, PathBuf::from("cache/downloads/t1.mp3"));
        assert_eq!(task.priority, DownloadPriority::Background);
        assert!(task.total_bytes.is_none(), "total 缺省由引擎推断");
    }

    // ====== 设备切换 + MED-18 插桩族 ======

    struct FakeOutput {
        devices: Vec<AudioDevice>,
        selected: Option<String>,
    }

    impl AudioOutput for FakeOutput {
        fn output_devices(&self) -> Vec<AudioDevice> {
            self.devices.clone()
        }
        fn select_output_device(&mut self, device_id: &str) -> Result<(), MusicError> {
            if self.devices.iter().any(|d| d.id == device_id) {
                self.selected = Some(device_id.to_string());
                Ok(())
            } else {
                Err(MusicError::Validation(format!("未知设备 {device_id}")))
            }
        }
    }

    fn fake_output() -> FakeOutput {
        FakeOutput {
            devices: vec![
                AudioDevice {
                    id: "d0".into(),
                    name: "系统默认".into(),
                    is_default: true,
                },
                AudioDevice {
                    id: "hdmi".into(),
                    name: "客厅 HDMI".into(),
                    is_default: false,
                },
            ],
            selected: None,
        }
    }

    #[test]
    fn switch_output_validates_and_selects() {
        let mut out = fake_output();
        switch_output(&mut out, "hdmi").unwrap();
        assert_eq!(out.selected.as_deref(), Some("hdmi"));
        assert!(matches!(
            switch_output(&mut out, "  "),
            Err(MusicError::Validation(_))
        ));
        assert!(matches!(
            switch_output(&mut out, "nope"),
            Err(MusicError::Validation(_))
        ));
    }

    #[derive(Default)]
    struct RecordingSink {
        degraded: Mutex<Vec<String>>,
        restored: Mutex<u32>,
    }

    impl GuardSink for RecordingSink {
        fn on_degraded(&self, reason: &str) {
            self.degraded.lock().unwrap().push(reason.to_string());
        }
        fn on_restored(&self) {
            *self.restored.lock().unwrap() += 1;
        }
    }

    #[test]
    fn guard_stub_state_machine_notifies() {
        let sink = Arc::new(RecordingSink::default());
        let mut guard = AudioExclusiveGuard::with_sink(sink.clone());
        assert_eq!(guard.mode(), GuardMode::Shared, "初态共享");
        assert_eq!(guard.request_exclusive(), GuardDecision::Granted);
        assert_eq!(guard.mode(), GuardMode::Exclusive);
        guard.notify_degraded("影院 force_acquire");
        assert_eq!(guard.mode(), GuardMode::Shared, "MED-18 降级共享");
        assert_eq!(
            sink.degraded.lock().unwrap().as_slice(),
            ["影院 force_acquire"]
        );
        guard.notify_restored();
        assert_eq!(guard.mode(), GuardMode::Exclusive, "退出恢复");
        assert_eq!(*sink.restored.lock().unwrap(), 1);
        guard.release();
        assert_eq!(guard.mode(), GuardMode::Shared, "主动退出回共享");
        // 无 sink 也安全（app 层未注入时不崩）。
        let mut bare = AudioExclusiveGuard::new();
        bare.request_exclusive();
        bare.notify_degraded("x");
        bare.notify_restored();
        bare.release();
    }
}
