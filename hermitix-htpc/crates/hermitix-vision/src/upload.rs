//! upload（M4-c，vision-upload-worker 施工）：上传队列=进度/暂停/失败重试/断点续传。
//! 页面 vision.upload｜功能点 VIS-36/03｜契约锚点 upload POST=raw octet-stream body+
//! query filename（必填）/galleryId?，回 Photo 实体 200，上限 50MB、sha256 同图库幂等去重（服务端）。
//! 队列持久化=vision_uploads 五态（queued/uploading/done/failed/canceled）+attempts+last_error，
//! 崩溃/重启可恢复（id 本域 UUID 客户端生成）；file_path 为 §9 敏感列禁入日志/遥测。
//! HEIC/HEIF 原图上传后经 heic 模块转码 JPEG 登记 thumb-source（photo/{photoId}/thumb-source）。
//!
//! 契约锚点（事实来源=docs/交付方案/领域细分/图片领域/契约盘点.md §3 实测行）：
//! - `POST /api/vision/upload`：**raw octet-stream body + query filename（必填）/
//!   galleryId?**（04 §4.2 multipart 记载作废）；上限 50MB、扩展名白名单 9 种、
//!   sha256 同图库幂等去重（VIS-03，服务端）；回 Photo 实体 200。
//! - `POST /api/vision/photo/{photoId}/thumb-source`：body=转换后 JPEG 字节裸体
//!   （服务端 FFD8 头校验；换键回收旧对象防孤儿）；回 Photo 实体 200（VC-17）。
//! - 白名单/上限与服务端 VisionUploadService.IMAGE_EXT / VisionConfig.uploadMaxBytes
//!   （默认 52428800）逐字对齐；扩展名归一 toLowerCase（jpeg/jpg 双收）。
//!
//! 断点续传口径（禁臆造）：服务端**无 Range 断点上传端点**——本域「续传」=
//! attempts 递增的**整文件重传**，由服务端 sha256 同图库幂等去重兜底防重复入库。
//! 崩溃恢复=启动时扫 queued/failed 行（limit 截断），终态 done/canceled 出队清扫。
//!
//! 【缺口上报 team-lead，禁私改 db/client 冻结构】：
//! ① photo_ref 回写无仓储函数：db::uploads 仅 enqueue(None)/transition/mark_attempt/
//!   remove，无 update_photo_ref——上传成功后 photo 留痕由调用方另行处理（本模块不留痕）；
//! ② db 行 SELECT（get_upload/list_by_status）刻意不含 file_path（§9 敏感列不外泄），
//!   亦无 gallery_id 列——两者由会话内 `UploadSession` 内存登记补偿，跨进程重启后
//!   由调用方（UI 拖拽/选择上下文）重新 remember 后再恢复；
//! ③ 服务端无 Range 断点端点（见上「断点续传口径」）。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use hermitix_net::Queue;
use serde::Deserialize;
use sqlx::SqlitePool;
use tokio::sync::watch;

use crate::client::{VisionClient, VisionError};
use crate::db::uploads;
use crate::heic;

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

/// 上传进度（已送字节/总字节由文件流分块消费驱动上报；attempt 从 1 起）。
/// P1-2 口径：进度帧在**发送中**产生（网络态），非旧整读版的读文件态——
/// 总字节取 metadata，取不到记 0；401 重试重发会从 0 重新上报。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadProgress {
    pub id: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub attempt: u32,
}

/// 队列运行控制（暂停=取消在途+保留 queued；取消=canceled 终态；默认 Run）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RunnerControl {
    #[default]
    Run,
    Pause,
    Cancel,
}

/// 单任务运行结果（photo_ref 留痕缺口见模块 doc①：成功不回写 db）。
#[derive(Debug, Clone, PartialEq)]
pub enum UploadOutcome {
    /// 上传成功（服务端 Photo 实体 200）。
    Done(PhotoDto),
    /// 失败终态（本地预检/IO/不可重试服务端错误/尝试耗尽；文案供 UI 直接展示）。
    Failed(String),
    /// 取消（canceled 终态；恢复期随终态清扫出队）。
    Canceled,
    /// 暂停（保留 queued，后续可恢复续传）。
    Paused,
}

/// 本地失败（预检/IO）登记：mark_attempt + failed 终态（best-effort 写，不回滚）。
async fn fail_local(pool: &SqlitePool, id: &str, msg: &str) -> UploadOutcome {
    let _ = uploads::mark_attempt(pool, id, msg).await;
    let _ = uploads::transition_upload(pool, id, UploadStatus::Failed.as_db_str()).await;
    UploadOutcome::Failed(String::from(msg))
}

