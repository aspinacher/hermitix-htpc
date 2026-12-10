// net download types (rule-22 split)
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::sync::atomic::AtomicU64;
#[allow(unused_imports)]
use std::sync::atomic::{AtomicBool, Ordering};
#[allow(unused_imports)]
use std::sync::Arc;

/// 段大小（04 §6.3：≤4 并发 × 8MB 段；M1 单流追加，段仅作 `.part.meta` 位图记账单位）。
pub const SEGMENT_SIZE: u64 = 8 * 1024 * 1024;
/// 流式读写/哈希缓冲块（04 §6.3：流式 64KB 块边写边算）。
pub const IO_BLOCK: usize = 64 * 1024;
/// Background 优先级默认子配额 4MB/s（04 §6.3）。
pub const BACKGROUND_CAP_BYTES_PER_SEC: u64 = 4 * 1024 * 1024;
/// presign 到期前多久主动重取（04 §6.2 预刷新 5 分钟口径）。
pub const PRESIGN_RENEW_LEAD_SECS: i64 = 300;
/// sha256 不符/流中断的最大重下次数（04 §6.3：不符作废重下 ≤2 次）。
pub const MAX_RETRIES: u32 = 2;

// ---------- 任务模型 ----------

/// 下载任务标识（进程内 uuid）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DownloadId(pub uuid::Uuid);

impl DownloadId {
    pub fn new() -> Self {
        DownloadId(uuid::Uuid::new_v4())
    }

    /// ⑰轮：解析字符串 id（UI 回传动作目标用）。
    ///
    /// 供上层按 id 反查任务，**禁让上层直接依赖 uuid crate**（net 层封装 id 语义）。
    pub fn parse(text: &str) -> Option<Self> {
        uuid::Uuid::parse_str(text).ok().map(DownloadId)
    }
}

impl Default for DownloadId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for DownloadId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// 下载优先级（决定 TokenBucket 出队顺序，04 §6.3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DownloadPriority {
    /// 直链播放（最高）。
    Playback,
    /// 交互加载。
    Interactive,
    /// 后台下载（默认；受限 4MB/s 子配额）。
    #[default]
    Background,
    /// 转码产物（最低）。
    Transcode,
}

impl DownloadPriority {
    pub fn as_str(self) -> &'static str {
        match self {
            DownloadPriority::Playback => "playback",
            DownloadPriority::Interactive => "interactive",
            DownloadPriority::Background => "background",
            DownloadPriority::Transcode => "transcode",
        }
    }
}

/// 下载任务（提交给 `DownloadEngine` 的唯一定义）。
///
/// ⑱轮（Q-P28）：**不派生 `Clone`**（`AtomicBool` 未实现 Clone）→ 提供
/// `clone_for_retry()`：逐字段复制**可克隆部分**，**新建** `AtomicBool` 标志
/// （重试是**新一次尝试**，标志须重置）。
#[derive(Debug)]
pub struct DownloadTask {
    pub id: DownloadId,
    /// 绝对 URL（presign 直链可能带签名查询参数；**禁入日志**）。
    pub url: String,
    /// 目标文件路径（`.part`/`.part.meta` 由本任务派生）。
    pub dest_path: PathBuf,
    pub priority: DownloadPriority,
    /// 预期总字节（可选；缺省从响应头推断）。
    pub total_bytes: Option<u64>,
    /// 期望全量 sha256 十六进制（可选；缺省不校验）。
    pub sha256_expect: Option<String>,
    /// 暂停标志：任务循环停止取令牌/不发请求但不杀任务（04 §6.3）。
    pub paused: AtomicBool,
    /// 取消标志（由 `DownloadEngine::cancel` 置位）。
    pub cancelled: AtomicBool,
    /// 已消耗的重下次数（≤ `MAX_RETRIES`）。
    pub retry_count: u32,
    /// ⑱轮（Q-P29）：任务标题（**非敏感**；展示用，如条目名/书名/曲目名）。
    ///
    /// **与 url 区别**：url 是 presign 直链（**含签名**，禁入快照/日志）；标题是展示必需的
    /// 语义事实 → **可随快照展示**（url 仍禁入快照）。None=未提供（禁编造）。
    pub title: Option<String>,
    /// ㊸轮（Q-P31）：**条目 id**（非敏感；判重用）。
    ///
    /// 落盘路径由 `download_file_name(media_id, format)` 派生 → **同一 media_id 的重复发起会得到
    /// 同一 dest_path** → 两个任务竞写同一 `.part`/`.part.meta`（域层 `downloads.rs` 注释已明写）。
    /// 故引擎任务需携带 media_id，供上层**按条目判重**（**禁**用标题等弱键兜底）。
    /// None=未提供（禁编造 → 此类任务**不参与**判重）。
    pub media_id: Option<String>,
}

impl DownloadTask {
    pub fn new(
        url: impl Into<String>,
        dest_path: impl Into<PathBuf>,
        priority: DownloadPriority,
    ) -> Self {
        DownloadTask {
            id: DownloadId::new(),
            url: url.into(),
            dest_path: dest_path.into(),
            priority,
            total_bytes: None,
            sha256_expect: None,
            paused: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            retry_count: 0,
            title: None,
            media_id: None,
        }
    }

    /// ㊸轮（Q-P31）：附**条目 id**（非敏感；上层按条目判重用）。
    pub fn with_media_id(mut self, media_id: impl Into<String>) -> Self {
        self.media_id = Some(media_id.into());
        self
    }

