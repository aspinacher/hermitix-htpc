// app vision page chains (rule-22 split)
#[allow(unused_imports)]
use super::browse::*;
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

/// 当前筛选 id（批量操作目标；None=未选）。
pub fn current_filter_id(shared: &BridgeShared) -> Option<String> {
    shared
        .filter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|filter| filter.id.clone())
}

/// M7-f：会话态 → UI 事件（进度/标题/当前张 id 与缩略图路径；路径来自 thumb 缓存表）。
pub fn slideshow_state_event(
    shared: &BridgeShared,
    session: &vision_slideshow::SlideshowSession,
) -> VisionEvent {
    let (photo_id, thumb_path) = session
        .current()
        .map(|slide| {
            (
                slide.photo_id.clone(),
                shared
                    .thumb_paths
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&slide.photo_id)
                    .cloned(),
            )
        })
        .unwrap_or_else(|| (String::new(), None));
    VisionEvent::SlideshowState {
        playing: session.state() == vision_slideshow::SlideshowState::Playing,
        index: session.index(),
        total: session.total(),
        caption: session.slide_caption().map(str::to_string),
        progress: session.progress(),
        photo_id,
        thumb_path,
    }
}

/// 一页事件序列：域缓存优先读 → UI 投影（PageLoaded）→ 在途缩略图下载
/// （ThumbReady 逐个回传；失败的磁贴留 caption，查看器仍可用原图）。
pub async fn page_events(
    shared: &BridgeShared,
    client: &VisionClient,
    pool: &SqlitePool,
    appended: bool,
) -> Vec<VisionEvent> {
    let offset = if appended {
        *shared.offset.lock().unwrap()
    } else {
        0
    };
    // 筛选态=服务端直读（缓存 list_timeline 无筛选参数，T-VIS-03：query 语义归
    // 服务端）；无筛选=缓存优先（timeline_page 本地先行、冷缓存回源一次）。
    // 两路都产 (UI 行, 缩略图键) 平行表——缩略图键仅 brief/DTO 有，UI 行不持有。
    let filter = shared.filter.lock().unwrap().clone();
    let (items, thumb_keys) = match filter {
        Some(filter) => match filtered_page(client, pool, &filter, offset).await {
            Ok(pair) => pair,
            Err(error) => {
                return vec![failed(
                    if appended { "加载更多" } else { "刷新" },
                    &error.user_message(),
                )];
            }
        },
        None => match timeline::timeline_page(
            client,
            pool,
            &timeline::TimelineFilter::default(),
            PAGE_LIMIT,
            offset,
        )
        .await
        {
            Ok(rows) => {
                let keys = rows.iter().map(|row| row.thumb_key.clone()).collect();
                (brief_items(&rows), keys)
            }
            Err(error) => {
                return vec![failed(
                    if appended { "加载更多" } else { "刷新" },
                    &error.user_message(),
                )];
            }
        },
    };
    // offset 推进 = 本次实取行数（服务端无 total；短批时 UI 侧终止判据生效）。
    *shared.offset.lock().unwrap() = offset + items.len() as i64;
    remember_items(shared, &items);
    let mut events = vec![VisionEvent::PageLoaded {
        items: items.clone(),
        appended,
    }];
    let Ok(engine) = ensure_engine(shared).await else {
        events.push(failed("刷新", "下载引擎初始化失败（缩略图不可用）"));
        return events;
    };
    for (item, thumb_key) in items.into_iter().zip(thumb_keys) {
        let photo_id = item.id;
        let Some(_key) = thumb_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
        else {
            continue; // 无缩略图键：磁贴留 caption（原图仍可查看，D22 回落语义）。
        };
        {
            let mut inflight = shared.inflight.lock().unwrap();
            if !inflight.insert(photo_id.clone()) {
                continue; // 在途/已下：防重复
            }
        }
        let Some(file_name) = hermitix_ui::vision::thumb_file_name(&photo_id) else {
            continue;
        };
        let dest = shared.cache_dir.join("thumbs").join(file_name);
        let id = match viewer::submit_byte_download(client, &engine, &photo_id, &dest, false, None)
            .await
        {
            Ok(id) => id,
            Err(error) => {
                events.push(failed("刷新", &error.user_message()));
                continue;
            }
        };
        match wait_download(&engine, id).await {
            Ok(()) => {
                let path = dest.to_string_lossy().to_string();
                shared
                    .thumb_paths
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(photo_id.clone(), path.clone());
                events.push(VisionEvent::ThumbReady { id: photo_id, path });
            }
            Err(message) => events.push(failed("刷新", &message)),
        }
    }
    events
}

