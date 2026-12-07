//! 图片域时间线桥（2026-12-05 图片域 UI 首批：VIS-01/02/VIS-11 只读）。
//!
//! 纪律（02 §5/R5）：app 零业务逻辑——网络执行收敛在本桥借用的 tokio runtime
//! （登录桥 worker 池）+ hermitix-vision 域函数之上；hermitix_ui::vision 只做
//! 网格呈现、磁贴换图与结果反馈，零网络直连。
//!
//! 会话共享（D-C-01）：每请求从会话槽克隆 AuthAdapter 令牌库，经
//! VisionClient::connect_with_tokens 构造客户端——与登录会话共用同一快照源；
//! net 401 单飞刷新同源生效。未配置服务端地址/未登录均**显式失败**（禁默认
//! 地址兜底、禁 401 空转）。
//!
//! 读侧编排（域 timeline_page 缓存优先：本地该页非空直读、冷缓存回源一次、
//! 缓存热但该页空=末页之后不回源 T-VIS-03）；缩略图/原图字节走 B1 全域唯一
//! 下载引擎（presign JSON TTL 900s→DownloadTask Interactive；禁把 presign URL
//! 直接喂 UI 控件——TTL 过期即裂图），落 <profile>/cache/vision/{thumbs,originals}。
//! 翻页=offset 由本桥维护（服务端无 total，短批终止判据在 UI 侧，T-VIS-03）。

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::OnceCell;

use chrono::Utc;

use hermitix_core::config::ConfigStore;
use hermitix_core::profile::Profile;
use hermitix_net::download::{DownloadEngine, DownloadId, DownloadState};
use hermitix_ui::vision::{
    BrowseRow, FilterKind, PhotoDetailView, PhotoItem, TrashRowView, ViewMode, VisionEvent,
    VisionPageContext, VisionRequest, VisionRequestFn,
};
use hermitix_vision::albums as vision_albums;
use hermitix_vision::categories as vision_categories;
use hermitix_vision::client::VisionClient;
use hermitix_vision::db;
use hermitix_vision::{slideshow as vision_slideshow, timeline, trash, upload, viewer, SqlitePool};

/// 回收站单页 limit（本地镜像读；保留期 30 天窗口有界，200 覆盖常规存量）。
const TRASH_PAGE_LIMIT: i64 = 200;

/// 单页 limit（契约默认 60；值单一事实源在域 timeline::DEFAULT_LIMIT——本常量
/// 仅作 offset 推进与短路判据的客户端基础设施口径）。
const PAGE_LIMIT: i64 = timeline::DEFAULT_LIMIT;

/// 缩略图/原图下载轮询间隔与总时限（客户端基础设施常量，同 reader 桥定位——
/// 超时策略非业务配置；presign TTL 900s 下 300s 覆盖大原图弱网）。
const POLL_INTERVAL: Duration = Duration::from_millis(200);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

/// 跨 tokio 任务共享态（std Mutex 临界区极短且无 await 持锁）。
struct BridgeShared {
    /// 登录桥 runtime 句柄（spawned 任务由 worker 驱动，不占 GTK 主线程）。
    handle: tokio::runtime::Handle,
    /// 会话槽克隆（每请求快照令牌库）。
    session: crate::session::SessionSlot,
    /// vision.db 每进程一次（按 Profile cache 目录；SQLite 全缓存 carve-out）。
    pool: OnceCell<SqlitePool>,
    /// 下载引擎每进程一次（B1 全域唯一下载入口）。
    engine: OnceCell<Arc<DownloadEngine>>,
    cache_dir: PathBuf,
    /// 下一页 offset（本桥维护；Refresh 归零、LoadMore 递增）。
    offset: Mutex<i64>,
    /// 在途缩略图 id（防 LoadMore 追加与刷新竞态重复下载同一张）。
    inflight: Mutex<HashSet<String>>,
    /// 当前筛选（None=全量；有筛选=时间线走服务端直读，见 page_events 口径）。
    filter: Mutex<Option<VisionFilter>>,
    /// M7-f 放映会话（Some=放映中；顺序/计时/循环全归域 SlideshowSession）。
    slideshow: Mutex<Option<vision_slideshow::SlideshowSession>>,
    /// M7-g 放映配置槽（None=域默认；sanitize 归域，桥不解释）。
    slideshow_config: Mutex<Option<vision_slideshow::SlideshowConfig>>,
    /// 照片 id → 缩略图落盘路径（ThumbReady 同源登记；放映取图用）。
    thumb_paths: Mutex<std::collections::HashMap<String, String>>,
    /// 当前时间线照片 id 表（StartSlideshow 快照源；PageLoaded 同源维护）。
    items: Mutex<Vec<String>>,
}