    /// ⑱轮（Q-P29）：附标题（展示用；**非敏感**）。
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// ⑱轮（Q-P28）：**为重试复制任务**（保留 id/url/dest/优先级/总量/sha256 期望/标题）。
    ///
    /// - **标志位重建**：`paused`/`cancelled`/`retry_count` **不复用**（重试是新一次尝试：
    ///   暂停标志清零、取消标志清零、重试预算清零）；
    /// - `AtomicBool` 未实现 Clone → **不能派生 Clone**，故逐字段复制。
    pub fn clone_for_retry(&self) -> DownloadTask {
        DownloadTask {
            id: self.id,
            url: self.url.clone(),
            dest_path: self.dest_path.clone(),
            priority: self.priority,
            total_bytes: self.total_bytes,
            sha256_expect: self.sha256_expect.clone(),
            paused: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            retry_count: 0,
            title: self.title.clone(),
            media_id: self.media_id.clone(),
        }
    }

    pub fn with_total(mut self, total_bytes: u64) -> Self {
        self.total_bytes = Some(total_bytes);
        self
    }

    pub fn with_sha256(mut self, sha256_hex: impl Into<String>) -> Self {
        self.sha256_expect = Some(sha256_hex.into());
        self
    }

    /// 预置暂停（提交后首轮循环即停在 Paused，用于确定性测试/排队场景）。
    pub fn with_paused(self, paused: bool) -> Self {
        self.paused.store(paused, Ordering::Relaxed);
        self
    }
}

/// 下载进度状态机（Queued → Running → Done/Failed；Running ⇄ Paused）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadState {
    Queued,
    Running,
    Paused,
    Done,
    Failed(String),
}

/// 下载队列快照项（⑱轮）：进度 + 标题（**不含 url** —— presign 签名禁入快照）。
#[derive(Debug, Clone)]
pub struct DownloadSnapshot {
    /// 进度（状态/字节/重试/优先级/sha256_ok）。
    pub progress: DownloadProgress,
    /// 任务标题（None=未提供；**禁编造**）。
    pub title: Option<String>,
    /// ㊸轮（Q-P31）：**条目 id**（非敏感；上层按条目判重用）。
    ///
    /// None=该任务未携带（禁编造 → **不参与**判重）。
    pub media_id: Option<String>,
    /// ㊺轮（Q-P30 A1）：**落盘路径**（本地路径；用于完成行**诚实展示**，客户端**不代开**）。
    ///
    /// None=未提供 → 完成行只显示「已完成」（**禁编造路径**）。
    pub dest_path: Option<String>,
}

/// 下载进度快照（`status` 返回）。
#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub id: DownloadId,
    pub priority: DownloadPriority,
    pub received: u64,
    pub total: Option<u64>,
    pub retry_count: u32,
    pub state: DownloadState,
    /// 全量 sha256 校验是否通过（无期望值时置 true：无可校验对象）。
    pub sha256_ok: bool,
}

// ---------- .part.meta 断点元数据 ----------

/// `<name>.part.meta` 序列化格式（serde_json；04 §6.3：已收字节/段完成位图/etag）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PartMeta {
    pub received_bytes: u64,
    #[serde(default)]
    /// 8MB 段完成位图（M1 单流追加语义：仅前缀连续覆盖段为 true；为分段并发预留）。
    pub chunk_bitmap: Vec<bool>,
    #[serde(default)]
    /// 服务端 ETag（续传一致性校验；服务端不给则 None=不校验）。
    pub etag: Option<String>,
}

pub fn part_path(dest: &Path) -> PathBuf {
    let mut p = dest.to_path_buf().into_os_string();
    p.push(".part");
    PathBuf::from(p)
}

pub fn meta_path(dest: &Path) -> PathBuf {
    let mut p = dest.to_path_buf().into_os_string();
    p.push(".part.meta");
    PathBuf::from(p)
}

/// sha256 摘要 → 小写十六进制（无额外依赖，禁整文件读内存的配套工具）。
pub fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

// ---------- 纯函数（presign/契约解析，可单测） ----------

/// presign 缓存过期检查（04 §6.3；§6.2 预刷前 `PRESIGN_RENEW_LEAD_SECS` 秒即重取）。
pub fn needs_renew(expires_at_epoch_secs: i64, now_epoch_secs: i64) -> bool {
    now_epoch_secs + PRESIGN_RENEW_LEAD_SECS >= expires_at_epoch_secs
}

/// 解析 `Content-Range: bytes {start}-{end}/{total}`（total 可为 `*` → None）。
pub fn parse_content_range(value: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes")?.trim_start();
    let (range, total) = rest.split_once('/')?;
    let (start, end) = range.trim().split_once('-')?;
    let start: u64 = start.trim().parse().ok()?;
    let end: u64 = end.trim().parse().ok()?;
    let total = match total.trim() {
        "*" => None,
        t => t.parse().ok(),
    };
    Some((start, end, total))
}

/// presign/签名 URL 禁入日志（04 §6.3）：只留 scheme://host[:port]/path，query 一律剥离。
pub fn safe_url_for_log(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(u) => {
            let host = match u.host_str() {
                Some(h) => h.to_string(),
                None => return "[unparsable-host]".to_string(),
            };
            let authority = match u.port() {
                Some(p) => format!("{host}:{p}"),
                None => host,
            };
            format!("{}://{}{}", u.scheme(), authority, u.path())
        }
        Err(_) => "[unparsable-url]".to_string(),
    }
}