/// 执行一次完整上传（本地预检→uploading→文件流式 raw POST→终态迁移）；
/// 可重试错误按退避睡眠后整文件重传（服务端无 Range 断点端点，sha256 幂等兜底；
/// 重传=重开文件分块流，进度从 0 重新上报）；
/// 控制通道每轮循环顶部检查（暂停/取消及时生效）；done 即出队（canceled 留待恢复清扫）。
pub async fn run_upload(
    client: &VisionClient,
    pool: &SqlitePool,
    task: &UploadTask,
    control: &watch::Receiver<RunnerControl>,
    on_progress: impl FnMut(UploadProgress) + Send + 'static,
) -> UploadOutcome {
    // D19：本地 attempt 从 task.attempts 起步（db attempts 延续进本轮预算）——
    // 恢复的 task 若历史尝试已累计≥MAX_UPLOAD_ATTEMPTS（跨进程重启后恢复的 failed 行），
    // 不得获得全新 5 次重试预算（doc「attempts 递增的整文件重传」总量语义）；
    // 全新 task attempts=0 时行为不变。注意此起步值只封「重试」不取消最后一次尝试：
    // 预算耗尽的任务恢复后仍会发一次上传（瞬时故障给最后一次机会），失败即终态。
    let mut attempt: u32 = task.attempts;
    let mut in_flight = false;
    // 进度回调装箱（Arc<Mutex>）：'static 流式体回调槽可跨重试迭代克隆
    // （net `RawProgress` 同款范式；锁内仅做 UI 通知，禁阻塞）。
    let progress_hook = std::sync::Arc::new(std::sync::Mutex::new(on_progress));
    loop {
        // 先取值再匹配：borrow 守卫经 match 临时延寿会跨 await，令本 future
        // 非 Send（app 桥 tokio::spawn 编译红）——Copy 枚举取值即收。
        let mode = *control.borrow();
        match mode {
            RunnerControl::Pause => {
                // 暂停=取消在途+保留 queued（失败重试的睡眠中被暂停：迁回 queued）。
                if in_flight {
                    let _ = uploads::transition_upload(
                        pool,
                        &task.id,
                        UploadStatus::Queued.as_db_str(),
                    )
                    .await;
                }
                return UploadOutcome::Paused;
            }
            RunnerControl::Cancel => {
                let _ =
                    uploads::transition_upload(pool, &task.id, UploadStatus::Canceled.as_db_str())
                        .await;
                let _ = uploads::mark_attempt(pool, &task.id, "已取消").await;
                return UploadOutcome::Canceled;
            }
            RunnerControl::Run => {}
        }
        attempt += 1;
        // 体积/扩展名本地先行预检（size_hint 取自 metadata，省 50MB 白读；
        // 空文件在 metadata 可得时即本地拒，服务端 422 同语义）。
        let size_hint = tokio::fs::metadata(&task.file_path)
            .await
            .ok()
            .map(|m| m.len());
        if let Some(rej) = local_precheck(&task.filename, size_hint) {
            return fail_local(pool, &task.id, &rej.to_string()).await;
        }
        let _ =
            uploads::transition_upload(pool, &task.id, UploadStatus::Uploading.as_db_str()).await;
        in_flight = true;
        // 契约：raw octet-stream + query filename（必填）/galleryId?，非 multipart。
        // P1-2：文件流式体（net RawBody::File 分块转发，禁整读进堆）——
        // 进度帧=已送字节（发送态，网络驱动）；文件不可读由 net send_once
        // 落 NetError::Validation → 本层同本地失败语义（不可重试）。
        let mut params: Vec<(&str, &str)> = Vec::with_capacity(2);
        params.push(("filename", task.filename.as_str()));
        if let Some(gid) = &task.gallery_id {
            params.push(("galleryId", gid.as_str()));
        }
        let progress_id = task.id.clone();
        let hook = std::sync::Arc::clone(&progress_hook);
        let send = client.post_file_query::<PhotoDto>(
            "/api/vision/upload",
            &params,
            &task.file_path,
            "application/octet-stream",
            Queue::Background,
            move |done, total| {
                let mut cb = hook.lock().unwrap_or_else(|p| p.into_inner());
                cb(UploadProgress {
                    id: progress_id.clone(),
                    bytes_done: done,
                    bytes_total: total,
                    attempt,
                });
            },
        );
        match send.await {
            Ok(photo) => {
                let _ = uploads::transition_upload(pool, &task.id, UploadStatus::Done.as_db_str())
                    .await;
                let _ = uploads::remove_upload(pool, &task.id).await;
                return UploadOutcome::Done(photo);
            }
            Err(e) => {
                let msg = e.user_message();
                let _ = uploads::mark_attempt(pool, &task.id, &msg).await;
                if !is_retryable(&e) || attempt >= MAX_UPLOAD_ATTEMPTS {
                    let _ = uploads::transition_upload(
                        pool,
                        &task.id,
                        UploadStatus::Failed.as_db_str(),
                    )
                    .await;
                    return UploadOutcome::Failed(msg);
                }
                // 退避（429 优先 Retry-After；否则指数+抖动）后整文件重传
                // （流式体重开文件重新分块，进度从 0 重新上报）。
                let _ = sleep_before_retry(&e, attempt).await;
            }
        }
    }
}

/// 入队（db queued 行 + 会话登记；photo_ref=None：服务端 photo 未产生，缺口①）。
pub async fn enqueue_upload_task(
    pool: &SqlitePool,
    task: &UploadTask,
    session: &UploadSession,
) -> Result<(), VisionError> {
    uploads::enqueue_upload(
        pool,
        &task.id,
        None,
        task.file_path.to_string_lossy().as_ref(),
    )
    .await
    .map_err(db_err)?;
    session.remember(&task.id, &task.file_path, task.gallery_id.clone());
    Ok(())
}

