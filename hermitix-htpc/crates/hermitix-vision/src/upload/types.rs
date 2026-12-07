// vision upload types (rule-22 split)
#[allow(unused_imports)]
use crate::client::VisionError;
#[allow(unused_imports)]
use serde::Deserialize;
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::time::Duration;

/// sqlx 错误 → VisionError（DB 层失败归一 Internal，透传原文供排障；同 media library.rs 口径）。
pub fn db_err(e: sqlx::Error) -> VisionError {
    VisionError::Internal(e.to_string())
}

/// 上传体积上限 50MB（契约=盘点 §3 upload 行；服务端默认 52428800 同值）。
pub const MAX_UPLOAD_BYTES: u64 = 50 * 1024 * 1024;

/// 扩展名白名单 9 种（服务端 VisionUploadService.IMAGE_EXT 逐字同款）。
pub const UPLOAD_EXT_WHITELIST: [&str; 9] = [
    "jpg", "jpeg", "png", "gif", "webp", "heic", "heif", "bmp", "tiff",
];

/// 退避重试：基址（毫秒；第 1 次重试等待）。
pub const RETRY_BASE_MS: u64 = 1_000;
/// 退避重试：单次等待上限（毫秒；基址×2³，第 4 次重试即封顶——与最大 5 次尝试匹配）。
pub const RETRY_MAX_MS: u64 = 8_000;
/// 退避重试：最大尝试次数（含首次；超过即 failed 终态）。
pub const MAX_UPLOAD_ATTEMPTS: u32 = 5;
/// 429 Retry-After 秒数采纳上限（服务端指令优先，但防异常大值挂死队列）。
pub const MAX_RETRY_AFTER_SECS: u64 = 300;
/// 崩溃恢复扫描条数上限（按 created_at 升序，防一次扫全表）。
pub const RECOVER_SCAN_LIMIT: i64 = 100;

/// 上传回包 Photo 实体 DTO（盘点 §3 upload/thumb-source 行：data=Photo 回 200；
/// camelCase 主命名 + 关键字段 snake_case alias 双收，缺省字段可省）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoDto {
    pub id: String,
    #[serde(default, alias = "object_key")]
    pub object_key: Option<String>,
    #[serde(default, alias = "gallery_id")]
    pub gallery_id: Option<String>,
    #[serde(default, alias = "file_size")]
    pub file_size: Option<i64>,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default, alias = "taken_at")]
    pub taken_at: Option<String>,
    #[serde(default, alias = "thumb_key")]
    pub thumb_key: Option<String>,
}

/// 队列五态（db CHECK 闭集同款；done/canceled 为终态）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadStatus {
    Queued,
    Uploading,
    Done,
    Failed,
    Canceled,
}

impl UploadStatus {
    /// db status 列文本（vision_uploads CHECK 闭集）。
    pub fn as_db_str(self) -> &'static str {
        match self {
            UploadStatus::Queued => "queued",
            UploadStatus::Uploading => "uploading",
            UploadStatus::Done => "done",
            UploadStatus::Failed => "failed",
            UploadStatus::Canceled => "canceled",
        }
    }

    /// 终态判定（恢复期出队清扫对象；done 于成功即出队，canceled 留待恢复清扫）。
    pub fn is_terminal(self) -> bool {
        matches!(self, UploadStatus::Done | UploadStatus::Canceled)
    }
}

/// db 行 status 文本 → 枚举（闭集外返 None；非法态由 DB CHECK 兜底不会出现）。
pub fn status_from_db(s: &str) -> Option<UploadStatus> {
    match s {
        "queued" => Some(UploadStatus::Queued),
        "uploading" => Some(UploadStatus::Uploading),
        "done" => Some(UploadStatus::Done),
        "failed" => Some(UploadStatus::Failed),
        "canceled" => Some(UploadStatus::Canceled),
        _ => None,
    }
}

/// 上传任务（客户端态；db 持久化 queued 行 + attempts/last_error，
/// file_path/gallery_id 另由 `UploadSession` 内存登记补偿，见模块 doc 缺口②）。
#[derive(Debug, Clone, PartialEq)]
pub struct UploadTask {
    /// 本域 UUID（客户端生成不同步；db vision_uploads.id 同款）。
    pub id: String,
    /// 本机待传路径（§9 敏感列：入 db 列但禁入日志/遥测）。
    pub file_path: PathBuf,
    /// query filename（服务端必填；由 file_path 文件名派生）。
    pub filename: String,
    /// query galleryId?（None=服务端默认图库）。
    pub gallery_id: Option<String>,
    pub status: UploadStatus,
    pub attempts: u32,
    pub last_error: Option<String>,
}

impl UploadTask {
    /// 新任务（id=uuid v4 每次生成不同、status=queued、attempts=0）。
    pub fn new(file_path: impl Into<PathBuf>, gallery_id: Option<String>) -> Self {
        let file_path = file_path.into();
        let filename = file_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        UploadTask {
            id: uuid::Uuid::new_v4().to_string(),
            file_path,
            filename,
            gallery_id,
            status: UploadStatus::Queued,
            attempts: 0,
            last_error: None,
        }
    }
}