/// 时间线筛选态（相册=galleryId / 分类=categoryId；label 仅存活在 SetFilter
/// 回合的 FilterApplied 事件里，桥内不存——避免存了不读的死字段）。
#[derive(Clone)]
struct VisionFilter {
    kind: FilterKind,
    id: String,
}

/// 组装 UI 图片上下文（与 media/reader/learn 桥同一组装层范式）。
pub fn context(
    login_bridge: &crate::session::LoginBridge,
    profile: &Profile,
    store: Rc<RefCell<ConfigStore>>,
) -> VisionPageContext {
    let shared = Arc::new(BridgeShared {
        handle: login_bridge.runtime_handle(),
        session: login_bridge.session_handle(),
        pool: OnceCell::new(),
        engine: OnceCell::new(),
        cache_dir: profile.dir().join("cache").join("vision"),
        offset: Mutex::new(0),
        inflight: Mutex::new(HashSet::new()),
        filter: Mutex::new(None),
        slideshow: Mutex::new(None),
        slideshow_config: Mutex::new(None),
        thumb_paths: Mutex::new(std::collections::HashMap::new()),
        items: Mutex::new(Vec::new()),
    });
    VisionPageContext {
        on_request: executor(Arc::clone(&shared), store),
    }
}

/// 请求执行器（注入 ui/vision.rs）：GTK 线程只做配置快照与通道投递；
/// 网络/引擎/域调用全部 spawn 到 tokio。
fn executor(shared: Arc<BridgeShared>, store: Rc<RefCell<ConfigStore>>) -> VisionRequestFn {
    Rc::new(
        move |request: VisionRequest, sender: async_channel::Sender<VisionEvent>| {
            // 服务端地址取当前配置快照（设置页改址即时生效）；None=未配置，
            // 同步直接失败反馈（禁默认地址兜底，反硬编码纪律）。
            let Some(server_url) = store.borrow().config().server_url.clone() else {
                let _ = sender.send_blocking(VisionEvent::Failed {
                    request: request_label(&request).to_string(),
                    message: "未配置服务端地址（请先在设置页配置）".to_string(),
                });
                return;
            };
            let shared = Arc::clone(&shared);
            let handle = shared.handle.clone();
            handle.spawn(async move {
                for event in handle_request(&shared, &server_url, request).await {
                    let _ = sender.send(event).await;
                }
            });
        },
    )
}

