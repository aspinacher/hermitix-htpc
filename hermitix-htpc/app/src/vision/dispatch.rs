// app vision request dispatch (rule-22 split)
#[allow(unused_imports)]
use super::bridge::*;
#[allow(unused_imports)]
use super::browse::*;
#[allow(unused_imports)]
use super::pages::*;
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

/// 单请求编排（tokio 上下文）：会话快照 → 客户端构造 → 分支执行。
pub async fn handle_request(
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