/// 本地先行拒绝原因（文案禁带 file_path：只含扩展名/体积/文件名有无，§9 纪律）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalReject {
    MissingFilename,
    MissingExtension,
    BadExtension(String),
    EmptyFile,
    TooLarge(u64),
}

impl std::fmt::Display for LocalReject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LocalReject::MissingFilename => write!(f, "文件名为空"),
            LocalReject::MissingExtension => write!(f, "文件缺少扩展名"),
            LocalReject::BadExtension(ext) => write!(f, "不支持的图片扩展名: {ext}"),
            LocalReject::EmptyFile => write!(f, "文件为空"),
            LocalReject::TooLarge(len) => write!(f, "文件超过 50MB 上限（{len} 字节）"),
        }
    }
}

/// 文件名 → 小写扩展名（无扩展名返 None；目录分隔符由 Path 语义吸收）。
pub fn ext_of(filename: &str) -> Option<String> {
    Path::new(filename)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
}

/// 扩展名白名单判定（9 种；大小写不敏感——服务端同款 toLowerCase 归一）。
pub fn is_ext_allowed(filename: &str) -> bool {
    ext_of(filename).is_some_and(|ext| UPLOAD_EXT_WHITELIST.contains(&ext.as_str()))
}

/// 上传前本地预检（None=放行）：文件名非空、扩展名白名单 9 种、体积 (0, MAX]。
/// size_bytes=None 表示取不到 metadata（体积项放行，读文件后兜底空文件拒）。
pub fn local_precheck(filename: &str, size_bytes: Option<u64>) -> Option<LocalReject> {
    if filename.trim().is_empty() {
        return Some(LocalReject::MissingFilename);
    }
    match ext_of(filename) {
        Some(ext) if UPLOAD_EXT_WHITELIST.contains(&ext.as_str()) => {}
        Some(ext) => return Some(LocalReject::BadExtension(ext)),
        None => return Some(LocalReject::MissingExtension),
    }
    if let Some(len) = size_bytes {
        if len == 0 {
            return Some(LocalReject::EmptyFile);
        }
        if len > MAX_UPLOAD_BYTES {
            return Some(LocalReject::TooLarge(len));
        }
    }
    None
}

/// 错误可否重试：429 限流 / 502 外部依赖（对象存储降级）/ 500·传输层 Internal；
/// 参数/鉴权/不存在类（Validation/Unauthorized/Forbidden/NotFound）不重试。
pub fn is_retryable(err: &VisionError) -> bool {
    matches!(
        err,
        VisionError::RateLimited { .. } | VisionError::External { .. } | VisionError::Internal(_)
    )
}

/// 第 attempt 次失败后的重试等待（None=不再重试，转 failed 终态）：
/// 429 优先 Retry-After 秒数（截断 MAX_RETRY_AFTER_SECS）；否则指数退避
/// （基址 RETRY_BASE_MS × 2^(attempt-1)，封顶 RETRY_MAX_MS）。
pub fn retry_delay(attempt: u32, err: &VisionError) -> Option<Duration> {
    if attempt >= MAX_UPLOAD_ATTEMPTS {
        return None;
    }
    match err {
        VisionError::RateLimited {
            retry_after_secs: Some(secs),
        } => Some(Duration::from_secs((*secs).min(MAX_RETRY_AFTER_SECS))),
        _ if is_retryable(err) => {
            let shift = attempt.saturating_sub(1).min(16);
            let raw = RETRY_BASE_MS.saturating_mul(1u64 << shift);
            Some(Duration::from_millis(raw.min(RETRY_MAX_MS)))
        }
        _ => None,
    }
}

/// ±25% 抖动缩放（roll01∈[0,1) → 0.75..1.25 倍；NaN/越界回落 0.75 倍不 panic）。
pub fn jittered(delay: Duration, roll01: f64) -> Duration {
    let roll = if roll01.is_finite() {
        roll01.clamp(0.0, 0.999_999)
    } else {
        0.0
    };
    let scale = 0.75 + 0.5 * roll;
    let ms = (delay.as_millis() as f64 * scale).round().max(1.0) as u64;
    Duration::from_millis(ms)
}

/// attempt → [0,1) 确定性伪随机（线性同柯小整数哈希；无 rand 依赖，同 attempt 稳定可钉死）。
pub fn pseudo_roll(attempt: u32) -> f64 {
    let x = attempt.wrapping_mul(2_654_435_761).wrapping_add(1);
    f64::from(x >> 8) / 16_777_216.0
}

/// 退避睡眠（429 优先 Retry-After，否则指数+抖动）；返回是否睡过（False=不再重试）。
pub async fn sleep_before_retry(err: &VisionError, attempt: u32) -> bool {
    match retry_delay(attempt, err) {
        Some(delay) => {
            tokio::time::sleep(jittered(delay, pseudo_roll(attempt))).await;
            true
        }
        None => false,
    }
}