/// 请求名人读标签（失败反馈 "{label}失败：{message}" 的 label 源）。
fn request_label(request: &VisionRequest) -> &'static str {
    match request {
        VisionRequest::Refresh => "刷新",
        VisionRequest::LoadMore => "加载更多",
        VisionRequest::OpenPhoto { .. } => "打开照片",
        VisionRequest::BrowseAlbums => "浏览相册",
        VisionRequest::BrowseCategories => "浏览分类",
        VisionRequest::SetFilter { .. } => "筛选",
        VisionRequest::ClearFilter => "清除筛选",
        VisionRequest::UploadFile { .. } => "上传",
        VisionRequest::DeletePhoto { .. } => "删除",
        VisionRequest::BrowseTrash => "回收站",
        VisionRequest::RestorePhoto { .. } => "还原",
        VisionRequest::PurgeExpired => "清理",
        VisionRequest::CreateAlbum { .. } => "新建相册",
        VisionRequest::RenameAlbum { .. } => "重命名相册",
        VisionRequest::DeleteAlbum { .. } => "删除相册",
        VisionRequest::AddPhotoToAlbum { .. } => "加入相册",
        VisionRequest::RemovePhotoFromAlbum { .. } => "移出相册",
        VisionRequest::CreateCategory { .. } => "新建分类",
        VisionRequest::RenameCategory { .. } => "重命名分类",
        VisionRequest::DeleteCategory { .. } => "删除分类",
        VisionRequest::MarkPhotoCategory { .. } => "打标",
        VisionRequest::UnmarkPhotoCategory { .. } => "去标",
        VisionRequest::LoadGalleryTags { .. } => "浏览标签",
        VisionRequest::CreateGalleryTag { .. } => "新建标签",
        VisionRequest::DeleteGalleryTag { .. } => "删除标签",
        VisionRequest::AddPhotoTags { .. } => "打标签",
        VisionRequest::StartSlideshow => "开始放映",
        VisionRequest::SlideshowToggle => "放映切换",
        VisionRequest::SlideshowStep { .. } => "放映步进",
        VisionRequest::SlideshowStop => "退出放映",
        VisionRequest::SlideshowTick { .. } => "放映打点",
        VisionRequest::SlideshowConfig { .. } => "放映配置",
        VisionRequest::BatchAddToAlbum { .. } => "批量加入相册",
        VisionRequest::BatchRemoveFromAlbum { .. } => "批量移出相册",
        VisionRequest::BatchDeletePhotos { .. } => "批量删除",
    }
}

