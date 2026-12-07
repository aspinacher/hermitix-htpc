// vision upload engine (rule-22 split)
#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::client::{VisionClient, VisionError};
#[allow(unused_imports)]
use crate::db::uploads;
#[allow(unused_imports)]
use crate::heic;
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::collections::HashMap;
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::sync::Mutex;
#[allow(unused_imports)]
use tokio::sync::watch;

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