/// 会话内路径/图库登记表（db 行 SELECT 刻意不含 file_path §9 敏感列、亦无 gallery_id
/// 列——会话内存补偿；跨进程重启后由调用方重新 remember，缺口②）。
#[derive(Debug, Default)]
pub struct UploadSession {
    entries: Mutex<HashMap<String, (PathBuf, Option<String>)>>,
}

impl UploadSession {
    pub fn new() -> Self {
        UploadSession {
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// 登记（入队/恢复前提；重复 remember 覆写）。
    pub fn remember(&self, id: &str, file_path: &Path, gallery_id: Option<String>) {
        let mut guard = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        guard.insert(id.to_string(), (file_path.to_path_buf(), gallery_id));
    }

    pub fn path_of(&self, id: &str) -> Option<PathBuf> {
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(id)
            .map(|(p, _)| p.clone())
    }

    pub fn gallery_of(&self, id: &str) -> Option<String> {
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(id)
            .and_then(|(_, g)| g.clone())
    }

    /// 注销（终态出队/调用方显式移除时）。
    pub fn forget(&self, id: &str) {
        self.entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(id);
    }
}

/// 崩溃/重启恢复报告。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RecoveryReport {
    /// 终态行出队数（done/canceled 硬删）。
    pub removed_terminal: u64,
    /// 可续传任务（queued/failed 行 × 会话路径可解析）。
    pub resumed: Vec<UploadTask>,
    /// 路径不可解析行数（跨进程会话丢失：需调用方补 remember 后再恢复）。
    pub unresolved: u64,
}

/// 启动恢复：终态（done/canceled）清扫出队 + queued/failed 扫队列续传（limit 截断）。
/// 续传=attempts 延续的整文件重传（服务端无 Range 断点端点），sha256 同图库幂等去重兜底。
pub async fn recover_queue(
    pool: &SqlitePool,
    session: &UploadSession,
    limit: i64,
) -> Result<RecoveryReport, VisionError> {
    let mut report = RecoveryReport::default();
    for terminal in [UploadStatus::Done, UploadStatus::Canceled] {
        let rows = uploads::list_by_status(pool, terminal.as_db_str(), limit)
            .await
            .map_err(db_err)?;
        for row in rows {
            uploads::remove_upload(pool, &row.id)
                .await
                .map_err(db_err)?;
            session.forget(&row.id);
            report.removed_terminal += 1;
        }
    }
    for pending in [UploadStatus::Queued, UploadStatus::Failed] {
        let rows = uploads::list_by_status(pool, pending.as_db_str(), limit)
            .await
            .map_err(db_err)?;
        for row in rows {
            let Some(path) = session.path_of(&row.id) else {
                report.unresolved += 1;
                continue;
            };
            let filename = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            report.resumed.push(UploadTask {
                id: row.id.clone(),
                file_path: path,
                filename,
                gallery_id: session.gallery_of(&row.id),
                status: status_from_db(&row.status).unwrap_or(UploadStatus::Queued),
                attempts: row.attempts.try_into().unwrap_or(u32::MAX),
                last_error: row.last_error.clone(),
            });
        }
    }
    Ok(report)
}

/// HEIC/HEIF thumb-source 登记结果（禁虚假承诺：降级跳过=调用方如实提示）。
#[derive(Debug, Clone, PartialEq)]
pub enum ThumbSourceOutcome {
    /// 已登记 JPEG 预览（服务端换键回收旧对象防孤儿）。
    Registered(PhotoDto),
    /// 非 HEIC/HEIF 原图：无需登记。
    NotHeic,
    /// 降级：非 Windows / 容器自检失败 / 原图不可读 → 跳过登记（上传已成功，不连坐）。
    SkippedDegraded,
}

/// 原图格式是否 HEIC/HEIF（大小写不敏感；服务端 Photo.format 派生）。
pub fn is_heic_format(format: Option<&str>) -> bool {
    matches!(
        format.map(str::to_lowercase).as_deref(),
        Some("heic") | Some("heif")
    )
}

/// HEIC/HEIF 接线：上传 done 且原图格式为 heic/heif 时，本地读字节 → WIC 转码
/// （heic::try_make_jpeg_preview：容器自检跨平台、非 Windows 恒 None、FFD8 回读自检）：
/// Some(jpeg) → `POST /api/vision/photo/{photoId}/thumb-source`（裸 JPEG 字节，
/// image/jpeg，Background 队列；服务端 FFD8 头校验+换键回收旧对象）；
/// None → 跳过登记返降级标记（调用方按三级回退第二级失败转「服务端 convert /
/// 提示」兜底，VIS-15 详设口径）。
pub async fn register_heic_thumb_source(
    client: &VisionClient,
    photo: &PhotoDto,
    file_path: &Path,
) -> Result<ThumbSourceOutcome, VisionError> {
    if !is_heic_format(photo.format.as_deref()) {
        return Ok(ThumbSourceOutcome::NotHeic);
    }
    let bytes = match tokio::fs::read(file_path).await {
        Ok(b) => b,
        // 原图读取失败：降级跳过（预览登记失败不连坐上传成功态）。
        Err(_) => return Ok(ThumbSourceOutcome::SkippedDegraded),
    };
    match heic::try_make_jpeg_preview(&bytes) {
        Some(jpeg) => {
            let path = format!("/api/vision/photo/{}/thumb-source", photo.id);
            let updated = client
                .post_raw::<PhotoDto>(&path, jpeg, "image/jpeg", Queue::Background)
                .await?;
            Ok(ThumbSourceOutcome::Registered(updated))
        }
        None => Ok(ThumbSourceOutcome::SkippedDegraded),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    async fn tmp_dir(tag: &str) -> PathBuf {
        let dir = hermitix_core::tmp::dir().join(format!(
            "hermitix-vision-upload-{tag}-{}",
            uuid::Uuid::new_v4()
        ));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        dir
    }

    /// 任务构造：id=uuid v4 每次不同、filename 派生、初始 queued/attempts=0。
    #[test]
    fn task_new_generates_uuid_and_derives_filename() {
        let a = UploadTask::new("D:/photos/holiday.HEIC", Some("g1".into()));
        let b = UploadTask::new("D:/photos/holiday.HEIC", Some("g1".into()));
        assert_ne!(a.id, b.id, "id 客户端 UUID 每次生成不同（不同步）");
        assert!(uuid::Uuid::parse_str(&a.id).is_ok(), "id 为合法 UUID");
        assert_eq!(a.filename, "holiday.HEIC");
        assert_eq!(a.file_path, Path::new("D:/photos/holiday.HEIC"));
        assert_eq!(a.gallery_id.as_deref(), Some("g1"));
        assert_eq!(a.status, UploadStatus::Queued);
        assert_eq!(a.attempts, 0);
        assert!(a.last_error.is_none());
        // 无文件名路径（跨平台根路径）：filename 空串 → 预检 MissingFilename 拒。
        let odd = UploadTask::new("/", None);
        assert!(odd.filename.is_empty());
        assert!(odd.gallery_id.is_none());
    }

    /// 扩展名解析与白名单：9 种全收、大小写不敏感、目录分隔符不影响、末段扩展名。
    #[test]
    fn ext_of_and_whitelist_cover_nine_types_case_insensitive() {
        for ext in UPLOAD_EXT_WHITELIST {
            assert!(is_ext_allowed(&format!("a.{ext}")), "{ext} 应在白名单");
        }
        assert_eq!(UPLOAD_EXT_WHITELIST.len(), 9, "白名单恰 9 种");
        assert!(is_ext_allowed("a.JPG"), "大小写不敏感（服务端同款归一）");
        assert!(is_ext_allowed("dir/pic.PNG"), "目录分隔符不影响扩展名解析");
        assert_eq!(ext_of("a").as_deref(), None, "无扩展名");
        assert_eq!(
            ext_of("archive.tar.gz").as_deref(),
            Some("gz"),
            "取末段扩展名"
        );
        assert!(!is_ext_allowed("notes.txt"));
        assert!(!is_ext_allowed("shell.html"));
        assert!(!is_ext_allowed("no_ext_file"));
        // jpeg→jpg 服务端归一，但客户端白名单两位都收（jpeg 是服务端第 2 项）。
        assert!(is_ext_allowed("a.jpeg"));
    }

    /// 本地预检矩阵：文件名/扩展名/空文件/超限全拒；恰达上限与未知体积放行；
    /// 拒绝文案禁带 file_path（§9 纪律：只含扩展名/字节数）。
    #[test]
    fn local_precheck_matrix() {
        assert_eq!(local_precheck("", None), Some(LocalReject::MissingFilename));
        assert_eq!(
            local_precheck("   ", None),
            Some(LocalReject::MissingFilename)
        );
        assert_eq!(
            local_precheck("a", None),
            Some(LocalReject::MissingExtension)
        );
        assert_eq!(
            local_precheck("a.txt", None),
            Some(LocalReject::BadExtension("txt".into()))
        );
        assert_eq!(
            local_precheck("a.jpg", Some(0)),
            Some(LocalReject::EmptyFile)
        );
        assert_eq!(
            local_precheck("a.jpg", Some(MAX_UPLOAD_BYTES + 1)),
            Some(LocalReject::TooLarge(MAX_UPLOAD_BYTES + 1))
        );
        assert_eq!(
            local_precheck("a.jpg", Some(MAX_UPLOAD_BYTES)),
            None,
            "恰达上限放行"
        );
        assert_eq!(local_precheck("a.jpg", Some(1024)), None);
        assert_eq!(
            local_precheck("a.jpg", None),
            None,
            "取不到体积时体积项放行（读后兜底）"
        );
        let msg = LocalReject::BadExtension("exe".into()).to_string();
        assert!(
            msg.contains("exe") && !msg.contains("a.exe"),
            "文案不带路径: {msg}"
        );
    }

    /// 五态 ↔ db 文本往返 + 终态判定（恢复清扫依据）。
    #[test]
    fn status_db_roundtrip_and_terminal() {
        for s in [
            UploadStatus::Queued,
            UploadStatus::Uploading,
            UploadStatus::Done,
            UploadStatus::Failed,
            UploadStatus::Canceled,
        ] {
            assert_eq!(status_from_db(s.as_db_str()), Some(s));
        }
        assert_eq!(status_from_db("pending"), None, "闭集外拒");
        assert!(UploadStatus::Done.is_terminal() && UploadStatus::Canceled.is_terminal());
        assert!(
            !UploadStatus::Queued.is_terminal()
                && !UploadStatus::Uploading.is_terminal()
                && !UploadStatus::Failed.is_terminal()
        );
    }

    /// Photo DTO 双轨 serde：camelCase 主命名 + snake_case alias 同收，缺省字段可省。
    #[tokio::test]
    async fn photo_dto_dual_naming_serde() {
        let camel = r#"{"id":"p1","objectKey":"photos/upload/x.jpg","galleryId":"g1",
            "fileSize":2048,"width":1920,"height":1080,"format":"jpg",
            "takenAt":"2026-11-29T10:00:00","thumbKey":"photos/upload/x.thumb.jpg"}"#;
        let snake = r#"{"id":"p1","object_key":"photos/upload/x.jpg","gallery_id":"g1",
            "file_size":2048,"width":1920,"height":1080,"format":"jpg",
            "taken_at":"2026-11-29T10:00:00","thumb_key":"photos/upload/x.thumb.jpg"}"#;
        let a: PhotoDto = serde_json::from_str(camel).unwrap();
        let b: PhotoDto = serde_json::from_str(snake).unwrap();
        assert_eq!(a, b, "camelCase 主命名 + snake_case alias 双收");
        assert_eq!(a.id, "p1");
        assert_eq!(a.file_size, Some(2048));
        assert_eq!(a.format.as_deref(), Some("jpg"));
        let minimal: PhotoDto = serde_json::from_str(r#"{"id":"p2"}"#).unwrap();
        assert!(minimal.object_key.is_none() && minimal.thumb_key.is_none());
    }

    /// 退避：429 优先 Retry-After 秒数（截断上限）；无秒数才指数起步。
    #[test]
    fn retry_delay_rate_limited_prefers_retry_after() {
        let e = VisionError::RateLimited {
            retry_after_secs: Some(30),
        };
        assert_eq!(
            retry_delay(1, &e),
            Some(Duration::from_secs(30)),
            "429 优先 Retry-After 秒数（04 §2.3）"
        );
        let big = VisionError::RateLimited {
            retry_after_secs: Some(9_999),
        };
        assert_eq!(
            retry_delay(1, &big),
            Some(Duration::from_secs(MAX_RETRY_AFTER_SECS)),
            "服务端异常大值截断（防挂死队列）"
        );
        let no_hint = VisionError::RateLimited {
            retry_after_secs: None,
        };
        assert_eq!(
            retry_delay(1, &no_hint),
            Some(Duration::from_millis(RETRY_BASE_MS))
        );
        assert_eq!(
            retry_delay(2, &no_hint),
            Some(Duration::from_millis(RETRY_BASE_MS * 2))
        );
    }

    /// 退避：指数翻倍+封顶、尝试耗尽给 None、可/不可重试分类。
    #[test]
    fn retry_delay_exponential_cap_and_giveup() {
        let e = VisionError::Internal(String::from("连接超时"));
        assert_eq!(retry_delay(1, &e), Some(Duration::from_millis(1_000)));
        assert_eq!(retry_delay(3, &e), Some(Duration::from_millis(4_000)));
        assert_eq!(
            retry_delay(4, &e),
            Some(Duration::from_millis(RETRY_MAX_MS)),
            "第 4 次重试即封顶 8s"
        );
        assert_eq!(
            retry_delay(MAX_UPLOAD_ATTEMPTS, &e),
            None,
            "尝试耗尽：None=不再重试（转 failed 终态）"
        );
        assert_eq!(retry_delay(MAX_UPLOAD_ATTEMPTS + 1, &e), None);
        let ext = VisionError::External {
            service: "storage".into(),
            message: "degraded".into(),
        };
        assert!(retry_delay(1, &ext).is_some(), "502 外部依赖可重试");
        for non_retryable in [
            VisionError::Validation(String::from("不支持")),
            VisionError::NotFound(String::from("x")),
            VisionError::Forbidden,
            VisionError::Unauthorized,
        ] {
            assert_eq!(
                retry_delay(1, &non_retryable),
                None,
                "{non_retryable:?} 不重试"
            );
        }
    }

    /// 抖动边界 0.75..1.25 倍 + NaN 不 panic；pseudo_roll 按 attempt 确定性落在 [0,1)。
    #[test]
    fn jitter_bounds_and_pseudo_roll_deterministic() {
        let base = Duration::from_millis(1_000);
        assert_eq!(
            jittered(base, 0.0),
            Duration::from_millis(750),
            "下界 0.75×"
        );
        assert_eq!(
            jittered(base, 0.5),
            Duration::from_millis(1_000),
            "中位不变"
        );
        assert_eq!(
            jittered(base, 1.0),
            Duration::from_millis(1_250),
            "上界 1.25×"
        );
        assert!(jittered(base, f64::NAN) <= base, "NaN 回落下界不 panic");
        assert!(jittered(base, -3.0) <= base, "越界回落不 panic");
        for attempt in 1..8u32 {
            let r = pseudo_roll(attempt);
            assert!((0.0..1.0).contains(&r), "roll 应在 [0,1)：{r}");
            assert_eq!(pseudo_roll(attempt), r, "同 attempt 稳定（可钉死）");
        }
    }

    // 注：读文件进度测试已随流式化删除（P1-2，run_upload 不再整读文件，
    // 进度=发送态）；覆盖见 `run_upload_streams_file_body_and_reports_progress`
    // 与 net 层 `file_raw_body_streams_chunks_and_reports_progress`（双口径）。

    /// 入队持久化：queued 行 + photo_ref=None + 会话登记（路径/图库恢复解析源）。
    #[tokio::test]
    async fn enqueue_persists_queued_row_and_session() {
        let pool = pool().await;
        let session = UploadSession::new();
        let task = UploadTask::new("D:/photos/a.jpg", Some("g1".into()));
        enqueue_upload_task(&pool, &task, &session).await.unwrap();
        let row = uploads::get_upload(&pool, &task.id)
            .await
            .unwrap()
            .expect("行应在");
        assert_eq!(row.status, "queued");
        assert_eq!(row.photo_ref, None, "enqueue 时服务端 photo 未产生");
        assert_eq!(row.attempts, 0);
        // 会话登记：恢复期路径解析源（db 行不含 file_path，缺口②）。
        assert_eq!(
            session.path_of(&task.id),
            Some(PathBuf::from("D:/photos/a.jpg"))
        );
        assert_eq!(session.gallery_of(&task.id).as_deref(), Some("g1"));
        // 预检会失败的任务同样可入队（失败登记见 run_upload）。
        let bad = UploadTask::new("D:/photos/a.txt", None);
        enqueue_upload_task(&pool, &bad, &session).await.unwrap();
        assert_eq!(
            uploads::list_by_status(&pool, "queued", 10)
                .await
                .unwrap()
                .len(),
            2
        );
        session.forget(&task.id);
        assert!(session.path_of(&task.id).is_none());
    }

    /// run_upload 本地预检拒（坏扩展名）：failed 终态 + attempts=1 + last_error，
    /// 不触网（无进度帧）；客户端构造零网络（connect 仅 URL 归一）。
    #[tokio::test]
    async fn run_upload_rejects_bad_extension_locally() {
        let pool = pool().await;
        let session = UploadSession::new();
        let client = VisionClient::connect("192.168.1.10")
            .await
            .expect("connect");
        let dir = tmp_dir("badext").await;
        let file = dir.join("a.txt");
        tokio::fs::write(&file, b"not an image").await.unwrap();
        let task = UploadTask::new(file.clone(), None);
        enqueue_upload_task(&pool, &task, &session).await.unwrap();
        let (_tx, rx) = watch::channel(RunnerControl::Run);
        let progresses = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&progresses);
        let outcome = run_upload(&client, &pool, &task, &rx, move |p| {
            sink.lock().unwrap().push(p)
        })
        .await;
        assert_eq!(
            outcome,
            UploadOutcome::Failed(String::from("不支持的图片扩展名: txt"))
        );
        let row = uploads::get_upload(&pool, &task.id)
            .await
            .unwrap()
            .expect("行应在");
        assert_eq!(row.status, "failed", "本地预检拒→failed 终态");
        assert_eq!(row.attempts, 1, "mark_attempt 登记一次");
        assert_eq!(row.last_error.as_deref(), Some("不支持的图片扩展名: txt"));
        assert!(
            progresses.lock().unwrap().is_empty(),
            "预检在读文件前拒，无进度帧"
        );
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    /// run_upload 控制通道：暂停=保留 queued 不动 attempts；取消=canceled 终态+登记。
    #[tokio::test]
    async fn run_upload_pause_keeps_queued_and_cancel_marks_canceled() {
        let pool = pool().await;
        let session = UploadSession::new();
        let client = VisionClient::connect("192.168.1.10")
            .await
            .expect("connect");
        let task = UploadTask::new("D:/photos/a.jpg", None);
        enqueue_upload_task(&pool, &task, &session).await.unwrap();

        // 暂停：取消在途+保留 queued（尚未触网，attempts 不动——续传入口保留）。
        let (_tx_pause, rx_pause) = watch::channel(RunnerControl::Pause);
        assert_eq!(
            run_upload(&client, &pool, &task, &rx_pause, |_| {}).await,
            UploadOutcome::Paused
        );
        let row = uploads::get_upload(&pool, &task.id).await.unwrap().unwrap();
        assert_eq!(row.status, "queued", "暂停保留 queued 可续传");
        assert_eq!(row.attempts, 0);

        // 取消：canceled 终态 + attempts+1 + last_error=已取消（恢复期随终态清扫）。
        let (_tx_cancel, rx_cancel) = watch::channel(RunnerControl::Cancel);
        assert_eq!(
            run_upload(&client, &pool, &task, &rx_cancel, |_| {}).await,
            UploadOutcome::Canceled
        );
        let row2 = uploads::get_upload(&pool, &task.id).await.unwrap().unwrap();
        assert_eq!(row2.status, "canceled");
        assert_eq!(row2.attempts, 1);
        assert_eq!(row2.last_error.as_deref(), Some("已取消"));
    }

    /// 崩溃恢复：终态清扫出队+forget；queued/failed 续传（attempts 延续=整文件重传）；
    /// 无会话路径行计 unresolved（跨进程会话丢失，需调用方补 remember）。
    #[tokio::test]
    async fn recover_queue_cleans_terminal_and_resumes_pending() {
        let pool = pool().await;
        let session = UploadSession::new();
        uploads::enqueue_upload(&pool, "u-queued", None, "D:/p/a.jpg")
            .await
            .unwrap();
        uploads::enqueue_upload(&pool, "u-failed", None, "D:/p/b.png")
            .await
            .unwrap();
        uploads::enqueue_upload(&pool, "u-done", None, "D:/p/c.jpg")
            .await
            .unwrap();
        uploads::enqueue_upload(&pool, "u-canceled", None, "D:/p/d.jpg")
            .await
            .unwrap();
        uploads::transition_upload(&pool, "u-failed", "failed")
            .await
            .unwrap();
        uploads::mark_attempt(&pool, "u-failed", "连接超时")
            .await
            .unwrap();
        uploads::transition_upload(&pool, "u-done", "done")
            .await
            .unwrap();
        uploads::transition_upload(&pool, "u-canceled", "canceled")
            .await
            .unwrap();
        session.remember("u-queued", Path::new("D:/p/a.jpg"), Some("g1".into()));
        session.remember("u-failed", Path::new("D:/p/b.png"), None);
        session.remember("u-canceled", Path::new("D:/p/d.jpg"), None);

        let report = recover_queue(&pool, &session, RECOVER_SCAN_LIMIT)
            .await
            .unwrap();
        assert_eq!(report.removed_terminal, 2, "done/canceled 出队");
        assert!(uploads::get_upload(&pool, "u-done")
            .await
            .unwrap()
            .is_none());
        assert!(uploads::get_upload(&pool, "u-canceled")
            .await
            .unwrap()
            .is_none());
        assert!(session.path_of("u-canceled").is_none(), "终态随行 forget");
        assert_eq!(report.resumed.len(), 2, "queued/failed 可续传");
        assert_eq!(report.unresolved, 0);
        let resumed_failed = report
            .resumed
            .iter()
            .find(|t| t.id == "u-failed")
            .expect("failed 行应续传");
        assert_eq!(resumed_failed.status, UploadStatus::Failed);
        assert_eq!(
            resumed_failed.attempts, 1,
            "attempts 延续（续传=整文件重传计数）"
        );
        assert_eq!(resumed_failed.last_error.as_deref(), Some("连接超时"));
        assert_eq!(resumed_failed.filename, "b.png");
        let resumed_queued = report
            .resumed
            .iter()
            .find(|t| t.id == "u-queued")
            .expect("queued 行应续传");
        assert_eq!(
            resumed_queued.gallery_id.as_deref(),
            Some("g1"),
            "galleryId 会话补偿（db 无此列，缺口②）"
        );

        // 无会话路径的 queued 行：计 unresolved（调用方补 remember 后再恢复）。
        uploads::enqueue_upload(&pool, "u-orphan", None, "D:/p/e.jpg")
            .await
            .unwrap();
        let report2 = recover_queue(&pool, &session, RECOVER_SCAN_LIMIT)
            .await
            .unwrap();
        assert_eq!(report2.resumed.len(), 2, "有路径行继续可续传");
        assert_eq!(report2.unresolved, 1, "orphan 行无会话路径");
    }

    /// HEIC 接线：非 HEIC 不登记；heic 原图转码不可用（非 ftyp 字节容器自检失败 →
    /// try_make_jpeg_preview=None）→ 降级跳过；原图不可读同样降级（不连坐上传成功态）。
    #[tokio::test]
    async fn heic_wiring_not_heic_and_degraded_skip() {
        let client = VisionClient::connect("192.168.1.10")
            .await
            .expect("connect");
        assert!(is_heic_format(Some("heic")));
        assert!(is_heic_format(Some("HEIF")));
        assert!(!is_heic_format(Some("jpg")));
        assert!(!is_heic_format(None));

        let dir = tmp_dir("heic").await;
        let p_jpg: PhotoDto = serde_json::from_str(r#"{"id":"p1","format":"jpg"}"#).unwrap();
        let jpg_file = dir.join("a.jpg");
        tokio::fs::write(&jpg_file, b"\xFF\xD8\xFF\xE0rest")
            .await
            .unwrap();
        assert_eq!(
            register_heic_thumb_source(&client, &p_jpg, &jpg_file)
                .await
                .unwrap(),
            ThumbSourceOutcome::NotHeic,
            "非 HEIC 原图不登记（零网络）"
        );

        let p_heic: PhotoDto = serde_json::from_str(r#"{"id":"p2","format":"heic"}"#).unwrap();
        let fake = dir.join("fake.heic");
        tokio::fs::write(&fake, vec![0u8; 64]).await.unwrap();
        assert_eq!(
            register_heic_thumb_source(&client, &p_heic, &fake)
                .await
                .unwrap(),
            ThumbSourceOutcome::SkippedDegraded,
            "容器自检失败 → None → 降级跳过（禁虚假承诺）"
        );

        let missing = dir.join("gone.heic");
        assert_eq!(
            register_heic_thumb_source(&client, &p_heic, &missing)
                .await
                .unwrap(),
            ThumbSourceOutcome::SkippedDegraded,
            "原图不可读：降级跳过（不连坐）"
        );
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    /// 续传预算总量语义（D19 回归）：db attempts 延续进 run_upload 本地 attempt——
    /// 恢复的 task 历史尝试已累计到 MAX（预算耗尽）时，首次可重试失败（500）即转
    /// failed 终态，不再获得全新 5 次重试预算：mockito mock 恰 1 次（零重试往返），
    /// db attempts 只再记 1 次。全新 task（attempts=0）行为不变由其余用例覆盖。
    #[tokio::test]
    async fn run_upload_carries_attempt_budget_from_task() {
        let pool = pool().await;
        let session = UploadSession::new();
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/vision/upload")
            .match_query(mockito::Matcher::Any)
            .with_status(500)
            .expect(1)
            .create_async()
            .await;
        let client = VisionClient::connect(server.url().as_str())
            .await
            .expect("client");
        // Host 信封 Bearer（user 信息非上传链路必需，传 None）。
        client
            .tokens()
            .apply(String::from("at-test"), None, 3600, None)
            .await;
        let dir = tmp_dir("budget").await;
        let file = dir.join("a.jpg");
        tokio::fs::write(&file, b"\xFF\xD8\xFF\xE0rest")
            .await
            .unwrap();
        let mut task = UploadTask::new(file.clone(), None);
        enqueue_upload_task(&pool, &task, &session).await.unwrap();
        // 模拟恢复态：历史 5 次尝试已耗尽（跨进程重启后恢复的 failed 行）。
        for _ in 0..MAX_UPLOAD_ATTEMPTS {
            uploads::mark_attempt(&pool, &task.id, "历史失败")
                .await
                .unwrap();
        }
        task.attempts = MAX_UPLOAD_ATTEMPTS;
        let (_tx, rx) = watch::channel(RunnerControl::Run);
        let outcome = run_upload(&client, &pool, &task, &rx, |_| {}).await;
        assert!(
            matches!(outcome, UploadOutcome::Failed(_)),
            "预算耗尽：首次 500 即 failed 终态"
        );
        let row = uploads::get_upload(&pool, &task.id)
            .await
            .unwrap()
            .expect("行应在");
        assert_eq!(row.status, "failed");
        assert_eq!(
            row.attempts,
            MAX_UPLOAD_ATTEMPTS as i64 + 1,
            "仅再记 1 次（无重试往返：attempt 从 task.attempts 起步即 ≥MAX）"
        );
        m.assert_async().await;
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    /// P1-2 流式上传端到端：文件经 net `RawBody::File` 分块流转发（禁整读进堆），
    /// mockito 收完整字节 + content-type 头；进度帧=已送字节/总字节（末帧=读完、
    /// 单调不减、200KB/64KB=4 帧、attempt=1）；done → db 行出队清、回 Photo 实体。
    #[tokio::test]
    async fn run_upload_streams_file_body_and_reports_progress() {
        let pool = pool().await;
        let session = UploadSession::new();
        let payload = vec![7u8; 200_000];
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/vision/upload")
            .match_query(mockito::Matcher::Any)
            .match_header("content-type", "application/octet-stream")
            .match_body(payload.clone())
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{"code":"ok","message":"","traceId":"t_u","data":{"id":"p_stream","format":"jpg"}}"#,
            )
            .create_async()
            .await;
        let client = VisionClient::connect(server.url().as_str())
            .await
            .expect("client");
        // Host 信封 Bearer（user 信息非上传链路必需，传 None）。
        client
            .tokens()
            .apply(String::from("at-test"), None, 3600, None)
            .await;
        let dir = tmp_dir("stream").await;
        let file = dir.join("big.jpg");
        tokio::fs::write(&file, &payload).await.unwrap();
        let task = UploadTask::new(file.clone(), None);
        enqueue_upload_task(&pool, &task, &session).await.unwrap();
        let (_tx, rx) = watch::channel(RunnerControl::Run);
        let progress = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&progress);
        let outcome = run_upload(&client, &pool, &task, &rx, move |p| {
            sink.lock().unwrap().push(p);
        })
        .await;
        match outcome {
            UploadOutcome::Done(photo) => assert_eq!(photo.id, "p_stream"),
            other => panic!("应 Done，实为 {other:?}"),
        }
        m.assert_async().await;
        assert!(
            uploads::get_upload(&pool, &task.id)
                .await
                .unwrap()
                .is_none(),
            "done 即出队"
        );
        {
            let frames = progress.lock().unwrap();
            assert_eq!(frames.len(), 4, "200KB/64KB=4 帧（末帧 4096 不齐）");
            let last = frames.last().expect("应有帧");
            assert_eq!(last.bytes_done, 200_000, "末帧=读完");
            assert_eq!(last.bytes_total, 200_000, "总字节取自 metadata");
            assert!(frames.iter().all(|p| p.attempt == 1), "attempt 从 1 起");
            assert!(
                frames
                    .windows(2)
                    .all(|w| w[0].bytes_done <= w[1].bytes_done),
                "进度帧单调不减: {frames:?}"
            );
        }
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}
