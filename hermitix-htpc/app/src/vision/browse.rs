// app vision browse+upload (rule-22 split)
#[allow(unused_imports)]
use super::dispatch::*;
#[allow(unused_imports)]
use super::shared::*;
#[allow(unused_imports)]
use chrono::Utc;
#[allow(unused_imports)]
use hermitix_core::config::ConfigStore;
#[allow(unused_imports)]
use hermitix_core::profile::Profile;
#[allow(unused_imports)]
use hermitix_net::download::{DownloadEngine, DownloadId, DownloadState};
#[allow(unused_imports)]
use hermitix_net::Queue;
#[allow(unused_imports)]
use hermitix_ui::vision::{
    BrowseRow, FilterKind, PhotoDetailView, PhotoItem, TrashRowView, ViewMode, VisionEvent,
    VisionPageContext, VisionRequest, VisionRequestFn,
};
#[allow(unused_imports)]
use hermitix_vision::albums as vision_albums;
#[allow(unused_imports)]
use hermitix_vision::categories as vision_categories;
#[allow(unused_imports)]
use hermitix_vision::client::VisionClient;
#[allow(unused_imports)]
use hermitix_vision::db;
#[allow(unused_imports)]
use hermitix_vision::{slideshow as vision_slideshow, timeline, trash, upload, viewer, SqlitePool};
#[allow(unused_imports)]
use std::cell::RefCell;
#[allow(unused_imports)]
use std::collections::HashSet;
#[allow(unused_imports)]
use std::path::PathBuf;
#[allow(unused_imports)]
use std::rc::Rc;
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};
#[allow(unused_imports)]
use std::time::{Duration, Instant};
#[allow(unused_imports)]
use tokio::sync::OnceCell;

/// PhotoBrief → UI 投影（无筛选路径用）。
pub fn brief_items(rows: &[db::photos::PhotoBrief]) -> Vec<PhotoItem> {
    rows.iter()
        .map(|row| PhotoItem {
            id: row.id.clone(),
            taken_at: row.taken_at.clone(),
            favorite: row.favorite,
        })
        .collect()
}

/// 照片 id 表登记（StartSlideshow 快照源；PageLoaded 同源维护）。
pub fn remember_items(shared: &BridgeShared, items: &[PhotoItem]) {
    *shared.items.lock().unwrap_or_else(|e| e.into_inner()) =
        items.iter().map(|item| item.id.clone()).collect();
}

/// 筛选页服务端直读（fetch_page + project_page 缓存镜像 + DTO 投影；不读本地
/// 无筛选能力的 list_timeline）。返回 (UI 行, 缩略图键) 平行表。
pub async fn filtered_page(
    client: &VisionClient,
    pool: &SqlitePool,
    filter: &VisionFilter,
    offset: i64,
) -> Result<(Vec<PhotoItem>, Vec<Option<String>>), hermitix_vision::client::VisionError> {
    let domain_filter = timeline::TimelineFilter {
        gallery_id: match filter.kind {
            FilterKind::Album => Some(filter.id.as_str()),
            FilterKind::Category | FilterKind::Tag => None,
        },
        category_id: match filter.kind {
            FilterKind::Category => Some(filter.id.as_str()),
            FilterKind::Album | FilterKind::Tag => None,
        },
        ..timeline::TimelineFilter::default()
    };
    let page = timeline::fetch_page(client, &domain_filter, PAGE_LIMIT, offset).await?;
    timeline::project_page(pool, &page).await?;
    let keys = page.items.iter().map(|dto| dto.thumb_key.clone()).collect();
    let items = page
        .items
        .iter()
        .map(|dto| PhotoItem {
            id: dto.id.clone(),
            taken_at: dto.taken_at.clone(),
            // DTO 无 favorite 列（本地置顶列，服务端不承载）——筛选态一律 false，
            // 置顶语义只在无筛选缓存读呈现（本地列投影）。
            favorite: false,
        })
        .collect();
    Ok((items, keys))
}