/// 单请求编排（tokio 上下文）：会话快照 → 客户端构造 → 分支执行。
async fn handle_request(
    shared: &BridgeShared,
    server_url: &str,
    request: VisionRequest,
) -> Vec<VisionEvent> {
    let label = request_label(&request);
    let tokens = {
        let guard = shared.session.lock().await;
        guard.as_ref().map(|adapter| adapter.tokens())
    };
    let Some(tokens) = tokens else {
        return vec![failed(label, "未登录（请先登录后加载照片）")];
    };
    let client = match VisionClient::connect_with_tokens(server_url, tokens).await {
        Ok(client) => client,
        Err(error) => return vec![failed(label, &error.user_message())],
    };
    let Ok(pool) = ensure_pool(shared).await else {
        return vec![failed(label, "vision.db 初始化失败")];
    };
    match request {
        VisionRequest::Refresh => {
            *shared.offset.lock().unwrap() = 0;
            page_events(shared, &client, &pool, false).await
        }
        VisionRequest::LoadMore => page_events(shared, &client, &pool, true).await,
        VisionRequest::OpenPhoto { id } => open_photo(shared, &client, &id, label).await,
        VisionRequest::BrowseAlbums => browse(shared, &client, &pool, ViewMode::Albums).await,
        VisionRequest::BrowseCategories => {
            browse(shared, &client, &pool, ViewMode::Categories).await
        }
        VisionRequest::SetFilter { kind, id, label } => {
            *shared.filter.lock().unwrap() = Some(VisionFilter {
                kind,
                id: id.clone(),
            });
            *shared.offset.lock().unwrap() = 0;
            let mut events = vec![VisionEvent::FilterApplied { kind, id, label }];
            events.extend(page_events(shared, &client, &pool, false).await);
            events
        }
        VisionRequest::ClearFilter => {
            *shared.filter.lock().unwrap() = None;
            *shared.offset.lock().unwrap() = 0;
            let mut events = vec![VisionEvent::FilterCleared];
            events.extend(page_events(shared, &client, &pool, false).await);
            events
        }
        VisionRequest::UploadFile { path } => upload_file(shared, &client, &pool, &path).await,
        VisionRequest::DeletePhoto { id } => match trash::delete_photo(&client, &pool, &id).await {
            Ok(outcome) => vec![VisionEvent::PhotoDeleted {
                id: outcome.photo_id,
            }],
            Err(error) => vec![failed("删除", &error.user_message())],
        },
        VisionRequest::BrowseTrash => match trash::list_trash(&pool, TRASH_PAGE_LIMIT, 0).await {
            Ok(entries) => vec![VisionEvent::TrashLoaded {
                rows: entries
                    .iter()
                    .map(|entry| TrashRowView {
                        id: entry.photo.id.clone(),
                        deleted_at: entry.photo.deleted_at.clone(),
                        days_remaining: entry.days_remaining,
                        expiring_soon: entry.expiring_soon,
                    })
                    .collect(),
            }],
            Err(error) => vec![failed("回收站", &error.user_message())],
        },
        VisionRequest::RestorePhoto { id } => {
            match trash::restore_photo(&pool, &id).await {
                Ok(_) => vec![VisionEvent::PhotoRestored {
                    id,
                    // D-VIS-01 降级文案原样透传（域常量单一事实源，UI 禁改写）。
                    notice: trash::METADATA_ONLY_RESTORE_NOTICE.to_string(),
                }],
                Err(error) => vec![failed("还原", &error.user_message())],
            }
        }
        VisionRequest::PurgeExpired => match trash::purge_expired_now(&pool, Utc::now()).await {
            Ok(count) => vec![VisionEvent::PurgeDone { count }],
            Err(error) => vec![failed("清理", &error.user_message())],
        },
        // —— M7-a 相册批（域函数：服务端先行 + 同事务镜像；桥只编排）——
        VisionRequest::CreateAlbum { name } => {
            match vision_albums::create_album(&client, &pool, &name).await {
                Ok(_) => vec![VisionEvent::AlbumMutated {
                    op: "新建相册".to_string(),
                }],
                Err(error) => vec![failed("新建相册", &error.user_message())],
            }
        }
        VisionRequest::RenameAlbum { id, name } => {
            match vision_albums::rename_album(&client, &pool, &id, &name).await {
                Ok(_) => vec![VisionEvent::AlbumMutated {
                    op: "重命名相册".to_string(),
                }],
                Err(error) => vec![failed("重命名相册", &error.user_message())],
            }
        }
        VisionRequest::DeleteAlbum { id } => {
            match vision_albums::delete_album(&client, &pool, &id).await {
                Ok(_) => vec![VisionEvent::AlbumMutated {
                    op: "删除相册".to_string(),
                }],
                Err(error) => vec![failed("删除相册", &error.user_message())],
            }
        }
        VisionRequest::AddPhotoToAlbum { album_id, photo_id } => {
            match vision_albums::add_album_photo(&client, &pool, &album_id, &photo_id).await {
                Ok(_) => vec![VisionEvent::AlbumMembershipChanged {
                    album_id,
                    photo_id,
                    added: true,
                }],
                Err(error) => vec![failed("加入相册", &error.user_message())],
            }
        }
        VisionRequest::RemovePhotoFromAlbum { album_id, photo_id } => {
            match vision_albums::remove_album_photo(&client, &pool, &album_id, &photo_id).await {
                Ok(_) => vec![VisionEvent::AlbumMembershipChanged {
                    album_id,
                    photo_id,
                    added: false,
                }],
                Err(error) => vec![failed("移出相册", &error.user_message())],
            }
        }
        // —— M7-d 分类批（域函数：服务端先行 + 同事务镜像；桥只编排）——
        VisionRequest::CreateCategory { name } => {
            match vision_categories::create_category(&client, &pool, &name, None).await {
                Ok(_) => vec![VisionEvent::CategoryMutated {
                    op: "新建分类".to_string(),
                }],
                Err(error) => vec![failed("新建分类", &error.user_message())],
            }
        }
        VisionRequest::RenameCategory { id, name } => {
            match vision_categories::update_category(&client, &pool, &id, Some(&name), None).await {
                Ok(_) => vec![VisionEvent::CategoryMutated {
                    op: "重命名分类".to_string(),
                }],
                Err(error) => vec![failed("重命名分类", &error.user_message())],
            }
        }
        VisionRequest::DeleteCategory { id } => {
            match vision_categories::delete_category(&client, &pool, &id).await {
                Ok(_) => vec![VisionEvent::CategoryMutated {
                    op: "删除分类".to_string(),
                }],
                Err(error) => vec![failed("删除分类", &error.user_message())],
            }
        }
        VisionRequest::MarkPhotoCategory {
            category_id,
            photo_id,
        } => match vision_categories::mark_category_photos(
            &client,
            &pool,
            &category_id,
            std::slice::from_ref(&photo_id),
        )
        .await
        {
            Ok(_) => vec![VisionEvent::PhotoCategoryChanged {
                category_id,
                photo_id,
                marked: true,
            }],
            Err(error) => vec![failed("打标", &error.user_message())],
        },
        VisionRequest::UnmarkPhotoCategory {
            category_id,
            photo_id,
        } => {
            match vision_categories::unmark_category_photo(&client, &pool, &category_id, &photo_id)
                .await
            {
                Ok(_) => vec![VisionEvent::PhotoCategoryChanged {
                    category_id,
                    photo_id,
                    marked: false,
                }],
                Err(error) => vec![failed("去标", &error.user_message())],
            }
        }
        // —— M7-e 标签批（域函数：add_photo_tags 服务端先行+同事务镜像）——
        VisionRequest::AddPhotoTags { photo_id, tags } => {
            match vision_categories::add_photo_tags(&client, &pool, &photo_id, &tags).await {
                Ok(rows) => vec![VisionEvent::PhotoTagsChanged {
                    photo_id,
                    tags: rows.iter().map(|row| row.name.clone()).collect(),
                }],
                Err(error) => vec![failed("打标签", &error.user_message())],
            }
        }
        // —— M7-h 标签管理面（域 fetch/create/delete gallery tags；本地同调收尾）——
        VisionRequest::LoadGalleryTags { gallery_id } => {
            // 空 gallery_id=默认图库（桥解析：取用户默认；无=显式失败不瞎造）。
            // 空 gallery_id=无图库上下文（真机无 GET /api/vision/galleries 列表端点，
            // 桥不猜默认图库——显式失败，UI 已引导先选相册行）。
            let gid = if gallery_id.trim().is_empty() {
                return vec![failed("浏览标签", "未选图库（先点相册行；标签按图库归属）")];
            } else {
                gallery_id
            };
            match vision_categories::fetch_gallery_tags(&client, &gid).await {
                Ok(tags) => vec![VisionEvent::GalleryTagsLoaded {
                    rows: tags
                        .iter()
                        .map(|tag| hermitix_ui::vision::BrowseRow {
                            id: tag.id.clone(),
                            name: tag.name.clone(),
                            count: tag.photo_count,
                        })
                        .collect(),
                }],
                Err(error) => vec![failed("浏览标签", &error.user_message())],
            }
        }
        VisionRequest::CreateGalleryTag { gallery_id, name } => {
            let Some(name) = hermitix_ui::vision::tag_guard(&name) else {
                return vec![failed(
                    "新建标签",
                    "标签名不可用（空/超64字/含逗号分号顿号——未发请求）",
                )];
            };
            // 空 gallery_id=无图库上下文（真机无 GET /api/vision/galleries 列表端点，
            // 桥不猜默认图库——显式失败，UI 已引导先选相册行）。
            let gid = if gallery_id.trim().is_empty() {
                return vec![failed("新建标签", "未选图库（先点相册行；标签按图库归属）")];
            } else {
                gallery_id
            };
            match vision_categories::create_gallery_tag(&client, &pool, &gid, &name).await {
                Ok(_) => vec![VisionEvent::TagMutated {
                    op: "新建标签".to_string(),
                }],
                Err(error) => vec![failed("新建标签", &error.user_message())],
            }
        }
        VisionRequest::DeleteGalleryTag { tag_id } => {
            match vision_categories::delete_tag(&client, &pool, &tag_id).await {
                Ok(_) => vec![VisionEvent::TagMutated {
                    op: "删除标签".to_string(),
                }],
                Err(error) => vec![failed("删除标签", &error.user_message())],
            }
        }
        // —— M7-f 放映批（域 SlideshowSession 持有顺序/计时/循环；桥只活着转发 tick）——
        VisionRequest::StartSlideshow => {
            let photo_ids = {
                let items = shared.items.lock().unwrap_or_else(|e| e.into_inner());
                items.iter().cloned().collect::<Vec<_>>()
            };
            if photo_ids.is_empty() {
                return vec![failed("开始放映", "当前时间线为空（先刷新）")];
            }
            let slides = match vision_slideshow::snapshot_slides(&pool, &photo_ids).await {
                Ok(slides) => slides,
                Err(error) => return vec![failed("开始放映", &error.user_message())],
            };
            let config = shared
                .slideshow_config
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .unwrap_or_default()
                .sanitize();
            let mut session = vision_slideshow::SlideshowSession::new(slides, config);
            if let Err(error) = session.play() {
                return vec![failed("开始放映", &error.user_message())];
            }
            let events = vec![slideshow_state_event(shared, &session)];
            *shared.slideshow.lock().unwrap_or_else(|e| e.into_inner()) = Some(session);
            events
        }
        VisionRequest::SlideshowToggle => match shared
            .slideshow
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            Some(session) => match session.toggle() {
                Ok(()) => vec![slideshow_state_event(shared, session)],
                Err(error) => vec![failed("放映切换", &error.user_message())],
            },
            None => vec![failed("放映切换", "放映未开始")],
        },
        VisionRequest::SlideshowStep { forward } => match shared
            .slideshow
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            Some(session) => {
                if forward {
                    session.next_slide();
                } else {
                    session.prev_slide();
                }
                vec![slideshow_state_event(shared, session)]
            }
            None => vec![failed("放映步进", "放映未开始")],
        },
        VisionRequest::SlideshowStop => {
            let mut guard = shared.slideshow.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(session) = guard.as_mut() {
                session.stop();
            }
            *guard = None;
            drop(guard);
            vec![VisionEvent::SlideshowStopped]
        }
        VisionRequest::SlideshowTick { delta_ms } => {
            let mut guard = shared.slideshow.lock().unwrap_or_else(|e| e.into_inner());
            let Some(session) = guard.as_mut() else {
                return vec![];
            };
            session.tick(delta_ms);
            vec![slideshow_state_event(shared, session)]
        }
        // —— M7-g 放映配置（桥只落槽；sanitize 归域；下次开始放映生效）——
        VisionRequest::SlideshowConfig {
            interval_secs,
            shuffle,
            loop_on,
            captions_on,
            fade,
        } => {
            let config = vision_slideshow::SlideshowConfig {
                interval_secs,
                order: if shuffle {
                    vision_slideshow::PlayOrder::Shuffle
                } else {
                    vision_slideshow::PlayOrder::Sequential
                },
                transition: if fade {
                    vision_slideshow::Transition::Fade
                } else {
                    vision_slideshow::Transition::None
                },
                loop_on,
                captions_on,
                ..vision_slideshow::SlideshowConfig::default()
            }
            .sanitize();
            let interval = config.interval_secs;
            *shared
                .slideshow_config
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(config);
            vec![VisionEvent::SlideshowConfigSaved {
                interval_secs: interval,
            }]
        }
        // —— M7-h 批量批（域 batch_* 服务端先行+同事务镜像；桥只编排）——
        VisionRequest::BatchAddToAlbum { photo_ids } => {
            let Some(album_id) = current_filter_id(shared) else {
                return vec![failed("批量加入相册", "未选相册（先点选相册列表行）")];
            };
            let selection = vision_albums::PhotoSelection { photo_ids };
            match vision_albums::batch_add_to_album(&client, &pool, &album_id, &selection).await {
                Ok(summary) => vec![VisionEvent::BatchDone {
                    op: "批量加入相册".to_string(),
                    count: summary.ok,
                    failed: summary.failed,
                    details: batch_failure_details(&summary),
                }],
                Err(error) => vec![failed("批量加入相册", &error.user_message())],
            }
        }
        VisionRequest::BatchRemoveFromAlbum { photo_ids } => {
            let Some(album_id) = current_filter_id(shared) else {
                return vec![failed("批量移出相册", "未选相册（先点选相册列表行）")];
            };
            let selection = vision_albums::PhotoSelection { photo_ids };
            match vision_albums::batch_remove_from_album(&client, &pool, &album_id, &selection)
                .await
            {
                Ok(summary) => vec![VisionEvent::BatchDone {
                    op: "批量移出相册".to_string(),
                    count: summary.ok,
                    failed: summary.failed,
                    details: batch_failure_details(&summary),
                }],
                Err(error) => vec![failed("批量移出相册", &error.user_message())],
            }
        }
        VisionRequest::BatchDeletePhotos { photo_ids } => {
            let selection = vision_albums::PhotoSelection { photo_ids };
            match trash::batch_delete_photos(&client, &pool, &selection).await {
                Ok(summary) => vec![VisionEvent::BatchDone {
                    op: "批量删除".to_string(),
                    count: summary.ok,
                    failed: summary.failed,
                    details: batch_failure_details(&summary),
                }],
                Err(error) => vec![failed("批量删除", &error.user_message())],
            }
        }
    }
}

