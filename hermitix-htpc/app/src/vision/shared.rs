// app vision shared state (rule-22 split)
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

/// 回收站单页 limit（本地镜像读；保留期 30 天窗口有界，200 覆盖常规存量）。
pub(crate) const TRASH_PAGE_LIMIT: i64 = 200;

/// 单页 limit（契约默认 60；值单一事实源在域 timeline::DEFAULT_LIMIT——本常量
/// 仅作 offset 推进与短路判据的客户端基础设施口径）。
pub(crate) const PAGE_LIMIT: i64 = timeline::DEFAULT_LIMIT;

/// 缩略图/原图下载轮询间隔与总时限（客户端基础设施常量，同 reader 桥定位——
/// 超时策略非业务配置；presign TTL 900s 下 300s 覆盖大原图弱网）。
pub(crate) const POLL_INTERVAL: Duration = Duration::from_millis(200);
pub(crate) const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

/// 跨 tokio 任务共享态（std Mutex 临界区极短且无 await 持锁）。
pub struct BridgeShared {
    /// 登录桥 runtime 句柄（spawned 任务由 worker 驱动，不占 GTK 主线程）。
    pub handle: tokio::runtime::Handle,
    /// 会话槽克隆（每请求快照令牌库）。
    pub session: crate::session::SessionSlot,
    /// vision.db 每进程一次（按 Profile cache 目录；SQLite 全缓存 carve-out）。
    pub pool: OnceCell<SqlitePool>,
    // ⑯轮 Q-P23：下载引擎改为 **app 层进程级单例**（app/src/download.rs）——
    // 本域不再自持（此前与 reader 各一份 = 两个队列，偏离方案「进程内单实例」）。
    pub cache_dir: PathBuf,
    /// 下一页 offset（本桥维护；Refresh 归零、LoadMore 递增）。
    pub offset: Mutex<i64>,
    /// 在途缩略图 id（防 LoadMore 追加与刷新竞态重复下载同一张）。
    pub inflight: Mutex<HashSet<String>>,
    /// 当前筛选（None=全量；有筛选=时间线走服务端直读，见 page_events 口径）。
    pub filter: Mutex<Option<VisionFilter>>,
    /// M7-f 放映会话（Some=放映中；顺序/计时/循环全归域 SlideshowSession）。
    pub slideshow: Mutex<Option<vision_slideshow::SlideshowSession>>,
    /// M7-g 放映配置槽（None=域默认；sanitize 归域，桥不解释）。
    pub slideshow_config: Mutex<Option<vision_slideshow::SlideshowConfig>>,
    /// 照片 id → 缩略图落盘路径（ThumbReady 同源登记；放映取图用）。
    pub thumb_paths: Mutex<std::collections::HashMap<String, String>>,
    /// 当前时间线照片 id 表（StartSlideshow 快照源；PageLoaded 同源维护）。
    pub items: Mutex<Vec<String>>,
}

/// 时间线筛选态（相册=galleryId / 分类=categoryId；label 仅存活在 SetFilter
/// 回合的 FilterApplied 事件里，桥内不存——避免存了不读的死字段）。
#[derive(Clone)]
pub struct VisionFilter {
    pub kind: FilterKind,
    pub id: String,
}
