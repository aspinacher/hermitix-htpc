// app vision bridge entry (rule-22 split)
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
#[allow(unused_imports)]
use chrono::Utc;
#[allow(unused_imports)]
use super::dispatch::*;
#[allow(unused_imports)]
use super::shared::*;
#[allow(unused_imports)]
use hermitix_ui::vision::{
    BrowseRow, FilterKind, PhotoDetailView, PhotoItem, TrashRowView, ViewMode, VisionEvent,
    VisionPageContext, VisionRequest, VisionRequestFn,
};
#[allow(unused_imports)]
use hermitix_core::config::ConfigStore;
#[allow(unused_imports)]
use hermitix_core::profile::Profile;
#[allow(unused_imports)]
use hermitix_net::download::{DownloadEngine, DownloadId, DownloadState};
#[allow(unused_imports)]
use hermitix_net::Queue;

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
pub fn executor(shared: Arc<BridgeShared>, store: Rc<RefCell<ConfigStore>>) -> VisionRequestFn {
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
pub fn request_label(request: &VisionRequest) -> &'static str {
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