/// 当前筛选 id（批量操作目标；None=未选）。
fn current_filter_id(shared: &BridgeShared) -> Option<String> {
    shared
        .filter
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|filter| filter.id.clone())
}

/// M7-f：会话态 → UI 事件（进度/标题/当前张 id 与缩略图路径；路径来自 thumb 缓存表）。
fn slideshow_state_event(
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
async fn page_events(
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
async fn open_photo(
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
async fn wait_download(engine: &DownloadEngine, id: DownloadId) -> Result<(), String> {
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
async fn ensure_pool(shared: &BridgeShared) -> Result<SqlitePool, String> {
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
async fn ensure_engine(shared: &BridgeShared) -> Result<Arc<DownloadEngine>, String> {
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

/// PhotoBrief → UI 投影（无筛选路径用）。
fn brief_items(rows: &[db::photos::PhotoBrief]) -> Vec<PhotoItem> {
    rows.iter()
        .map(|row| PhotoItem {
            id: row.id.clone(),
            taken_at: row.taken_at.clone(),
            favorite: row.favorite,
        })
        .collect()
}

/// 照片 id 表登记（StartSlideshow 快照源；PageLoaded 同源维护）。
fn remember_items(shared: &BridgeShared, items: &[PhotoItem]) {
    *shared.items.lock().unwrap_or_else(|e| e.into_inner()) =
        items.iter().map(|item| item.id.clone()).collect();
}

/// 筛选页服务端直读（fetch_page + project_page 缓存镜像 + DTO 投影；不读本地
/// 无筛选能力的 list_timeline）。返回 (UI 行, 缩略图键) 平行表。
async fn filtered_page(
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
async fn browse(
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
async fn upload_file(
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
fn batch_failure_details(summary: &vision_albums::BatchSummary) -> String {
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
fn failed(request: &str, message: &str) -> VisionEvent {
    VisionEvent::Failed {
        request: request.to_string(),
        message: message.to_string(),
    }
}