/// 浏览清单（相册/分类）：本地缓存优先，空才回源同步（sync=服务端拉全量 + 落缓存
/// 镜像），再读本地投影——读侧编排同 timeline_page 口径。
pub async fn browse(
    shared: &BridgeShared,
    client: &VisionClient,
    pool: &SqlitePool,
    mode: ViewMode,
) -> Vec<VisionEvent> {
    let _ = shared;
    match mode {
        ViewMode::Albums => {
            let mut rows = vision_albums::local_albums(pool).await;
            let cold = matches!(&rows, Ok(list) if list.is_empty());
            if cold {
                match vision_albums::sync_albums(client, pool).await {
                    Ok(_) => rows = vision_albums::local_albums(pool).await,
                    Err(error) => return vec![failed("浏览相册", &error.user_message())],
                }
            }
            match rows {
                Ok(rows) => vec![VisionEvent::AlbumsLoaded {
                    rows: rows
                        .iter()
                        .map(|row| BrowseRow {
                            id: row.id.clone(),
                            name: row.name.clone(),
                            count: None,
                        })
                        .collect(),
                }],
                Err(error) => vec![failed("浏览相册", &error.user_message())],
            }
        }
        ViewMode::Categories => {
            let mut rows = vision_categories::local_categories(pool).await;
            let cold = matches!(&rows, Ok(list) if list.is_empty());
            if cold {
                match vision_categories::sync_categories(client, pool).await {
                    Ok(_) => rows = vision_categories::local_categories(pool).await,
                    Err(error) => return vec![failed("浏览分类", &error.user_message())],
                }
            }
            match rows {
                Ok(rows) => vec![VisionEvent::CategoriesLoaded {
                    rows: rows
                        .iter()
                        .map(|row| BrowseRow {
                            id: row.id.clone(),
                            name: row.name.clone(),
                            // 本地行无计数列（DTO 才有 photo_count）——None=计数未同步，
                            // UI 不编造数字。
                            count: None,
                        })
                        .collect(),
                }],
                Err(error) => vec![failed("浏览分类", &error.user_message())],
            }
        }
        ViewMode::Timeline | ViewMode::Trash => Vec::new(),
        // 标签清单由 LoadGalleryTags 请求直接产出（browse 事件序列不承载；空序列=无追加）。
        ViewMode::Tags => Vec::new(),
        // 放映态无 browse 事件序列（面板常驻；兜底空序列）。
        ViewMode::Slideshow => Vec::new(),
    }
}

/// 即时上传（v1：无队列持久化/恢复——UploadSession 队列编排留后续批）：
/// UploadTask::new（id=UUID、status=queued）→ run_upload（本地预检→流式 raw
/// POST→终态；控制通道恒 Run）→ 三态事件。UI 侧收到 Done 自行 Refresh。
pub async fn upload_file(
    shared: &BridgeShared,
    client: &VisionClient,
    pool: &SqlitePool,
    path: &str,
) -> Vec<VisionEvent> {
    let name = hermitix_ui::vision::upload_name(path);
    let task = upload::UploadTask::new(std::path::PathBuf::from(path), None);
    let (_control_tx, control_rx) = tokio::sync::watch::channel(upload::RunnerControl::Run);
    let mut events = vec![VisionEvent::UploadStarted { name: name.clone() }];
    let outcome = upload::run_upload(client, pool, &task, &control_rx, |_progress| {}).await;
    match outcome {
        upload::UploadOutcome::Done(photo) => events.push(VisionEvent::UploadDone {
            name,
            photo_id: photo.id,
        }),
        upload::UploadOutcome::Failed(message) => {
            events.push(VisionEvent::UploadFailed { name, message })
        }
        upload::UploadOutcome::Canceled => events.push(VisionEvent::UploadFailed {
            name,
            message: "上传已取消".to_string(),
        }),
        upload::UploadOutcome::Paused => events.push(VisionEvent::UploadFailed {
            name,
            message: "上传被暂停（v1 无暂停入口，异常态显式失败）".to_string(),
        }),
    }
    let _ = shared;
    events
}

/// 批量失败明细摘要（前 5 条「短id: 原因」，超出计「等 N 条」；全成功=空串）。
pub fn batch_failure_details(summary: &vision_albums::BatchSummary) -> String {
    let bad: Vec<&vision_albums::BatchOutcome> =
        summary.outcomes.iter().filter(|o| !o.is_ok()).collect();
    if bad.is_empty() {
        return String::new();
    }
    let mut parts: Vec<String> = bad
        .iter()
        .take(5)
        .map(|o| {
            let short = o.photo_id.chars().take(6).collect::<String>();
            let msg = o
                .error
                .as_ref()
                .map(|e| e.user_message())
                .unwrap_or_else(|| "未知错误".to_string());
            format!("{short}: {msg}")
        })
        .collect();
    if bad.len() > 5 {
        parts.push(format!("等 {} 条", bad.len()));
    }
    parts.join("；")
}
pub fn failed(request: &str, message: &str) -> VisionEvent {
    VisionEvent::Failed {
        request: request.to_string(),
        message: message.to_string(),
    }
}