/// 查看器：详情（即时）→ 原图字节（B1 引擎落盘后回传路径；解码由 UI 侧
/// gdk 内容嗅探）。原图 dest 扩展名归一小写仅作人读后缀。
pub async fn open_photo(
    shared: &BridgeShared,
    client: &VisionClient,
    id: &str,
    label: &'static str,
) -> Vec<VisionEvent> {
    let detail = match viewer::fetch_detail(client, id).await {
        Ok(detail) => detail,
        Err(error) => return vec![failed(label, &error.user_message())],
    };
    let photo = &detail.photo;
    let view = PhotoDetailView {
        id: photo.id.clone(),
        taken_at: photo.taken_at.clone(),
        dimensions: match (photo.width, photo.height) {
            (Some(w), Some(h)) => Some(format!("{w}×{h}")),
            _ => None,
        },
        format: photo.format.clone(),
        categories: detail
            .categories
            .iter()
            .map(|category| {
                category
                    .name
                    .clone()
                    .unwrap_or_else(|| "未命名分类".to_string())
            })
            .collect(),
        annotations: detail.annotations.len(),
    };
    let mut events = vec![VisionEvent::DetailReady { detail: view }];
    let Ok(engine) = ensure_engine(shared).await else {
        events.push(failed(label, "下载引擎初始化失败"));
        return events;
    };
    let Some(file_name) = hermitix_ui::vision::original_file_name(id, photo.format.as_deref())
    else {
        events.push(failed(label, "照片 id 含非法路径字符"));
        return events;
    };
    let dest = shared.cache_dir.join("originals").join(file_name);
    match viewer::submit_byte_download(client, &engine, id, &dest, true, None).await {
        Ok(task) => match wait_download(&engine, task).await {
            Ok(()) => events.push(VisionEvent::OriginalReady {
                path: dest.to_string_lossy().to_string(),
            }),
            Err(message) => events.push(failed(label, &message)),
        },
        Err(error) => events.push(failed(label, &error.user_message())),
    }
    events
}

/// 下载等待（单任务）：Done → Ok；Failed/超时 → Err(message)。超时即取消
/// （防泄漏任务句柄；Failed 为终态无需取消）。
pub async fn wait_download(engine: &DownloadEngine, id: DownloadId) -> Result<(), String> {
    let deadline = Instant::now() + DOWNLOAD_TIMEOUT;
    loop {
        match engine.status(id).await {
            Some(progress) => match progress.state {
                DownloadState::Done => return Ok(()),
                DownloadState::Failed(message) => return Err(format!("下载失败：{message}")),
                _ => {}
            },
            None => return Err(String::from("下载任务丢失（引擎状态异常）")),
        }
        if Instant::now() >= deadline {
            let _ = engine.cancel(id).await;
            return Err(String::from("下载超时（照片较大或网络不佳，请重试）"));
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// vision.db 每进程一次：建 cache 目录 → 直连文件（create_if_missing）→ 迁移。
pub async fn ensure_pool(shared: &BridgeShared) -> Result<SqlitePool, String> {
    shared
        .pool
        .get_or_try_init(|| async {
            tokio::fs::create_dir_all(&shared.cache_dir)
                .await
                .map_err(|error| format!("创建缓存目录失败：{error}"))?;
            let pool = db::connect_file(&shared.cache_dir.join("vision.db"))
                .await
                .map_err(|error| format!("连接 vision.db 失败：{error}"))?;
            db::run_migrations(&pool)
                .await
                .map_err(|error| format!("vision.db 迁移失败：{error}"))?;
            Ok(pool)
        })
        .await
        .cloned()
}

/// 下载引擎每进程一次（0=不限速；[network] bandwidth_limit_kbps 归网络配置批）。
pub async fn ensure_engine(shared: &BridgeShared) -> Result<Arc<DownloadEngine>, String> {
    shared
        .engine
        .get_or_try_init(|| async {
            DownloadEngine::new(0)
                .map(Arc::new)
                .map_err(|error| format!("下载引擎初始化失败：{error}"))
        })
        .await
        .cloned()
}
