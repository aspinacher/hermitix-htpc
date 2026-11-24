//! GTK4 桌面界面（VC-2/3/4/5）：登录 → 网格墙（缩略图缓存）→ 大图查看器（缩放/切换）→ 文字批注（画框+侧栏）。
//!
//! 线程与内存模型（对齐 hermitix-media 实测模式）：
//! - 网络（reqwest/tokio）全部在工作线程执行，界面更新只经 async-channel 回主线程；
//! - 工作线程都是有限任务；缩略图/批注装载按代数取消；
//! - 主线程状态集中在 AppState（Rc 内部 RefCell），借用只在同步块内短暂持有。

use crate::api_client::{Album, ApiClient, ApiTag, Annotation, Category, Gallery, Photo};
use crate::auth;
use crate::cache;
use crate::log_app;
use crate::i18n::{tr, trf};
use crate::theme::{self, Theme};
use crate::config;

use gtk4 as gtk;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    Application, ApplicationWindow, Box as GtkBox, Button, Entry, EventControllerKey, Fixed, FlowBox,
    Frame, Label, ListBox, ListBoxRow, ScrolledWindow, Stack,
};

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

const PAGE_SIZE: u32 = 300;
const ZOOM_STEP: f64 = 1.25;

/// 当前过滤条件（主线程状态）
#[derive(Default, Clone)]
struct Filter {
    gallery_id: Option<String>,
    tag_id: Option<String>,
    album_id: Option<String>,
    category_id: Option<String>,
    uncategorized: bool,
    date: Option<String>,
    q: Option<String>,
}

/// 查看器状态
struct Viewer {
    index: usize,
    zoom: f64,
    tex_w: i32,
    tex_h: i32,
    current_id: String,
    rotation: u32,
    raw_bytes: Vec<u8>,
    immersive: bool,
    annotations: Vec<Annotation>,
    /// 拖拽画出的待保存区域（归一化）；None=整图批注
    pending_region: Option<(f64, f64, f64, f64)>,
    /// 正在编辑的批注 id（保存走 PUT）
    editing: Option<String>,
}

impl Viewer {
    fn new() -> Self {
        Self {
            immersive: false,
            index: 0,
            zoom: 1.0,
            tex_w: 0,
            tex_h: 0,
            current_id: String::new(),
            rotation: 0,
            raw_bytes: Vec::new(),
            annotations: Vec::new(),
            pending_region: None,
            editing: None,
        }
    }
}

/// 查看器控件句柄（GObject 引用，clone 便宜）
#[derive(Clone)]
struct ViewerUi {
    pic: gtk::Picture,
    fixed: Fixed,
    draft: Frame,
    file_label: Label,
    hint: Label,
    list: ListBox,
    entry: Entry,
    anno_title: Label,
    zoom_label: Label,
    pic_scroll: ScrolledWindow,
    anno_panel: GtkBox,
}

/// 工作线程 → GTK 主线程的消息（全部为可 Send 的纯数据）
enum UiMsg {
    LoginStatus(String),
    LibraryStatus(String),
    LoggedIn { client: ApiClient },
    Library { dates: Vec<String>, categories: Vec<Category>, tags: Vec<ApiTag>, albums: Vec<Album> },
    Galleries { items: Vec<Gallery> },
    PhotoTags { photo_id: String, items: Vec<ApiTag> },
    Photos { items: Vec<Photo>, replace: bool },
    Thumb { id: String, bytes: Vec<u8>, full: bool },
    ThumbFailed { id: String, full: bool },
    Annotations { photo_id: String, items: Vec<Annotation> },
    AnnoSaved { a: Annotation },
    AnnoDone(String),
    AnnoFailed(String),
}

/// 自审：错误留痕（轮 245）——此前变更失败仅 UI 提示，app.log 无迹可寻（报障诊断盲区）
fn log_err(what: &str, e: &str) {
    crate::log_app(&format!("ERROR {}: {}", what, e));
}
/// 跨进程唤起消息（第二实例经 TCP 锁发来）
#[derive(Debug)]
pub enum ExternalMsg {
    Present,
}

pub fn run(external: async_channel::Receiver<ExternalMsg>) {
    let app = Application::builder()
        .application_id("com.bb_docs.hermitix.vision.desktop")
        .build();
    app.connect_activate(move |app| build_ui(app, external.clone()));
    app.run();
}

/// 工作线程：拉取侧栏数据 + 当前过滤的时间线（有限任务，结束即退出）
fn spawn_load_library(client: ApiClient, filter: Filter, tx: async_channel::Sender<UiMsg>) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async move {
            // 自审：会话过期传播——unwrap_or_default 曾静默吞错（用户看到「空图库」误导提示）；
            // 错误经 LibraryStatus 上传，内含 __SESSION_EXPIRED__ 即触发强制登出（轮 240）
            let dates = match client.dates(filter.gallery_id.as_deref()).await {
                Ok(v) => v,
                Err(e) => {
                    log_err("api", &e);
                    let _ = tx.try_send(UiMsg::LibraryStatus(e));
                    return;
                }
            };
            let categories = match filter.gallery_id.as_deref() {
                Some(g) => match client.categories_gallery(g).await {
                    Ok(v) => v,
                    Err(e) => {
                        log_err("api", &e);
                    let _ = tx.try_send(UiMsg::LibraryStatus(e));
                        return;
                    }
                },
                None => match client.categories().await {
                    Ok(v) => v,
                    Err(e) => {
                        log_err("api", &e);
                    let _ = tx.try_send(UiMsg::LibraryStatus(e));
                        return;
                    }
                },
            };
            let tags = match filter.gallery_id.as_deref() {
                Some(g) => match client.gallery_tags(g).await {
                    Ok(v) => v,
                    Err(e) => {
                        log_err("api", &e);
                    let _ = tx.try_send(UiMsg::LibraryStatus(e));
                        return;
                    }
                },
                None => Vec::new(),
            };
            let albums = match client.albums().await {
                Ok(v) => v,
                Err(e) => {
                    log_err("api", &e);
                    let _ = tx.try_send(UiMsg::LibraryStatus(e));
                    return;
                }
            };
            let _ = tx.try_send(UiMsg::Library { dates, categories, tags, albums });
            let items = match client
                .timeline_filtered(
                    filter.gallery_id.as_deref().unwrap_or(""),
                    filter.category_id.as_deref(),
                    filter.uncategorized,
                    filter.date.as_deref(),
                    filter.q.as_deref(),
                    filter.tag_id.as_deref(),
                    filter.album_id.as_deref(),
                    0,
                    PAGE_SIZE,
                )
                .await
            {
                Ok(v) => v,
                Err(e) => {
                    log_err("api", &e);
                    let _ = tx.try_send(UiMsg::LibraryStatus(e));
                    return;
                }
            };
            let n = items.len();
            let _ = tx.try_send(UiMsg::Photos { items, replace: true });
            log_app(&format!("library loaded: {} photos", n));
        });
    });
}

/// 工作线程：滚动加载更多（offset 分页；结果追加，不重置网格）
fn spawn_load_more(
    client: ApiClient,
    filter: Filter,
    offset: u32,
    tx: async_channel::Sender<UiMsg>,
) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async move {
            // 自审：同上——加载更多的失败也要传播（轮 240）
            let items = match client
                .timeline_filtered(
                    filter.gallery_id.as_deref().unwrap_or(""),
                    filter.category_id.as_deref(),
                    filter.uncategorized,
                    filter.date.as_deref(),
                    filter.q.as_deref(),
                    filter.tag_id.as_deref(),
                    filter.album_id.as_deref(),
                    offset,
                    PAGE_SIZE,
                )
                .await
            {
                Ok(v) => v,
                Err(e) => {
                    log_err("api", &e);
                    let _ = tx.try_send(UiMsg::LibraryStatus(e));
                    return;
                }
            };
            let _ = tx.try_send(UiMsg::Photos { items, replace: false });
        });
    });
}
/// 工作线程：按代数装载缩略图（磁盘缓存命中即不出网；过滤切换后旧线程自动退出）
fn spawn_thumb_loader(
    client: ApiClient,
    ids: Vec<String>,
    gen: u64,
    gen_state: Arc<AtomicU64>,
    tx: async_channel::Sender<UiMsg>,
    full: bool,
) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async move {
            for id in ids {
                if gen_state.load(Ordering::SeqCst) != gen {
                    return; // 代数失效：过滤已切换
                }
                let ck = if full { format!("{}:f", id) } else { format!("{}:t", id) };
                if let Some(bytes) = cache::get(&ck) {
                    let _ = tx.try_send(UiMsg::Thumb { id, bytes, full });
                    continue;
                }
                // 自审：加载失败重试 1 次（瞬时网络抖动），最终失败通知 UI（查看器不再无限停留在加载中）
                let mut fetched: Option<Vec<u8>> = None;
                for attempt in 0..2 {
                    if gen_state.load(Ordering::SeqCst) != gen {
                        return;
                    }
                    let got = async {
                        match client.thumb_url_q(&id, full).await {
                            Ok(url) => client.download(&url).await.ok(),
                            Err(_) => None,
                        }
                    }.await;
                    if let Some(bytes) = got {
                        fetched = Some(bytes);
                        break;
                    }
                    if attempt == 0 {
                        std::thread::sleep(std::time::Duration::from_millis(1500));
                    }
                }
                match fetched {
                    Some(bytes) => {
                        cache::put(&ck, &bytes);
                        let _ = tx.try_send(UiMsg::Thumb { id, bytes, full });
                    }
                    None => {
                        let _ = tx.try_send(UiMsg::ThumbFailed { id, full });
                    }
                }
            }
        });
    });
}

/// 工作线程：拉取某照片的批注列表
fn spawn_load_annotations(client: ApiClient, photo_id: String, tx: async_channel::Sender<UiMsg>) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async move {
            // 详情端点返回 {photo, categories, annotations}；批注列表取其中 annotations
            // 自审：加载失败重试 1 次——失败与「无批注」不可区分会让已有批注对用户不可见
            let mut items = Vec::new();
            let mut load_failed = false;
            for attempt in 0..2 {
                match client.photo_detail(&photo_id).await {
                    Ok(data) => {
                        items = serde_json::from_value::<Vec<Annotation>>(data["annotations"].clone())
                            .unwrap_or_default();
                        load_failed = false;
                        break;
                    }
                    Err(_) => {
                        load_failed = true;
                        if attempt == 0 {
                            std::thread::sleep(std::time::Duration::from_millis(1200));
                        }
                    }
                }
            }
            if load_failed {
                crate::log_app(&format!("annotations load failed after retry: {}", photo_id));
            }
            let _ = tx.try_send(UiMsg::Annotations { photo_id, items });
        });
    });
}

// ================= AppState =================

#[derive(Clone)]
struct AppState {
    client: Rc<RefCell<Option<ApiClient>>>,
    filter: Rc<RefCell<Filter>>,
    photos: Rc<RefCell<Vec<Photo>>>,
    viewer: Rc<RefCell<Viewer>>,
    gen: Arc<AtomicU64>,
    uploading: Arc<std::sync::atomic::AtomicBool>,
    ui: ViewerUi,
    anno_boxes: Rc<RefCell<Vec<gtk::Widget>>>,
    picture_map: Rc<RefCell<HashMap<String, gtk::Picture>>>,
    stack: gtk::Stack,
    grid: FlowBox,
    categories_state: Rc<RefCell<Vec<Category>>>,
    keymap: Rc<RefCell<HashMap<char, String>>>,
    view_cell_w: Rc<Cell<i32>>,
    view_mode: Rc<Cell<u8>>,
    list_box: ListBox,
    // 分页状态（滚动加载更多；offset=下一页起点，has_more=上页满页判定）
    grid_ids: Rc<RefCell<Vec<String>>>,
    next_offset: Rc<Cell<u32>>,
    has_more: Rc<Cell<bool>>,
    loading_more: Rc<Cell<bool>>,
    // 批量选择状态（选择模式/勾选集/筛选/目标分类/徽标与卡片映射/工具栏控件）
    sel_mode: Rc<Cell<bool>>,
    sel_set: Rc<RefCell<HashSet<String>>>,
    sel_filter: Rc<Cell<u8>>,
    sel_target: Rc<RefCell<Option<Category>>>,
    sel_badges: Rc<RefCell<HashMap<String, Vec<gtk::Label>>>>,
    sel_cards: Rc<RefCell<HashMap<String, Vec<gtk::Widget>>>>,
    sel_bar: GtkBox,
    sel_count: Label,
    sel_target_label: Label,
    sel_target_pop: gtk::Popover,
    #[allow(dead_code)]
    sel_filter_label: Label,
    sel_filter_rows: Rc<RefCell<Vec<(u8, ListBoxRow, Label, String)>>>,
    #[allow(dead_code)]
    sel_join_btn: Button,
    search_entry: Entry,
    // v2 图库/标签
    current_gallery: Rc<RefCell<String>>,
    galleries: Rc<RefCell<Vec<Gallery>>>,
    albums_state: Rc<RefCell<Vec<Album>>>,
    gallery_btn_label: Label,
    gallery_pop: gtk::Popover,
    tag_chips: GtkBox,
    tag_entry: Entry,
    tag_chip_widgets: Rc<RefCell<Vec<gtk::Widget>>>,
    anno_saving: Rc<Cell<bool>>,
    tx: async_channel::Sender<UiMsg>,
}

impl AppState {
    #[allow(dead_code)]
    fn current_photo(&self) -> Option<Photo> {
        let v = self.viewer.borrow();
        self.photos.borrow().get(v.index).cloned()
    }

    /// 进入查看器（网格双击/Enter）
    fn open_viewer(&self, index: usize) {
        let photo = {
            let photos = self.photos.borrow();
            photos.get(index).cloned()
        };
        let Some(photo) = photo else { return };
        {
            let mut v = self.viewer.borrow_mut();
            v.index = index;
            v.current_id = photo.id.clone();
            v.rotation = 0;
            v.zoom = 1.0;
            v.annotations.clear();
            v.pending_region = None;
            v.editing = None;
        }
        // 自审：仅显示文件名（object_key 的 UUID 目录前缀是噪音）
        self.ui.file_label.set_text(photo.object_key.rsplit('/').next().unwrap_or(&photo.object_key));
        self.ui.hint.set_text(&tr("viewer_hint"));
        self.set_window_photo_title(&photo.object_key);
        self.load_texture_from_cache(&photo.id);
        self.stack.set_visible_child_name("viewer");
        if let Some(client) = self.client.borrow().clone() {
            spawn_load_annotations(client.clone(), photo.id.clone(), self.tx.clone());
            spawn_photo_tags(client, photo.id.clone(), self.tx.clone());
        }
        // 无缓存则触发装载（Thumb 消息会回填查看器）
        if cache::get(&photo.id).is_none() {
            if let Some(client) = self.client.borrow().clone() {
                let gen = self.gen.load(Ordering::SeqCst);
                spawn_thumb_loader(client, vec![photo.id.clone()], gen, self.gen.clone(), self.tx.clone(), true);
            }
        }
        self.refresh_anno_list();
        self.reposition_boxes();
    }

    /// 窗口标题：当前照片文件名（查看器打开时）
    fn set_window_photo_title(&self, object_key: &str) {
        if let Some(w) = main_window(self) {
            let fname = object_key.rsplit('/').next().unwrap_or(object_key).to_string();
            w.set_title(Some(&format!("{} — Hermitix Vision", fname)));
        }
    }

    fn close_viewer(&self) {
        // 自审：immersive 残留清理——全屏态关闭查看器必须还原窗口与控件（否则全屏泄漏到库视图+下次打开控件仍隐藏）
        if self.viewer.borrow().immersive {
            self.viewer.borrow_mut().immersive = false;
            self.ui.list.set_visible(true);
            self.ui.file_label.set_visible(true);
            self.ui.anno_panel.set_visible(true);
            if let Some(w) = main_window(self) {
                w.unfullscreen();
            }
        }
        self.stack.set_visible_child_name("library");
        // 自审：批注面板关闭时清空查看态（批注变更的网格刷新见各变更点，轮 238 已改为库刷新）
        {
            let mut v = self.viewer.borrow_mut();
            v.pending_region = None;
            v.editing = None;
            v.annotations.clear();
        }
        self.refresh_anno_list();
        self.reposition_boxes();
        // 自审：焦点恢复到网格（Esc 后键盘导航立即可用）
        self.grid.grab_focus();
        if let Some(w) = main_window(self) {
            w.set_title(Some("Hermitix Vision"));
        }
    }

    fn load_texture_from_cache(&self, id: &str) -> bool {
        // 自审：查看器读原图缓存键（:f）——但须验证可解码（webp/tiff 原图入缓存后，
        // 再次打开会直接喂给 gdk-pixbuf 失败 → 查看器空白）；解码测试失败则回退 :t 缩略图
        let full_key = format!("{}:f", id);
        if let Some(bytes) = cache::get(&full_key) {
            if gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes.clone())).is_ok() {
                self.set_viewer_texture(id, bytes);
                return true;
            }
        }
        if let Some(bytes) = cache::get(&format!("{}:t", id)) {
            self.set_viewer_texture(id, bytes);
            return true;
        }
        false
    }

    fn set_viewer_texture(&self, id: &str, bytes: Vec<u8>) {
        let viewer_open = {
            let v = self.viewer.borrow();
            self.stack.visible_child_name().as_deref() == Some("viewer")
                && v.current_id == id
        };
        if let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes.clone())) {
            let (w, h) = (texture.width(), texture.height());
            {
                let mut v = self.viewer.borrow_mut();
                v.raw_bytes = bytes.clone();
                v.tex_w = w as i32;
                v.tex_h = h as i32;
            }
            self.ui.pic.set_paintable(Some(&texture));
            // 自审：原图加载后大图初始缩放适配窗口（此前 zoom=1.0 显示局部巨图——质量升级的 UX 回归）
            // 视口：pic_scroll 实际分配尺寸优先（已映射时精确，侧栏显隐自适应），未映射回退常量估算 860x620
            if w > 0 && h > 0 {
                let aw = f64::from(self.ui.pic_scroll.width());
                let ah = f64::from(self.ui.pic_scroll.height());
                let (vw, vh) = if aw > 100.0 && ah > 100.0 { (aw, ah) } else { (860.0, 620.0) };
                let fit = (vw / f64::from(w)).min(vh / f64::from(h)).min(1.0);
                // 自审：fit 钳制到 0.1 下限（与 zoom() 一致——全景图 fit 可能 < 0.1，绕钳制会让后续放大跳变）
                if fit > 0.0 && fit < 1.0 {
                    self.viewer.borrow_mut().zoom = fit.clamp(0.1, 1.0);
                    // 自审：适配缩放的标签同步（cache 命中路径不经 Thumb 臂——此处直接刷）
                    self.ui.zoom_label.set_text(&format!("{}%", (fit * 100.0) as i32));
                }
            }
            self.apply_zoom_layout();
            // 自审：缩放变更后批注框重定位（空批注时幂等；Thumb 臂此前漏调）
            self.reposition_boxes();
            let _ = viewer_open;
        }
    }

    fn apply_zoom_layout(&self) {
        let v = self.viewer.borrow();
        if v.tex_w > 0 && v.tex_h > 0 {
            self.ui
                .pic
                .set_size_request((v.tex_w as f64 * v.zoom) as i32, (v.tex_h as f64 * v.zoom) as i32);
        }
    }

    fn zoom(&self, factor: f64) {
        let mut v = self.viewer.borrow_mut();
        v.zoom = (v.zoom * factor).clamp(0.1, 8.0);
        let z = v.zoom;
        drop(v);
        self.apply_zoom_layout();
        let _ = z;
        self.reposition_boxes();
    }

    fn zoom_reset(&self) {
        self.viewer.borrow_mut().zoom = 1.0;
        self.apply_zoom_layout();
        self.reposition_boxes();
        self.ui.zoom_label.set_text("100%");
    }

    /// VC-3 收口：R 键旋转当前照片（90° 步进；从原始字节重解码，批注区域随旋转变换）
    fn rotate(&self) {
        let (raw, cur) = {
            let v = self.viewer.borrow();
            (v.raw_bytes.clone(), v.rotation)
        };
        if raw.is_empty() {
            return;
        }
        let next = (cur + 90) % 360;
        let Ok(pix) = gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(raw)) else { return };
        let rotated = match next {
            90 => pix.rotate_simple(gdk_pixbuf::PixbufRotation::Clockwise),
            180 => pix.rotate_simple(gdk_pixbuf::PixbufRotation::Upsidedown),
            270 => pix.rotate_simple(gdk_pixbuf::PixbufRotation::Counterclockwise),
            _ => Some(pix),
        };
        let Some(rotated) = rotated else { return };
        let (rw, rh) = (rotated.width(), rotated.height());
        let nch = rotated.n_channels() as usize;
        let rowstride = rotated.rowstride() as usize;
        let fmt = if nch == 4 { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
        let px = rotated.pixel_bytes().map(|b| b.to_vec()).unwrap_or_default();
        let data = if rowstride == rw as usize * nch {
            px
        } else {
            let mut data = Vec::with_capacity(rw as usize * rh as usize * nch);
            for row in 0..rh as usize {
                let start = row * rowstride;
                data.extend_from_slice(&px[start..start + rw as usize * nch]);
            }
            data
        };
        let texture = gdk::MemoryTexture::new(rw, rh, fmt, &glib::Bytes::from_owned(data), rw as usize * nch);
        {
            let mut v = self.viewer.borrow_mut();
            v.rotation = next;
            v.tex_w = rotated.width() as i32;
            v.tex_h = rotated.height() as i32;
        }
        self.ui.pic.set_paintable(Some(&texture));
        self.apply_zoom_layout();
        self.reposition_boxes();
        self.ui.hint.set_text(&trf("rotated_hint", &[&next.to_string()]));
    }

    fn navigate(&self, delta: i64) {
        let len = self.photos.borrow().len() as i64;
        if len == 0 {
            return;
        }
        let new_index = {
            let mut v = self.viewer.borrow_mut();
            let next = (v.index as i64 + delta).clamp(0, len - 1) as usize;
            if next == v.index {
                return;
            }
            v.index = next;
            v.annotations.clear();
            v.pending_region = None;
            v.editing = None;
            v.rotation = 0;
            v.zoom = 1.0;
            next
        };
        // 自审：缩放标签随重置同步（此前跨照片导航标签滞留旧百分比）
        self.ui.zoom_label.set_text("100%");
        if let Some(photo) = self.photos.borrow().get(new_index).cloned() {
            self.viewer.borrow_mut().current_id = photo.id.clone();
            self.ui.file_label.set_text(photo.object_key.rsplit('/').next().unwrap_or(&photo.object_key));
            self.ui.hint.set_text(&tr("viewer_hint"));
        self.set_window_photo_title(&photo.object_key);
            self.refresh_anno_list();
            self.reposition_boxes();
            if !self.load_texture_from_cache(&photo.id) {
                self.ui.hint.set_text(&tr("loading_original"));
                if let Some(client) = self.client.borrow().clone() {
                    let gen = self.gen.load(Ordering::SeqCst);
                    spawn_thumb_loader(client, vec![photo.id.clone()], gen, self.gen.clone(), self.tx.clone(), true);
                }
            }
            if let Some(client) = self.client.borrow().clone() {
                spawn_load_annotations(client.clone(), photo.id.clone(), self.tx.clone());
            spawn_photo_tags(client, photo.id.clone(), self.tx.clone());
            }
        }
    }

    /// 依据 viewer 状态重画批注覆盖框（像素 = 归一化 × 显示尺寸）
    fn reposition_boxes(&self) {
        let (zoom, annos) = {
            let v = self.viewer.borrow();
            (v.zoom, v.annotations.clone())
        };
        let (w, h) = {
            let v = self.viewer.borrow();
            ((v.tex_w as f64 * v.zoom).max(1.0), (v.tex_h as f64 * v.zoom).max(1.0))
        };
        // 清旧框
        {
            let mut boxes = self.anno_boxes.borrow_mut();
            for b in boxes.drain(..) {
                self.ui.fixed.remove(&b);
            }
        }
        for a in &annos {
            if !a.has_region() {
                continue;
            }
            let rot = {
                let v = self.viewer.borrow();
                v.rotation
            };
            let (rx, ry, rw, rh) = region_to_rotated(
                rot,
                a.region_x.unwrap(),
                a.region_y.unwrap(),
                a.region_w.unwrap(),
                a.region_h.unwrap(),
            );
            let (x, y, bw, bh) = (
                rx * w,
                ry * h,
                rw * w,
                rh * h,
            );
            let lbl = Label::new(None);
            lbl.set_use_markup(true);
            lbl.set_markup(&md_to_pango(&a.body));
            lbl.set_wrap(true);
            lbl.set_max_width_chars(22);
            lbl.set_xalign(0.0);
            lbl.set_yalign(0.0);
            lbl.add_css_class("anno-box");
            lbl.set_size_request(bw.max(24.0) as i32, bh.max(18.0) as i32);
            self.ui.fixed.put(&lbl, x, y);
            self.anno_boxes.borrow_mut().push(lbl.upcast::<gtk::Widget>());
            let _ = zoom;
        }
        // 草稿框随缩放隐藏（拖拽中由手势逻辑管理）
    }

    fn refresh_anno_list(&self) {
        let annos = self.viewer.borrow().annotations.clone();
        // 自审：面板标题计数同步（annotations_n 占位此前被剥掉且从不更新）
        self.ui.anno_title.set_text(&trf("annotations_n", &[&annos.len().to_string()]));
        let list = self.ui.list.clone();
        list.remove_all();
        // 自审：空态提示（无批注时侧栏不静默空白，给出添加路径）
        if annos.is_empty() {
            let empty_l = Label::new(Some(&tr("annos_empty")));
            empty_l.set_xalign(0.0);
            empty_l.set_margin_start(6);
            empty_l.set_margin_top(4);
            empty_l.add_css_class("hv-count");
            let empty_row = gtk::ListBoxRow::new();
            empty_row.set_child(Some(&empty_l));
            empty_row.set_selectable(false);
            list.append(&empty_row);
        }
        for (i, a) in annos.iter().enumerate() {
            let tag = if a.has_region() { "▢" } else { "▣" };
            let body = GtkBox::new(gtk::Orientation::Horizontal, 6);
            let lbl = Label::new(None);
            lbl.set_use_markup(true);
            lbl.set_markup(&format!("{} {}", tag, md_to_pango(&a.body)));
            lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            lbl.set_max_width_chars(26);
            lbl.set_xalign(0.0);
            lbl.set_hexpand(true);
            let del = Button::with_label("✕");
            body.append(&lbl);
            body.append(&del);
            let row = ListBoxRow::new();
            row.set_child(Some(&body));
            let st = self.clone();
            let anno_id = a.id.clone();
            let body_text = a.body.clone();
            let has_region = a.has_region();
            row.connect_activate(move |_| {
                // 点击行=编辑该批注（载入输入框，保存走 PUT）
                let region = {
                    let v = st.viewer.borrow();
                    if has_region { Self::region_of(&v.annotations, &anno_id) } else { None }
                };
                {
                    let mut v = st.viewer.borrow_mut();
                    v.editing = Some(anno_id.clone());
                    v.pending_region = region;
                }
                st.ui.entry.set_text(&body_text);
                st.ui.hint.set_text(&tr("anno_edit_hint"));
            });
            list.append(&row);
            let st2 = self.clone();
            let del_id = a.id.clone();
            del.connect_clicked(move |_| {
                // 自审：批注删除确认——长篇批注误触 ✕ 不可恢复（与照片删除同级的防丢数据线）
                let Some(win_a) = main_window(&st2) else { return };
                let ad = gtk::AlertDialog::builder()
                    .modal(true)
                    .message(tr("del_anno_title"))
                    .detail(tr("del_anno_detail"))
                    .buttons([tr("cancel"), tr("del_photo_btn")])
                    .cancel_button(0)
                    .default_button(0)
                    .build();
                let st3 = st2.clone();
                let aid = del_id.clone();
                ad.choose(Some(&win_a), gio::Cancellable::NONE, move |res| {
                    if matches!(res, Ok(1)) {
                        st3.delete_annotation(&aid);
                    }
                });
            });
            let _ = i;
        }
    }

    fn save_pending(&self) {
        // 自审：保存防抖（双 Enter=重复批注——同上传防抖模式）
        if self.anno_saving.replace(true) {
            return;
        }
        let body = self.ui.entry.text().trim().to_string();
        if body.is_empty() {
            self.anno_saving.set(false);
            self.ui.hint.set_text(&tr("anno_empty"));
            return;
        }
        let Some(client) = self.client.borrow().clone() else { return };
        let (editing, region, photo_id) = {
            let v = self.viewer.borrow();
            (v.editing.clone(), v.pending_region, v.current_id.clone())
        };
        self.ui.hint.set_text(&tr("anno_saving"));
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                let result = match editing {
                    Some(id) => client.update_annotation(&id, &body).await,
                    None => client.create_annotation(&photo_id, &body, region).await,
                };
                match result {
                    Ok(a) => {
                        let _ = tx.try_send(UiMsg::AnnoSaved { a });
                    }
                    Err(e) => {
                        let _ = tx.try_send(UiMsg::AnnoFailed(e));
                    }
                }
            });
        });
    }

    fn delete_annotation(&self, id: &str) {
        let Some(client) = self.client.borrow().clone() else { return };
        let tx = self.tx.clone();
        let id = id.to_string();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                match client.delete_annotation(&id).await {
                    Ok(()) => {
                        let _ = tx.try_send(UiMsg::AnnoDone(id));
                    }
                    Err(e) => {
                        let _ = tx.try_send(UiMsg::AnnoFailed(e));
                    }
                }
            });
        });
    }

    /// 区域批注定位（编辑回填用）
    fn region_of(annos: &[Annotation], id: &str) -> Option<(f64, f64, f64, f64)> {
        annos.iter().find(|a| a.id == id).and_then(|a| {
            if a.has_region() {
                Some((a.region_x.unwrap(), a.region_y.unwrap(), a.region_w.unwrap(), a.region_h.unwrap()))
            } else {
                None
            }
        })
    }

    /// 数字键标记（FR-5/VC-6）：add=加入（幂等）；!add=移出（Shift+数字）
    fn mark_keys(&self, key: char, add: bool, ids: Vec<String>) {
        if ids.is_empty() {
            self.ui.hint.set_text(&tr("no_selection"));
            return;
        }
        let cid = self.keymap.borrow().get(&key).cloned();
        let Some(cid) = cid else {
            self.ui.hint.set_text(&trf("key_unbound", &[&key.to_string()]));
            return;
        };
        let cname = self
            .categories_state
            .borrow()
            .iter()
            .find(|c| c.id == cid)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        let Some(client) = self.client.borrow().clone() else { return };
        let filter = self.filter.borrow().clone();
        let tx = self.tx.clone();
        self.ui.hint.set_text(&format!(
            "{}",
            if add { tr("mark_added") } else { tr("mark_removed") }
        ));
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                // v2 物理联动：数字键=物理移动到目录（add=false 移回图库根=未分类）
                let mut ok = 0usize;
                let mut fail = 0usize;
                for id in &ids {
                    let target = if add { Some(cid.as_str()) } else { None };
                    match client.move_photo(id, target).await {
                        Ok(_) => ok += 1,
                        Err(_) => fail += 1,
                    }
                }
                let _ = tx.try_send(UiMsg::LibraryStatus(trf(
                    if add { "mark_added" } else { "mark_removed" },
                    &[&cname, &ok.to_string()],
                )));
                if fail > 0 {
                    // B7 same policy: surface failure count
                    let _ = tx.try_send(UiMsg::LibraryStatus(format!("(fail {})", fail)));
                }
                // 刷新计数与网格（移动结果立即可见）
                spawn_load_library(client, filter, tx);
            });
        });
    }

    /// 拖拽/对话框上传（VC-11/VI-11）：逐个上传 → 进度反馈 → 完成后刷新库
    fn upload_files(&self, files: Vec<(String, Vec<u8>)>) {
        // 自审：上传并发防抖——进行中再次触发直接提示（content_hash 幂等兜底重复文件）
        if self.uploading.swap(true, std::sync::atomic::Ordering::SeqCst) {
            self.tx.try_send(UiMsg::LibraryStatus(tr("upload_in_progress").to_string())).ok();
            return;
        }
        if files.is_empty() {
            self.uploading.store(false, std::sync::atomic::Ordering::SeqCst);
            return;
        }
        let Some(client) = self.client.borrow().clone() else { return };
        let filter = self.filter.borrow().clone();
        let gallery = self.current_gallery.borrow().clone();
        let tx = self.tx.clone();
        let total = files.len();
        let up_flag = self.uploading.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                let mut ok = 0usize;
                let mut fail = 0usize;
                for (i, (name, bytes)) in files.into_iter().enumerate() {
                    // 自审：大小预检（与服务端 maxBytes 对齐）——超限文件即时跳过，避免全量上传后被拒
                    const MAX_UPLOAD_BYTES: usize = 50_000_000;
                    if bytes.len() > MAX_UPLOAD_BYTES {
                        fail += 1;
                        let _ = tx.try_send(UiMsg::LibraryStatus(trf(
                            "upload_too_large",
                            &[&name],
                        )));
                        continue;
                    }
                    let _ = tx.try_send(UiMsg::LibraryStatus(trf(
                        "uploading",
                        &[&(i + 1).to_string(), &total.to_string(), &name]
                    )));
                    // VC-17 客户端半：HEIC/HEIF 先用 WIC 客户端转码 JPEG 预览（失败→None，走原流程静默降级）
                    #[cfg(windows)]
                    let thumb_jpeg: Option<Vec<u8>> = {
                        let ext = std::path::Path::new(&name)
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.to_ascii_lowercase())
                            .unwrap_or_default();
                        if ext == "heic" || ext == "heif" {
                            crate::heic_preview::try_make_jpeg_preview(&bytes)
                        } else {
                            None
                        }
                    };
                    #[cfg(not(windows))]
                    let thumb_jpeg: Option<Vec<u8>> = None;
                    match client.upload(&name, bytes, Some(gallery.as_str())).await {
                        Ok(photo) => {
                            ok += 1;
                            // thumb-source 登记失败不影响上传结果（静默降级，仅留 app.log）
                            #[cfg(windows)]
                            {
                                if let Some(jpeg) = thumb_jpeg {
                                    if let Err(e) = client.upload_thumb_source(&photo.id, jpeg).await {
                                        crate::log_app(&format!("thumb-source upload failed ({}): {}", name, e));
                                    }
                                }
                            }
                            #[cfg(not(windows))]
                            let _ = thumb_jpeg;
                        }
                        Err(e) => {
                            fail += 1;
                            let _ = tx.try_send(UiMsg::LibraryStatus(trf("upload_fail_one", &[&name, &e])));
                        }
                    }
                }
                let _ = tx.try_send(UiMsg::LibraryStatus(trf("upload_done", &[&ok.to_string(), &fail.to_string()])));
                spawn_load_library(client, filter, tx);
                up_flag.store(false, std::sync::atomic::Ordering::SeqCst);
            });
        });
    }
}

pub fn build_ui(app: &Application, external: async_channel::Receiver<ExternalMsg>) {
    log_app("build_ui enter");
    crate::i18n::init_table();
    crate::i18n::set_lang(crate::i18n::Lang::from_str(
        &config::get_setting("lang").unwrap_or_else(|| "zh-CN".into())));
    theme::apply_theme(Theme::from_str(&config::get_setting("theme").unwrap_or_else(|| "dark".into())));
    let saved_token = config::get_setting("token");
    let saved_server = config::get_setting("server");
    let auto_login: Option<(String, String)> = match (saved_token, saved_server) {
        (Some(t), Some(s)) if !t.is_empty() && !s.is_empty() => Some((s, t)),
        _ => None,
    };
    // 同进程防重入：重复 activate 唤起既有窗口而非新建
    if !app.windows().is_empty() {
        if let Some(existing) = app.windows().first() {
            existing.present();
        }
        return;
    }

    // ---------- 主题（皮肤） ----------
    let css = gtk::CssProvider::new();
    let theme_now = Theme::from_str(&config::get_setting("theme").unwrap_or_else(|| "dark".into()));
    css.load_from_string(&theme::css_for_theme(theme_now));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("无默认显示器"),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );

    // ---------- 登录页 ----------
    let login_card = GtkBox::new(gtk::Orientation::Vertical, 4);
    login_card.add_css_class("login-card");
    login_card.set_halign(gtk::Align::Center);
    login_card.set_valign(gtk::Align::Center);

    // B1 统一分栏：左品牌区 + 右表单区（对齐 media 参考实现）
    let brand = GtkBox::new(gtk::Orientation::Vertical, 6);
    brand.add_css_class("brand-pane");
    brand.set_hexpand(true);
    brand.set_vexpand(true);
    brand.set_halign(gtk::Align::Fill);
    brand.set_valign(gtk::Align::Fill);
    brand.set_margin_start(64);
    brand.set_margin_end(40);
    brand.set_margin_top(48);
    brand.set_margin_bottom(48);
    brand.set_valign(gtk::Align::Center);
    let brand_title = Label::new(Some("HERMITIX\nVISION"));
    brand_title.add_css_class("brand-title");
    brand_title.set_justify(gtk::Justification::Left);
    let brand_tag = Label::new(Some(&tr("tagline")));
    brand_tag.add_css_class("brand-tag");
    let feat1 = Label::new(Some(&tr("feat_annot")));
    feat1.add_css_class("brand-feat");
    let feat2 = Label::new(Some(&tr("feat_upload")));
    feat2.add_css_class("brand-feat");
    let feat3 = Label::new(Some(&tr("feat_3lang")));
    feat3.add_css_class("brand-feat");
    brand.append(&brand_title);
    brand.append(&brand_tag);
    brand.append(&feat1);
    brand.append(&feat2);
    brand.append(&feat3);

    let form_pane = GtkBox::new(gtk::Orientation::Vertical, 0);
    form_pane.add_css_class("form-pane");
    form_pane.set_hexpand(true);
    form_pane.set_vexpand(true);
    form_pane.set_margin_start(40);
    form_pane.set_margin_end(64);
    form_pane.set_margin_top(48);
    form_pane.set_margin_bottom(48);
    form_pane.set_valign(gtk::Align::Fill);

    let login_wrap = GtkBox::new(gtk::Orientation::Horizontal, 0);
    login_wrap.set_hexpand(true);
    login_wrap.set_vexpand(true);
    form_pane.append(&login_card);
    login_wrap.append(&brand);
    login_wrap.append(&form_pane);

    let title = Label::new(Some("HERMITIX VISION"));
    title.add_css_class("app-title");
    let subtitle = Label::new(Some(&tr("tagline")));
    subtitle.add_css_class("app-sub");

    let server_label = Label::with_mnemonic(&tr("server_addr"));
    server_label.add_css_class("field-label");
    server_label.set_xalign(0.0);
    let server_entry = Entry::new();
    // 自审：服务器地址持久化回填（登出后重登无需重输；缺省回退本地）
    server_entry.set_text(&config::get_setting("server").unwrap_or_else(|| "http://127.0.0.1:18080".into()));

    let user_label = Label::with_mnemonic(&tr("username"));
    user_label.add_css_class("field-label");
    user_label.set_xalign(0.0);
    let user_entry = Entry::new();
    user_entry.set_placeholder_text(Some(&tr("user_ph")));
    user_entry.set_text("musictest");

    let pass_label = Label::with_mnemonic(&tr("password"));
    pass_label.add_css_class("field-label");
    pass_label.set_xalign(0.0);
    let pass_entry = Entry::new();
    pass_entry.set_placeholder_text(Some(&tr("pass_ph")));
    pass_entry.set_text("Music#2026pass");
    pass_entry.set_visibility(false);

    let login_btn = Button::with_label(&tr("login"));
    login_btn.add_css_class("primary-btn");
    let login_status = Label::new(Some(""));
    login_status.add_css_class("status-label");

    let form_title = Label::new(Some(&tr("login_title")));
    form_title.add_css_class("form-title");
    login_card.append(&form_title);
    login_card.append(&server_label);
    login_card.append(&server_entry);
    login_card.append(&user_label);
    login_card.append(&user_entry);
    login_card.append(&pass_label);
    login_card.append(&pass_entry);
    login_card.append(&login_btn);
    login_card.append(&login_status);

    // ---------- 图库页（HeaderBar 融合标题栏，替代按钮排） ----------
    let hb = gtk::HeaderBar::new();
    let top_title = Label::new(Some("HERMITIX VISION"));
    top_title.add_css_class("app-title-sm");
    let top_status = Label::new(Some(""));
    top_status.set_xalign(0.0);
    let refresh_btn = Button::with_label(&tr("refresh"));
    let upload_btn = Button::with_label(&tr("upload"));
    upload_btn.add_css_class("primary-btn");
    let sidebar_btn = Button::with_label("☰");
    let account_btn = gtk::MenuButton::new();
    account_btn.set_label(&tr("account"));
    let view_btn = gtk::MenuButton::new();
    view_btn.set_label(&tr("view_menu"));
    let view_pop = gtk::Popover::new();
    view_pop.set_halign(gtk::Align::End);
    view_btn.set_popover(Some(&view_pop));
    let search_entry = Entry::new();
    search_entry.set_placeholder_text(Some(&tr("search_ph")));
    search_entry.set_width_request(240);
    search_entry.add_css_class("hv-search");
    hb.pack_start(&top_title);
    hb.pack_start(&sidebar_btn);
    hb.pack_start(&refresh_btn);
    hb.set_title_widget(Some(&search_entry));
    let sel_btn = Button::with_label(&tr("batch_select"));
    hb.pack_start(&sel_btn);
    // v2 图库切换器（MenuButton+Popover；Galleries 消息到达后重建行）
    let gallery_btn = gtk::MenuButton::new();
    let gallery_btn_label = Label::new(Some(&tr("gallery")));
    gallery_btn.set_child(Some(&gallery_btn_label));
    let gallery_pop = gtk::Popover::new();
    gallery_pop.set_halign(gtk::Align::End);
    gallery_btn.set_popover(Some(&gallery_pop));
    hb.pack_end(&gallery_btn);
    hb.pack_end(&account_btn);
    hb.pack_end(&view_btn);
    hb.pack_end(&upload_btn);

    let side = GtkBox::new(gtk::Orientation::Vertical, 6);
    side.set_width_request(230);
    side.set_margin_top(10);
    side.set_margin_start(10);

    let cats_title = Label::new(Some(&tr("cats_title")));
    cats_title.add_css_class("list-title");
    let cats_list = ListBox::new();
    cats_list.add_css_class("hv-side-list");
    let cats_scroll = ScrolledWindow::builder()
        .child(&cats_list)
        .vexpand(true)
        .height_request(230)
        .build();

    let dates_title = Label::new(Some(&tr("dates_title")));
    dates_title.add_css_class("list-title");
    let dates_list = ListBox::new();
    dates_list.add_css_class("hv-side-list");
    let dates_scroll = ScrolledWindow::builder().child(&dates_list).height_request(150).build();

    if config::get_setting("sidebar").as_deref() == Some("off") {
        side.set_visible(false);
    }
    side.append(&cats_title);
    side.append(&cats_scroll);
    side.append(&dates_title);
    side.append(&dates_scroll);

    // v2 标签筛选区（点击行=按标签过滤）
    let tags_title = Label::new(Some(&tr("tags_title")));
    tags_title.add_css_class("list-title");
    let tags_list = ListBox::new();
    tags_list.add_css_class("hv-side-list");
    let tags_scroll = ScrolledWindow::builder()
        .child(&tags_list)
        .height_request(130)
        .build();
    side.append(&tags_title);
    side.append(&tags_scroll);

    // v2.2 相册筛选区（点击行=按相册过滤；含"新建相册"入口行）
    let albums_title = Label::new(Some(&tr("albums_title")));
    albums_title.add_css_class("list-title");
    let albums_list = ListBox::new();
    albums_list.add_css_class("hv-side-list");
    let albums_scroll = ScrolledWindow::builder()
        .child(&albums_list)
        .height_request(110)
        .build();
    side.append(&albums_title);
    side.append(&albums_scroll);


    let grid = FlowBox::new();
    grid.set_selection_mode(gtk::SelectionMode::Multiple);
    grid.set_min_children_per_line(4);
    grid.set_max_children_per_line(12);
    grid.set_column_spacing(10);
    grid.set_row_spacing(10);
    grid.set_margin_top(10);
    grid.set_margin_bottom(10);
    grid.set_margin_start(10);
    grid.set_margin_end(10);
    grid.set_hexpand(true);
    grid.set_vexpand(true);
    let grid_scroll = ScrolledWindow::builder()
        .child(&grid)
        .hexpand(true)
        .vexpand(true)
        .build();

    // 列表模式容器（与网格平铺二选一展示）
    let list_box = ListBox::new();
    list_box.add_css_class("hv-side-list");
    let list_scroll = ScrolledWindow::builder()
        .child(&list_box)
        .hexpand(true)
        .vexpand(true)
        .build();
    let view_mode: Rc<Cell<u8>> = Rc::new(Cell::new(
        if config::get_setting("viewmode").as_deref() == Some("list") { 1 } else { 0 },
    ));
    // ---------- 批量选择栏（进入选择模式后显示于网格上方） ----------
    let sel_bar = GtkBox::new(gtk::Orientation::Horizontal, 8);
    sel_bar.add_css_class("sel-bar");
    let sel_count = Label::new(Some(&trf("sel_count", &["0"])));
    let sel_all_btn = Button::with_label(&tr("select_all"));
    let sel_clear_btn = Button::with_label(&tr("sel_clear"));
    let sel_filter_btn = gtk::MenuButton::new();
    let sel_filter_label = Label::new(Some(&tr("sel_filter")));
    sel_filter_btn.set_child(Some(&sel_filter_label));
    let sel_filter_pop = gtk::Popover::new();
    sel_filter_btn.set_popover(Some(&sel_filter_pop));
    let sel_target_btn = gtk::MenuButton::new();
    let sel_target_label = Label::new(Some(&format!("{}: {}", tr("sel_target"), tr("sel_target_none"))));
    sel_target_btn.set_child(Some(&sel_target_label));
    let sel_target_pop = gtk::Popover::new();
    sel_target_pop.set_halign(gtk::Align::End);
    sel_target_btn.set_popover(Some(&sel_target_pop));
    let sel_join_btn = Button::with_label(&tr("sel_join"));
    sel_join_btn.add_css_class("primary-btn");
    let sel_exit_btn = Button::with_label(&tr("sel_exit"));
    sel_bar.append(&sel_count);
    sel_bar.append(&sel_all_btn);
    sel_bar.append(&sel_clear_btn);
    sel_bar.append(&sel_filter_btn);
    sel_bar.append(&sel_target_btn);
    let sel_bar_spacer = Label::new(None);
    sel_bar_spacer.set_hexpand(true);
    sel_bar.append(&sel_bar_spacer);
    sel_bar.append(&sel_join_btn);
    sel_bar.append(&sel_exit_btn);
    sel_bar.set_visible(false);
    let library = GtkBox::new(gtk::Orientation::Vertical, 0);
    let body = GtkBox::new(gtk::Orientation::Horizontal, 0);
    body.append(&side);
    body.append(&grid_scroll);
    body.append(&list_scroll);
    grid_scroll.set_visible(view_mode.get() == 0);
    list_scroll.set_visible(view_mode.get() == 1);
    library.append(&sel_bar);
    library.append(&body);
    let status_bar = GtkBox::new(gtk::Orientation::Horizontal, 0);
    status_bar.add_css_class("hv-status");
    top_status.set_hexpand(true);
    status_bar.append(&top_status);
    library.append(&status_bar);
    // ---------- 查看器页（VC-3/VC-4） ----------
    let viewer_bar = GtkBox::new(gtk::Orientation::Horizontal, 10);
    viewer_bar.add_css_class("viewer-bar");
    let back_btn = Button::with_label(&tr("back_esc"));
    let file_label = Label::new(Some(""));
    file_label.set_hexpand(true);
    file_label.set_xalign(0.0);
    let zoom_label = Label::new(Some("100%"));
    let zoom_out = Button::with_label("-");
    let zoom_in = Button::with_label("+");
    let zoom_reset = Button::with_label("0");
    viewer_bar.append(&back_btn);
    viewer_bar.append(&file_label);
    viewer_bar.append(&zoom_out);
    viewer_bar.append(&zoom_label);
    viewer_bar.append(&zoom_in);
    viewer_bar.append(&zoom_reset);

    let pic = gtk::Picture::new();
    let fixed = Fixed::new();
    fixed.put(&pic, 0.0, 0.0);
    let pic_scroll = ScrolledWindow::builder()
        .child(&fixed)
        .hexpand(true)
        .vexpand(true)
        .build();

    let draft = Frame::new(None);
    draft.add_css_class("anno-draft");
    draft.set_visible(false);
    fixed.put(&draft, 0.0, 0.0);

    // 批注侧栏
    let anno_panel = GtkBox::new(gtk::Orientation::Vertical, 6);
    anno_panel.set_width_request(300);
    anno_panel.set_margin_top(8);
    anno_panel.set_margin_start(8);
    anno_panel.set_margin_end(8);
    // v2 一图多标签：chips 行 + 添加输入
    let tag_chips = GtkBox::new(gtk::Orientation::Horizontal, 4);
    let tag_entry = Entry::new();
    tag_entry.set_placeholder_text(Some(&tr("tag_ph")));
    tag_entry.set_hexpand(true);
    let tag_add_btn = Button::with_label(&tr("add_tag"));
    let tag_input = GtkBox::new(gtk::Orientation::Horizontal, 4);
    tag_input.append(&tag_entry);
    tag_input.append(&tag_add_btn);

    let anno_title = Label::new(Some(&trf("annotations_n", &["0"])));
    anno_title.add_css_class("list-title");
    let hint = Label::new(Some(&tr("viewer_hint")));
    hint.add_css_class("status-label");
    hint.set_wrap(true);
    hint.set_xalign(0.0);
    let anno_list = ListBox::new();
    let anno_scroll = ScrolledWindow::builder()
        .child(&anno_list)
        .vexpand(true)
        .build();

    let input_bar = GtkBox::new(gtk::Orientation::Horizontal, 6);
    let entry = Entry::new();
    entry.set_placeholder_text(Some(&tr("anno_entry_ph")));
    entry.set_hexpand(true);
    let save_btn = Button::with_label(&tr("save"));
    save_btn.add_css_class("primary-btn");
    let cancel_btn = Button::with_label(&tr("cancel"));
    input_bar.append(&entry);
    input_bar.append(&save_btn);
    input_bar.append(&cancel_btn);

    anno_panel.append(&anno_title);
    anno_panel.append(&tag_chips);
    anno_panel.append(&tag_input);
    anno_panel.append(&hint);
    anno_panel.append(&anno_scroll);
    anno_panel.append(&input_bar);

    // 格式转换区（VC-10，FR-10）
    let conv_title = Label::new(Some(&tr("convert_title")));
    conv_title.add_css_class("list-title");
    let conv_row1 = GtkBox::new(gtk::Orientation::Horizontal, 4);
    let conv_jpg = Button::with_label(&tr("conv_jpg"));
    let conv_png = Button::with_label(&tr("conv_png"));
    let conv_norm = Button::with_label(&tr("conv_norm"));
    conv_row1.append(&conv_jpg);
    conv_row1.append(&conv_png);
    conv_row1.append(&conv_norm);
    anno_panel.append(&conv_title);
    anno_panel.append(&conv_row1);

    let viewer_page = GtkBox::new(gtk::Orientation::Vertical, 0);
    let viewer_body = GtkBox::new(gtk::Orientation::Horizontal, 0);
    viewer_body.append(&pic_scroll);
    viewer_body.append(&anno_panel);
    viewer_page.append(&viewer_bar);
    viewer_page.append(&viewer_body);

    // ---------- Stack ----------
    let stack = Stack::new();
    stack.add_named(&login_wrap, Some("login"));
    stack.add_named(&library, Some("library"));
    stack.add_named(&viewer_page, Some("viewer"));

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Hermitix Vision")
        .default_width(1180)
        .default_height(760)
        .child(&stack)
        .build();
    window.set_titlebar(Some(&hb));
    window.present();

    // ---------- 状态 ----------
    let view_cell_w: std::rc::Rc<std::cell::Cell<i32>> = std::rc::Rc::new(std::cell::Cell::new(
        config::get_setting("cellsize").and_then(|s| s.parse::<i32>().ok()).unwrap_or(150),
    ));
    // 缩略图缓存总量治理（512MB，超出按 mtime 淘汰最旧）
    cache::enforce_cap(512 * 1024 * 1024);
    let mut st = AppState {
        client: Rc::new(RefCell::new(None)),
        filter: Rc::new(RefCell::new(Filter::default())),
        photos: Rc::new(RefCell::new(Vec::new())),
        grid_ids: Rc::new(RefCell::new(Vec::new())),
        next_offset: Rc::new(Cell::new(0)),
        has_more: Rc::new(Cell::new(false)),
        loading_more: Rc::new(Cell::new(false)),
        viewer: Rc::new(RefCell::new(Viewer::new())),
        gen: Arc::new(AtomicU64::new(0)),
        uploading: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        ui: ViewerUi {
            pic: pic.clone(),
            fixed: fixed.clone(),
            draft: draft.clone(),
            file_label: file_label.clone(),
            hint: hint.clone(),
            list: anno_list.clone(),
            entry: entry.clone(),
            anno_title: anno_title.clone(),
            zoom_label: zoom_label.clone(),
            pic_scroll: pic_scroll.clone(),
            anno_panel: anno_panel.clone(),
        },
        anno_boxes: Rc::new(RefCell::new(Vec::new())),
        picture_map: Rc::new(RefCell::new(HashMap::new())),
        stack: stack.clone(),
        grid: grid.clone(),
        categories_state: Rc::new(RefCell::new(Vec::new())),
        keymap: Rc::new(RefCell::new(config::load_keymap())),
        view_cell_w: view_cell_w.clone(),
        view_mode: view_mode.clone(),
        list_box: list_box.clone(),
        sel_mode: Rc::new(Cell::new(false)),
        sel_set: Rc::new(RefCell::new(HashSet::new())),
        sel_filter: Rc::new(Cell::new(0)),
        sel_target: Rc::new(RefCell::new(None)),
        sel_badges: Rc::new(RefCell::new(HashMap::new())),
        sel_cards: Rc::new(RefCell::new(HashMap::new())),
        sel_bar: sel_bar.clone(),
        sel_count: sel_count.clone(),
        sel_target_label: sel_target_label.clone(),
        sel_target_pop: sel_target_pop.clone(),
        sel_filter_label: sel_filter_label.clone(),
        sel_filter_rows: Rc::new(RefCell::new(Vec::new())),
        sel_join_btn: sel_join_btn.clone(),
        search_entry: search_entry.clone(),
        current_gallery: Rc::new(RefCell::new(String::new())),
        galleries: Rc::new(RefCell::new(Vec::new())),
            albums_state: Rc::new(RefCell::new(Vec::new())),
        gallery_btn_label: gallery_btn_label.clone(),
        gallery_pop: gallery_pop.clone(),
        tag_chips: tag_chips.clone(),
        tag_entry: tag_entry.clone(),
        tag_chip_widgets: Rc::new(RefCell::new(Vec::new())),
        anno_saving: Rc::new(Cell::new(false)),
        tx: {
            // 占位，稍后替换（tx 在下方创建）
            async_channel::unbounded::<UiMsg>().0
        },
    };

    let (tx, rx) = async_channel::unbounded::<UiMsg>();
    st.tx = tx.clone();

    // ---------- 记住我：启动时验证已存 token，成功直进图库 ----------
    if let Some((srv, tok)) = auto_login.clone() {
        let al_tx = tx.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                let client = ApiClient::new(&srv, &tok);
                if let Some(r) = config::get_setting("refresh") {
                    if !r.is_empty() {
                        client.set_refresh(&r);
                    }
                }
                match client.dates(None).await {
                    Ok(_) => {
                        let _ = al_tx.try_send(UiMsg::LoggedIn { client });
                    }
                    Err(e) => {
                        // 自审：失败原因区分——服务不可达≠token 过期（提示语误导修复）
                        let msg = if e.contains("__SESSION_EXPIRED__") || e.contains("无效或已过期") {
                            tr("session_expired").to_string()
                        } else {
                            format!("{}: {}", tr("server_unreachable"), e)
                        };
                        let _ = al_tx.try_send(UiMsg::LoginStatus(msg));
                    }
                }
            });
        });
    }

    // 跨进程唤起：第二实例经 TCP 端口锁发 "show" → present 主窗口（单实例，用户裁定）
    {
        let app_ext = app.clone();
        glib::spawn_future_local(async move {
            while let Ok(m) = external.recv().await {
                match m {
                    ExternalMsg::Present => {
                        if let Some(w) = app_ext.windows().first() {
                            w.present();
                        }
                    }
                }
            }
        });
    }

    // 键盘可达：FlowBox 原生方向键导航 + Enter 激活（打开照片/选择模式勾选）
    {
        let st_ka = st.clone();
        grid.connect_child_activated(move |_fb, child| {
            let idx = child.index() as usize;
            let pid_opt = st_ka.grid_ids.borrow().get(idx).cloned();
            let Some(pid) = pid_opt else { return };
            if st_ka.sel_mode.get() {
                sel_toggle(&st_ka, &pid);
            } else {
                let pos = st_ka.photos.borrow().iter().position(|p| p.id == pid);
                if let Some(i) = pos {
                    st_ka.open_viewer(i);
                }
            }
        });
    }

    // 滚动加载更多（网格与列表两个滚动容器共享同一分页状态）
    {
        let st_gm = st.clone();
        let adj = grid_scroll.vadjustment();
        adj.connect_value_changed(move |a| {
            let upper = a.upper();
            let page = a.page_size();
            let val = a.value();
            let near_bottom = val + page >= upper - 400.0;
            if near_bottom && st_gm.has_more.get() && !st_gm.loading_more.get() && upper > page {
                st_gm.loading_more.set(true);
                let Some(client) = st_gm.client.borrow().clone() else { return };
                let filter = st_gm.filter.borrow().clone();
                let tx = st_gm.tx.clone();
                let off = st_gm.next_offset.get();
                spawn_load_more(client, filter, off, tx);
            }
        });
    }
    {
        let st_lm = st.clone();
        let adj = list_scroll.vadjustment();
        adj.connect_value_changed(move |a| {
            let upper = a.upper();
            let page = a.page_size();
            let val = a.value();
            let near_bottom = val + page >= upper - 400.0;
            if near_bottom && st_lm.has_more.get() && !st_lm.loading_more.get() && upper > page {
                st_lm.loading_more.set(true);
                let Some(client) = st_lm.client.borrow().clone() else { return };
                let filter = st_lm.filter.borrow().clone();
                let tx = st_lm.tx.clone();
                let off = st_lm.next_offset.get();
                spawn_load_more(client, filter, off, tx);
            }
        });
    }

    // 自审：窗口 X 关闭数据保护——查看器打开且有未完成批注时需确认（防草稿静默丢失）
    {
        let win_parent = window.clone();
        let win_destroy = window.clone();
        let st_cg = st.clone();
        win_parent.connect_close_request(move |_| {
            let in_viewer = st_cg.stack.visible_child_name().as_deref() == Some("viewer");
            let pending = st_cg.viewer.borrow().pending_region.is_some() || st_cg.viewer.borrow().editing.is_some();
            if !(in_viewer && pending) {
                return glib::Propagation::Proceed;
            }
            let ad = gtk::AlertDialog::builder()
                .modal(true)
                .message(tr("close_guard_title"))
                .detail(tr("close_guard_detail"))
                .buttons([tr("cancel"), tr("close_anyway")])
                .cancel_button(0)
                .default_button(0)
                .build();
            let w2 = win_destroy.clone();
            ad.choose(Some(&win_destroy), gio::Cancellable::NONE, move |res| {
                if matches!(res, Ok(1)) {
                    w2.destroy();
                }
            });
            glib::Propagation::Stop
        });
    }

    // 自审：滚轮缩放（图片查看器通用手势；此前仅 +/- 键）——viewer 可见时滚轮上=放大 下=缩小
    {
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        let st_wz = st.clone();
        let zoom_label_wz = zoom_label.clone();
        scroll.connect_scroll(move |_c, _dx, dy| {
            if st_wz.stack.visible_child_name().as_deref() != Some("viewer") {
                return glib::Propagation::Proceed;
            }
            let factor = if dy > 0.0 { 1.0 / ZOOM_STEP } else { ZOOM_STEP };
            st_wz.zoom(factor);
            // 滚轮缩放后同步缩放标签（与 +/- 键一致）
            let z = st_wz.viewer.borrow().zoom;
            zoom_label_wz.set_text(&format!("{}%", (z * 100.0) as i32));
            glib::Propagation::Stop
        });
        pic_scroll.add_controller(scroll);
    }
    // 自审：双击复位缩放（图片查看器通用惯例）
    {
        let dbl = gtk::GestureClick::new();
        dbl.set_button(gdk::BUTTON_PRIMARY);
        let st_dbl = st.clone();
        let zoom_label_dbl = zoom_label.clone();
        dbl.connect_pressed(move |g, n_press, _x, _y| {
            if n_press == 2 && st_dbl.stack.visible_child_name().as_deref() == Some("viewer") {
                st_dbl.zoom_reset();
                zoom_label_dbl.set_text("100%");
                g.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        pic_scroll.add_controller(dbl);
    }

    // ---------- 消息循环 ----------
    let st_loop = st.clone();
    let login_status_loop = login_status.clone();
    let cats_list_loop = cats_list.clone();
    let dates_list_loop = dates_list.clone();
    let tags_list_loop = tags_list.clone();
    let albums_list_loop = albums_list.clone();
    let _list_box_loop = list_box.clone();
    let top_status_loop = top_status.clone();
    let zoom_label_loop = zoom_label.clone();
    let _view_cell_w_tx = view_cell_w.clone();
    glib::spawn_future_local(async move {
        while let Ok(msg) = rx.recv().await {
            match msg {
                UiMsg::LoginStatus(s) => login_status_loop.set_text(&s),
                UiMsg::LibraryStatus(s) => {
                    if s.contains("__SESSION_EXPIRED__") {
                        force_logout_to_login(&st_loop);
                    } else {
                        top_status_loop.set_text(&s);
                    }
                }
                UiMsg::LoggedIn { client } => {
                    *st_loop.client.borrow_mut() = Some(client.clone());
                    // 自审：清空过期提示（强制登出的「会话过期」曾残留到重新登录后——轮 246）
                    st_loop.ui.hint.set_text("");
                    st_loop.stack.set_visible_child_name("library");
                    // v2：先拉图库列表（Galleries 消息里选库并触发加载）
                    let cl = client.clone();
                    let txg = st_loop.tx.clone();
                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .expect("tokio runtime");
                        rt.block_on(async move {
                            // 自审：错误传播（静默吞错曾让图库列表/对话框空渲染——轮 240 同款）
            let items = match cl.galleries().await {
                Ok(v) => v,
                Err(e) => {
                    log_err("api", &e);
                    let _ = txg.try_send(UiMsg::LibraryStatus(e));
                    Vec::new()
                }
            };
                            let _ = txg.try_send(UiMsg::Galleries { items });
                        });
                    });
                }
                UiMsg::Library { dates, categories, tags, albums } => {
                    // 分类状态 + 键位默认（按创建顺序补 1-9）
                    *st_loop.categories_state.borrow_mut() = categories.clone();
                    {
                        let mut map = st_loop.keymap.borrow_mut();
                        config::ensure_defaults(&mut map, &categories);
                        config::save_keymap(&map);
                    }
                    dates_list_loop.remove_all();
                    for d in &dates {
                        let row = Label::new(Some(d));
                        row.set_xalign(0.0);
                        row.set_margin_start(6);
                        row.add_css_class("side-row");
                        let lb = ListBoxRow::new();
                        lb.set_child(Some(&row));
                        let click_f = st_loop.filter.clone();
                        let day = d.clone();
                        lb.connect_activate(move |_| {
                            let mut cur = click_f.borrow_mut();
                            cur.date = if cur.date.as_deref() == Some(day.as_str()) { None } else { Some(day.clone()) };
                        });
                        dates_list_loop.append(&lb);
                    }
                    cats_list_loop.remove_all();
                    {
                        let row = Label::new(Some(&format!("● {}", tr("all"))));
                        row.set_xalign(0.0);
                        row.set_margin_start(6);
                        row.add_css_class("side-row");
                        let lb = ListBoxRow::new();
                        lb.set_child(Some(&row));
                        let click_f = st_loop.filter.clone();
                        lb.connect_activate(move |_| {
                            *click_f.borrow_mut() = Filter::default();
                        });
                        cats_list_loop.append(&lb);
                    }
                    {
                        let row = Label::new(Some(&format!("● {}", tr("uncategorized"))));
                        row.set_xalign(0.0);
                        row.set_margin_start(6);
                        row.add_css_class("side-row");
                        let lb = ListBoxRow::new();
                        lb.set_child(Some(&row));
                        let click_f = st_loop.filter.clone();
                        lb.connect_activate(move |_| {
                            let mut cur = click_f.borrow_mut();
                            cur.uncategorized = !cur.uncategorized;
                            cur.category_id = None;
                        });
                        cats_list_loop.append(&lb);
                    }
                    for c in &categories {
                        build_category_row(&st_loop, &cats_list_loop, c);
                    }
                    // ＋ 新建分类…（对话框：名称+色板；桌面惯例，无常驻输入框）
                    {
                        let add_row = Label::new(Some(&tr("add_category")));
                        add_row.set_xalign(0.0);
                        add_row.set_margin_start(6);
                        add_row.add_css_class("side-row");
                        add_row.add_css_class("hv-secondary");
                        let lb = ListBoxRow::new();
                        lb.set_child(Some(&add_row));
                        let st_add = st_loop.clone();
                        lb.connect_activate(move |_| open_category_dialog(&st_add, None));
                        cats_list_loop.append(&lb);
                    }
                    // 目标分类菜单重建（分类集变化后）
                    rebuild_target_menu(&st_loop);
                    // v2 标签筛选区（点击行=切换标签过滤）
                    tags_list_loop.remove_all();
                    for t in &tags {
                        let row = ListBoxRow::new();
                        let row_l = Label::new(Some(&format!("#{} ({})", t.name, t.photo_count)));
                        row_l.set_xalign(0.0);
                        row_l.set_margin_start(6);
                        row_l.add_css_class("side-row");
                        row.set_child(Some(&row_l));
                        let st_tag = st_loop.clone();
                        let tid = t.id.clone();
                        row.connect_activate(move |_| {
                            let mut cur = st_tag.filter.borrow_mut();
                            cur.tag_id = if cur.tag_id.as_deref() == Some(tid.as_str()) { None } else { Some(tid.clone()) };
                        });
                        tags_list_loop.append(&row);
                        // VC-21: 右键删除标签（ctx 菜单=显式动作）
                        let st_del = st_loop.clone();
                        let tid_del = t.id.clone();
                        let row_g = row.clone();
                        let gesture = gtk::GestureClick::new();
                        gesture.set_button(gdk::BUTTON_SECONDARY);
                        gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
                        gesture.connect_pressed(move |g2, _n, x, y| {
                            if g2.current_button() != gdk::BUTTON_SECONDARY {
                                return;
                            }
                            let st_d = st_del.clone();
                            let tid_d = tid_del.clone();
                            let items = vec![ctx(tr("tag_delete"), move || {
                                // 自审：标签删除确认（移除自全部照片不可恢复——与批注/照片删除同级防护线）
                                let Some(win_t) = main_window(&st_d) else { return };
                                let ad_t = gtk::AlertDialog::builder()
                                    .modal(true)
                                    .message(tr("tag_delete"))
                                    .detail(tr("tag_delete_detail"))
                                    .buttons([tr("cancel"), tr("del_photo_btn")])
                                    .cancel_button(0)
                                    .default_button(0)
                                    .build();
                                let st_t = st_d.clone();
                                let tid_t = tid_d.clone();
                                ad_t.choose(Some(&win_t), gio::Cancellable::NONE, move |res_t| {
                                    if matches!(res_t, Ok(1)) {
                                        delete_tag_by_id(&st_t, &tid_t);
                                    }
                                });
                            })];
                            show_ctx_menu(&row_g, x, y, items);
                        });
                        row.add_controller(gesture);
                    }
                    // v2.2 相册筛选区（点击行=切换相册过滤）
                    *st_loop.albums_state.borrow_mut() = albums.clone();
                    albums_list_loop.remove_all();
                    for a in albums.iter() {
                        let row = ListBoxRow::new();
                        let row_l = Label::new(Some(&format!("{} ({})", a.name, a.photo_count)));
                        row_l.set_xalign(0.0);
                        row_l.set_margin_start(6);
                        row_l.add_css_class("side-row");
                        row.set_child(Some(&row_l));
                        let st_al = st_loop.clone();
                        let aid = a.id.clone();
                        row.connect_activate(move |_| {
                            let mut cur = st_al.filter.borrow_mut();
                            cur.album_id = if cur.album_id.as_deref() == Some(aid.as_str()) { None } else { Some(aid.clone()) };
                        });
                        albums_list_loop.append(&row);
                        // 行右键：重命名/删除
                        let st_r = st_loop.clone();
                        let a_r = a.clone();
                        let row_g = row.clone();
                        let gesture = gtk::GestureClick::new();
                        gesture.set_button(gdk::BUTTON_SECONDARY);
                        gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
                        gesture.connect_pressed(move |g, _n, x, y| {
                            if g.current_button() != gdk::BUTTON_SECONDARY {
                                return;
                            }
                            let mut items: Vec<(String, Box<dyn Fn()>)> = Vec::new();
                            let st_rn = st_r.clone();
                            let a_rn = a_r.clone();
                            items.push((tr("rename_album").to_string(), Box::new(move || {
                                open_album_dialog(&st_rn, Some(a_rn.clone()));
                            })));
                            let st_dl = st_r.clone();
                            let a_dl = a_r.clone();
                            items.push((tr("delete").to_string(), Box::new(move || {
                                let Some(win) = main_window(&st_dl) else { return };
                                let ad = gtk::AlertDialog::builder()
                                    .modal(true)
                                    .message(tr("del_album_title"))
                                    .detail(tr("del_album_detail"))
                                    .buttons([tr("cancel"), tr("del_photo_btn")])
                                    .cancel_button(0)
                                    .default_button(1)
                                    .build();
                                let st_d = st_dl.clone();
                                let a_d = a_dl.clone();
                                ad.choose(Some(&win), gio::Cancellable::NONE, move |res| {
                                    if !matches!(res, Ok(1)) { return; }
                                    {
                                        // 自审：删除的相册若是当前过滤器——先清悬挂过滤
                                        let mut cur = st_d.filter.borrow_mut();
                                        if cur.album_id.as_deref() == Some(a_d.id.as_str()) {
                                            cur.album_id = None;
                                        }
                                    }
                                    let Some(client) = st_d.client.borrow().clone() else { return };
                                    let filter = st_d.filter.borrow().clone();
                                    let tx = st_d.tx.clone();
                                    let aid2 = a_d.id.clone();
                                    std::thread::spawn(move || {
                                        let rt = tokio::runtime::Builder::new_current_thread()
                                            .enable_all()
                                            .build()
                                            .expect("tokio runtime");
                                        rt.block_on(async move {
                                            match client.delete_album(&aid2).await {
                                                Ok(()) => {
                                                    let _ = tx.try_send(UiMsg::LibraryStatus(tr("del_album_done").to_string()));
                                                    spawn_load_library(client, filter, tx);
                                                }
                                                Err(e) => {
                                                    let _ = tx.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                                                }
                                            }
                                        });
                                    });
                                });
                            })));
                            let ctx_items: Vec<CtxItem> = items
                                .into_iter()
                                .map(|(label, action)| CtxItem { label, action: std::cell::RefCell::new(Some(action)) })
                                .collect();
                            show_ctx_menu(&row_g, x, y, ctx_items);
                        });
                        row.add_controller(gesture);
                    }
                    // 新建相册入口行
                    let add_row = Label::new(Some(&format!("{} {}", "+", tr("new_album"))));
                    add_row.set_xalign(0.0);
                    add_row.set_margin_start(6);
                    add_row.add_css_class("side-row");
                    let lb_add = gtk::ListBoxRow::new();
                    lb_add.set_child(Some(&add_row));
                    let st_add = st_loop.clone();
                    lb_add.connect_activate(move |_| open_album_dialog(&st_add, None));
                    albums_list_loop.append(&lb_add);
                }
                UiMsg::Galleries { items } => {
                    *st_loop.galleries.borrow_mut() = items.clone();
                    let cur = st_loop.current_gallery.borrow().clone();
                    let pick = items.iter().find(|g| Some(g.id.as_str()) == Some(cur.as_str())).cloned();
                    if let Some(g) = pick.or_else(|| items.first().cloned()) {
                        *st_loop.current_gallery.borrow_mut() = g.id.clone();
                        {
                            let mut cur = st_loop.filter.borrow_mut();
                            // 同上：图库切换全量清理（防旧图库过滤器残留）
                            cur.gallery_id = Some(g.id.clone());
                            cur.tag_id = None;
                            cur.category_id = None;
                            cur.album_id = None;
                            cur.uncategorized = false;
                            cur.date = None;
                        }
                    }
                    rebuild_galleries_menu(&st_loop);
                    let f = st_loop.filter.borrow().clone();
                    if let Some(client) = st_loop.client.borrow().clone() {
                        spawn_load_library(client, f, st_loop.tx.clone());
                    }
                }
                UiMsg::PhotoTags { photo_id, items } => {
                    let cur = st_loop.viewer.borrow().current_id.clone();
                    if cur != photo_id {
                        continue;
                    }
                    {
                        let mut widgets = st_loop.tag_chip_widgets.borrow_mut();
                        let chips = st_loop.tag_chips.clone();
                        for w in widgets.drain(..) {
                            chips.remove(&w);
                        }
                        for t in &items {
                            let chip = GtkBox::new(gtk::Orientation::Horizontal, 2);
                            chip.add_css_class("tag-chip");
                            let l = Label::new(Some(&format!("#{}", t.name)));
                            l.add_css_class("hv-count");
                            chip.append(&l);
                            let x = Button::with_label("×");
                            x.add_css_class("hv-count");
                            let st_x = st_loop.clone();
                            let tid = t.id.clone();
                            let pid_cur = cur.clone();
                            x.connect_clicked(move |_| {
                                if let Some(client) = st_x.client.borrow().clone() {
                                    let tx = st_x.tx.clone();
                                    let pid = pid_cur.clone();
                                    let tid2 = tid.clone();
                                    // 自审：刷新用的 Send 值在进线程前提取（Rc 不可跨线程）
                                    let client_after = st_x.client.borrow().clone();
                                    let f_after = st_x.filter.borrow().clone();
                                    std::thread::spawn(move || {
                                        let rt = tokio::runtime::Builder::new_current_thread()
                                            .enable_all()
                                            .build()
                                            .expect("tokio runtime");
                                        rt.block_on(async move {
                                            match client.remove_photo_tag(&pid, &tid2).await {
                                                Ok(()) => {
                                                    // 自审：错误传播（轮 241）
                                                    let items = match client.photo_tags(&pid).await {
                                                        Ok(v) => v,
                                                        Err(e) => {
                                    log_err("api", &e);
                    let _ = tx.try_send(UiMsg::LibraryStatus(e));
                                    Vec::new()
                                                        }
                                                    };
                                                    let _ = tx.try_send(UiMsg::PhotoTags { photo_id: pid, items });
                                                    // 自审：库刷新移到变更成功之后（轮 238 曾置于请求前——刷到的是变更前数据，轮 242 重排）
                                                    if let Some(c) = client_after {
                                                        spawn_load_library(c, f_after, tx.clone());
                                                    }
                                                }
                                                Err(e) => {
                                                    log_err("api", &e);
                    let _ = tx.try_send(UiMsg::LibraryStatus(e));
                                                }
                                            }
                                        });
                                    });
                            }
                            });
                            chip.append(&x);
                            chips.append(&chip);
                            widgets.push(chip.upcast::<gtk::Widget>());
                        }
                    }
                }
                UiMsg::Photos { items, replace } => {
                    log_app(&format!("photos received: {} items (replace={})", items.len(), replace));
                    // 空态提示：替换加载且结果为空 → 状态栏给出可操作指引
                    // 自审：分流文案——过滤无结果（清过滤器）vs 空图库（去上传）此前混为一谈
                    if replace && items.is_empty() {
                        let f = st_loop.filter.borrow().clone();
                        let filtering = f.category_id.is_some() || f.tag_id.is_some() || f.album_id.is_some()
                            || f.date.is_some() || f.q.is_some() || f.uncategorized;
                        let msg = if filtering {
                            tr("no_photos_hint").to_string()
                        } else {
                            tr("gallery_empty_hint").to_string()
                        };
                        let _ = st_loop.tx.try_send(UiMsg::LibraryStatus(msg));
                    }
                    // 分页状态推进（滚动加载更多）
                    if replace {
                        st_loop.next_offset.set(items.len() as u32);
                        st_loop.has_more.set(items.len() as u32 == PAGE_SIZE);
                        st_loop.loading_more.set(false);
                        // 缩略图缓存孤儿清理（库重载后以现存 id 集为准）
                        let thumb_ids: std::collections::HashSet<String> = items.iter().map(|p| p.id.clone()).collect();
                        let removed_n = cache::retain_only(&thumb_ids);
                        if removed_n > 0 {
                            log_app(&format!("thumb cache orphans removed: {}", removed_n));
                        }
                        // 选择集修剪：仅保留仍存在的照片（删除后残留选择会污染后续批量操作）
                        let valid: std::collections::HashSet<String> = items.iter().map(|p| p.id.clone()).collect();
                        st_loop.sel_set.borrow_mut().retain(|id| valid.contains(id));
                    } else {
                        let prev = st_loop.next_offset.get();
                        st_loop.next_offset.set(prev + items.len() as u32);
                        st_loop.has_more.set(items.len() as u32 == PAGE_SIZE);
                        st_loop.loading_more.set(false);
                    }
                    if replace {
                        st_loop.gen.fetch_add(1, Ordering::SeqCst);
                        *st_loop.photos.borrow_mut() = items.clone();
                    } else {
                        st_loop.photos.borrow_mut().extend(items.iter().cloned());
                    }
                    render_photos(&st_loop, &items, replace);
                }
                UiMsg::Thumb { id, bytes, full } => {
                    // 网格单元
                    match gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes.clone())) {
                        Ok(texture) => {
                            if let Some(pic) = st_loop.picture_map.borrow().get(&id) {
                                pic.set_paintable(Some(&texture));
                            }
                            // 查看器同步回填
                            let viewer_id = st_loop.viewer.borrow().current_id.clone();
                            if viewer_id == id {
                                st_loop.set_viewer_texture(&id, bytes);
                                zoom_label_loop.set_text(&format!("{}%", (st_loop.viewer.borrow().zoom * 100.0) as i32));
                            }
                        }
                        Err(_) => {
                            // 自审：原图解码失败（webp/tiff/heic 等 gdk-pixbuf 不支持的格式）——轮 114 全画质的回归面：
                            // 原图能下载但解码不了 → 回退到缩略图（服务端生成的 JPEG，必定可解码）
                            let _ = st_loop.tx.try_send(UiMsg::ThumbFailed { id: id.clone(), full });
                            if full && st_loop.viewer.borrow().current_id == id {
                                if let Some(client) = st_loop.client.borrow().clone() {
                                    let gen = st_loop.gen.load(Ordering::SeqCst);
                                    spawn_thumb_loader(client, vec![id.clone()], gen, st_loop.gen.clone(), st_loop.tx.clone(), false);
                                }
                            }
                        }
                    }
                }
                UiMsg::ThumbFailed { id, full } => {
                    // 自审：加载失败——查看器给出明确反馈（此前无限停留在加载中）；
                    // full 模式的失败不应立刻打扰用户（已触发缩略图回退，回退也失败才提示）
                    if st_loop.viewer.borrow().current_id == id && !full {
                        st_loop.ui.hint.set_text(&tr("load_failed"));
                    }
                }
                UiMsg::Annotations { photo_id, items } => {
                    let is_current = st_loop.viewer.borrow().current_id == photo_id;
                    if is_current {
                        st_loop.viewer.borrow_mut().annotations = items.clone();
                        st_loop.reposition_boxes();
                        st_loop.refresh_anno_list();
                    }
                }
                UiMsg::AnnoSaved { a } => {
                    // 自审：保存飞行中导航的跨照片竞态——批注归属照片与当前查看照片不符时丢弃（UI 层）
                    let current_ok = st_loop.viewer.borrow().current_id == a.photo_id;
                    if !current_ok {
                        // 自审：批注变更影响网格 anno_count——库刷新（原 annos_dirty 是死代码，轮 238） // 数据已入库，UI 不适用当前照片
                        if let Some(c) = st_loop.client.borrow().clone() {
                            let f = st_loop.filter.borrow().clone();
                            let t = st_loop.tx.clone();
                            spawn_load_library(c, f, t);
                        }
                        st_loop.anno_saving.set(false);
                    } else {
                    {
                        let mut v = st_loop.viewer.borrow_mut();
                        if let Some(editing) = v.editing.clone() {
                            if let Some(existing) = v.annotations.iter_mut().find(|x| x.id == editing) {
                                *existing = a.clone();
                            }
                            v.editing = None;
                        } else {
                            v.annotations.push(a.clone());
                        }
                        v.pending_region = None;
                    }
                    // 自审：批注变更影响网格 anno_count——库刷新（原 annos_dirty 是死代码，轮 238）
                    if let Some(c) = st_loop.client.borrow().clone() {
                        let f = st_loop.filter.borrow().clone();
                        let t = st_loop.tx.clone();
                        spawn_load_library(c, f, t);
                    }
                    st_loop.anno_saving.set(false);
                    st_loop.ui.entry.set_text("");
                    st_loop.ui.hint.set_text(&tr("anno_saved"));
                    st_loop.reposition_boxes();
                    st_loop.refresh_anno_list();
                    }
                }
                UiMsg::AnnoDone(id) => {
                    st_loop.viewer.borrow_mut().annotations.retain(|x| x.id != id);
                    // 自审：批注变更影响网格 anno_count——库刷新（原 annos_dirty 是死代码，轮 238）
                    if let Some(c) = st_loop.client.borrow().clone() {
                        let f = st_loop.filter.borrow().clone();
                        let t = st_loop.tx.clone();
                        spawn_load_library(c, f, t);
                    }
                    st_loop.ui.hint.set_text(&tr("anno_deleted"));
                    st_loop.reposition_boxes();
                    st_loop.refresh_anno_list();
                }
                UiMsg::AnnoFailed(e) => {
                    log_err("anno_save", &e);
                    st_loop.anno_saving.set(false);
                    st_loop.ui.hint.set_text(&trf("anno_failed", &[&e]));
                }
            }
        }
    });

    // ---------- 登录按钮 ----------
    let tx_login = tx.clone();
    let server_for_login = server_entry.clone();
    let user_for_login = user_entry.clone();
    let pass_for_login = pass_entry.clone();
    login_btn.connect_clicked(move |_| {
        let base = server_for_login.text().trim().to_string();
        let user = user_for_login.text().trim().to_string();
        let pass = pass_for_login.text().trim().to_string();
        if base.is_empty() || user.is_empty() || pass.is_empty() {
            let _ = tx_login.try_send(UiMsg::LoginStatus(tr("err_empty")));
            return;
        }
        let tx_w = tx_login.clone();
        login_status.set_text(&tr("logging_in"));
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                match auth::login_full(&base, &user, &pass).await {
                    Ok((token, refresh)) => {
                        config::set_setting("token", &token);
                        config::set_setting("refresh", &refresh);
                        config::set_setting("server", &base);
                        let client = ApiClient::new(&base, &token);
                        client.set_refresh(&refresh);
                        let _ = tx_w.try_send(UiMsg::LoggedIn { client });
                    }
                    Err(e) => {
                        let _ = tx_w.try_send(UiMsg::LoginStatus(trf("login_failed", &[&e])));
                    }
                }
            });
        });
    });

    // ---------- 拖拽上传（VC-11） + 上传按钮文件对话框 ----------
    {
        let st_up = st.clone();
        let collect_and_upload = |files: Vec<gio::File>, st: &AppState, tx: &async_channel::Sender<UiMsg>| {
        // 自审：记录上传目录（下次 FileDialog 打开同目录）
        if let Some(first) = files.first() {
            if let Some(parent) = first.parent() {
                if let Some(pstr) = parent.path().and_then(|p| p.to_str().map(String::from)) {
                    config::set_setting("last_upload_dir", &pstr);
                }
            }
        }
            let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
            for f in files {
                let path = f.path();
                let Some(path) = path else { continue };
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "upload.img".into());
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                let ok_ext = ["jpg", "jpeg", "png", "gif", "webp", "heic", "bmp", "tiff"].contains(&ext.as_str());
                if !ok_ext {
                    let _ = tx.try_send(UiMsg::LibraryStatus(trf("skip_non_image", &[&name])));
                    continue;
                }
                match std::fs::read(&path) {
                    Ok(bytes) => entries.push((name, bytes)),
                    Err(e) => {
                        let _ = tx.try_send(UiMsg::LibraryStatus(trf("read_fail", &[&name, &e.to_string()])));
                    }
                }
            }
            st.upload_files(entries);
        };

        // 拖拽：接受 gio::File（多选拼 GdkFileList）
        let drop = gtk::DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
        let st_drop = st_up.clone();
        let tx_drop = tx.clone();
        drop.connect_drop(move |_, value, _x, _y| {
            let mut files: Vec<gio::File> = Vec::new();
            if let Ok(list) = value.get::<gdk::FileList>() {
                files.extend(list.files());
            } else if let Ok(single) = value.get::<gio::File>() {
                files.push(single);
            }
            if files.is_empty() {
                return false;
            }
            collect_and_upload(files, &st_drop, &tx_drop);
            true
        });
        grid_scroll.add_controller(drop);

        // 上传按钮：文件对话框（多选）
        let st_dlg = st.clone();
        let tx_dlg = tx.clone();
        let win_for_dlg = window.clone();
        upload_btn.connect_clicked(move |_| {
            let dialog = gtk::FileDialog::new();
            // 自审：记住上次上传目录（配置持久化；无记录时系统默认）
            if let Some(last_dir) = config::get_setting("last_upload_dir") {
                let gf = gio::File::for_path(&last_dir);
                dialog.set_initial_folder(Some(&gf));
            }
            let st_d = st_dlg.clone();
            let tx_d = tx_dlg.clone();
            let win = win_for_dlg.clone();
            dialog.open_multiple(Some(&win), None::<&gio::Cancellable>, move |result: Result<gio::ListModel, glib::Error>| {
                if let Ok(list) = result {
                    let mut files: Vec<gio::File> = Vec::new();
                    for i in 0..list.n_items() {
                        if let Some(item) = list.item(i) {
                            if let Ok(f) = item.downcast::<gio::File>() {
                                files.push(f);
                            }
                        }
                    }
                    collect_and_upload(files, &st_d, &tx_d);
                }
            });
        });
    }

    // ---------- 刷新按钮 ----------
    let refresh_client = st.client.clone();
    let refresh_filter = st.filter.clone();
    let refresh_tx = tx.clone();
    refresh_btn.connect_clicked(move |_| {
        if let Some(client) = refresh_client.borrow().clone() {
            let f = refresh_filter.borrow().clone();
            spawn_load_library(client, f, refresh_tx.clone());
        }
    });

    // ---------- 搜索（Enter 触发，文件名+批注内容） ----------
    {
        let se_f = st.filter.clone();
        let se_client = st.client.clone();
        let se_tx = tx.clone();
        search_entry.connect_activate(move |e| {
            let text = e.text().trim().to_string();
            let mut f = se_f.borrow_mut();
            f.q = if text.is_empty() { None } else { Some(text) };
            drop(f);
            if let Some(client) = se_client.borrow().clone() {
                spawn_load_library(client, se_f.borrow().clone(), se_tx.clone());
            }
        });
    }

    // ---------- 侧栏折叠 ----------
    {
        let sb_side = side.clone();
        let _sb_btn = sidebar_btn.clone();
        sidebar_btn.connect_clicked(move |_| {
            let vis = !sb_side.is_visible();
            sb_side.set_visible(vis);
            config::set_setting("sidebar", if vis { "on" } else { "off" });
        });
    }

    // ---------- 一键导出（图片 + 批注 JSON） ----------
        let ex_st = st.clone();
        let ex_tx = tx.clone();
        let run_export: Rc<dyn Fn()> = Rc::new(move || {
            // 自审：双选择体系统一——批量模式读 sel_set（此前批量选择无法导出），普通模式读 FlowBox 选择
            // 自审：携带格式（导出扩展名按真实格式——PNG 不再误写 .jpg）
            let all_ph: Vec<Photo> = ex_st.photos.borrow().clone();
            let ids: Vec<(String, String)> = if ex_st.sel_mode.get() {
                ex_st.sel_set.borrow().iter().filter_map(|id| {
                    all_ph.iter().find(|p| &p.id == id).map(|p| (p.id.clone(), p.format.clone().unwrap_or_else(|| "jpg".into())))
                }).collect()
            } else {
                let sel_idx: Vec<usize> = ex_st.grid.selected_children().iter().filter_map(|fc| Some(fc.index() as usize)).collect();
                sel_idx.iter().filter_map(|i| all_ph.get(*i).map(|p| (p.id.clone(), p.format.clone().unwrap_or_else(|| "jpg".into())))).collect()
            };
            if ids.is_empty() {
                ex_st.ui.hint.set_text(&tr("export_sel"));
                return;
            }
            let client = match ex_st.client.borrow().clone() { Some(c) => c, None => return };
            let tx2 = ex_tx.clone();
            let dlg = gtk::FileDialog::new();
            dlg.set_title(&tr("export"));
            dlg.select_folder(gtk::Window::NONE, gio::Cancellable::NONE, move |res| {
                let dir = match res { Ok(f) => f, Err(_) => return };
                let dir_path = dir.path().unwrap_or_default();
                let client = client.clone();
                let ids = ids.clone();
                let tx2 = tx2.clone();
                std::thread::spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
                    rt.block_on(async move {
                        let mut okn: u32 = 0;
                        for (i, (id, ext)) in ids.iter().enumerate() {
                            if let (Ok(bytes), Ok(annos)) = (client.original_bytes(id).await, client.list_annotations(id).await) {
                                let base = id.clone();
                                let short: String = base.chars().take(8).collect();
                                let _ = std::fs::write(dir_path.join(format!("{}_{}.{}", i + 1, short, if ext.is_empty() { "jpg".to_string() } else { ext.clone() })), &bytes);
                                let _ = std::fs::write(dir_path.join(format!("{}_{}.annotations.json", i + 1, short)), serde_json::to_vec_pretty(&annos).unwrap_or_default());
                                okn += 1;
                            }
                        }
                        let _ = tx2.try_send(UiMsg::LibraryStatus(trf("export_done", &[&okn.to_string(), &dir_path.display().to_string()])));
                    });
                });
            });
        });

    // ---------- 视图菜单（平铺/列表 + 缩略图大小 + 全选/导出） ----------
    {
        let vp_list = ListBox::new();
        vp_list.set_width_request(180);
        vp_list.add_css_class("hv-menu");
        view_pop.set_child(Some(&vp_list));
        let mode_marks: Rc<RefCell<Vec<(u8, gtk::Label, String)>>> = Rc::new(RefCell::new(Vec::new()));
        let size_marks: Rc<RefCell<Vec<(i32, gtk::Label, String)>>> = Rc::new(RefCell::new(Vec::new()));
        let refresh_marks = {
            let vm = view_mode.clone();
            let vc = view_cell_w.clone();
            let mm = mode_marks.clone();
            let sm = size_marks.clone();
            move || {
                let cur_m = vm.get();
                for (val, l, base) in mm.borrow().iter() {
                    let t = if cur_m == *val { format!("◉ {}", base) } else { format!("○ {}", base) };
                    l.set_text(&t);
                }
                let cur_s = vc.get();
                for (val, l, base) in sm.borrow().iter() {
                    let t = if cur_s == *val { format!("◉ {}", base) } else { format!("○ {}", base) };
                    l.set_text(&t);
                }
            }
        };
        let add_menu_row = {
            let vp_list = vp_list.clone();
            let refresh_marks = refresh_marks.clone();
            let pop = view_pop.clone();
            move |base: &str, action: Box<dyn Fn()>| -> gtk::Label {
                let row = gtk::ListBoxRow::new();
                let l = Label::new(Some(base));
                l.set_xalign(0.0);
                l.set_margin_start(10);
                l.set_margin_end(10);
                l.set_margin_top(6);
                l.set_margin_bottom(6);
                row.set_child(Some(&l));
                let pop_c = pop.clone();
                let refresh_c = refresh_marks.clone();
                row.connect_activate(move |_| {
                    action();
                    refresh_c();
                    pop_c.popdown();
                });
                vp_list.append(&row);
                l
            }
        };
        // 展示方式：平铺 / 列表
        {
            let vm = view_mode.clone();
            let gs = grid_scroll.clone();
            let ls = list_scroll.clone();
            let st_r = st.clone();
            let base = tr("mode_grid");
            let l = add_menu_row(&base, Box::new(move || {
                vm.set(0);
                config::set_setting("viewmode", "grid");
                gs.set_visible(true);
                ls.set_visible(false);
                if let Some(client) = st_r.client.borrow().clone() {
                    spawn_load_library(client, st_r.filter.borrow().clone(), st_r.tx.clone());
                }
            }));
            mode_marks.borrow_mut().push((0, l, base));
        }
        {
            let vm = view_mode.clone();
            let gs = grid_scroll.clone();
            let ls = list_scroll.clone();
            let st_r = st.clone();
            let base = tr("mode_list");
            let l = add_menu_row(&base, Box::new(move || {
                vm.set(1);
                config::set_setting("viewmode", "list");
                gs.set_visible(false);
                ls.set_visible(true);
                if let Some(client) = st_r.client.borrow().clone() {
                    spawn_load_library(client, st_r.filter.borrow().clone(), st_r.tx.clone());
                }
            }));
            mode_marks.borrow_mut().push((1, l, base));
        }
        // 缩略图大小（平铺模式生效）
        for (sz, key) in [(100u8, "view_small"), (150u8, "view_medium"), (220u8, "view_large")] {
            let vc = view_cell_w.clone();
            let st_r = st.clone();
            let base = tr(key);
            let l = add_menu_row(&base, Box::new(move || {
                vc.set(sz as i32);
                config::set_setting("cellsize", &sz.to_string());
                if let Some(client) = st_r.client.borrow().clone() {
                    spawn_load_library(client, st_r.filter.borrow().clone(), st_r.tx.clone());
                }
            }));
            size_marks.borrow_mut().push((sz as i32, l, base));
        }
        // 全选
        {
            let gr = grid.clone();
            let _ = add_menu_row(&tr("select_all"), Box::new(move || {
                gr.select_all();
            }));
        }
        // 导出
        {
            let run = run_export.clone();
            let _ = add_menu_row(&tr("export"), Box::new(move || {
                run();
            }));
        }
        refresh_marks();
    }

    // ---------- 账号菜单（语言/皮肤/登出） ----------
    {
        let acc_pop = gtk::Popover::new();
        acc_pop.set_halign(gtk::Align::End);
        let acc_box = gtk::ListBox::new();
        acc_box.add_css_class("hv-menu");
        let lang_btn = gtk::ListBoxRow::new();
        let lang_l = gtk::Label::new(Some(&format!("🌐 {}（{}）", tr("language"), crate::i18n::current().label())));
        lang_l.set_xalign(0.0);
        lang_l.set_margin_start(10); lang_l.set_margin_end(10); lang_l.set_margin_top(8); lang_l.set_margin_bottom(8);
        lang_btn.set_child(Some(&lang_l));
        let theme_btn = gtk::ListBoxRow::new();
        let theme_now0 = Theme::from_str(&config::get_setting("theme").unwrap_or_else(|| "dark".into()));
        let theme_l = gtk::Label::new(Some(&format!("🎨 {}（{}）", tr("theme"), theme_now0.label())));
        theme_l.set_xalign(0.0);
        theme_l.set_margin_start(10); theme_l.set_margin_end(10); theme_l.set_margin_top(8); theme_l.set_margin_bottom(8);
        theme_btn.set_child(Some(&theme_l));
        let logout_btn = gtk::ListBoxRow::new();
        let logout_l = gtk::Label::new(Some(&format!("⎋ {}", tr("logout"))));
        logout_l.set_xalign(0.0);
        logout_l.set_margin_start(10); logout_l.set_margin_end(10); logout_l.set_margin_top(8); logout_l.set_margin_bottom(8);
        logout_btn.set_child(Some(&logout_l));
        acc_box.append(&lang_btn);
        acc_box.append(&theme_btn);
        acc_box.append(&logout_btn);
        acc_pop.set_child(Some(&acc_box));
        account_btn.set_popover(Some(&acc_pop));

        let lp_f = st.filter.clone();
        let lp_client = st.client.clone();
        let lp_tx = tx.clone();
        let lp_pop = acc_pop.clone();
        let lp_lang = lang_l.clone();
        lang_btn.connect_activate(move |_| {
            let next = crate::i18n::current().next();
            crate::i18n::set_lang(next);
            config::set_setting("lang", next.as_str());
            lp_lang.set_text(&format!("🌐 {}（{}）", tr("language"), next.label()));
            // 自审：静态标签（登录页/侧栏标题/头部按钮）不随切换更新——诚实提示重启
            if lp_client.borrow().is_some() {
                let _ = lp_tx.try_send(UiMsg::LibraryStatus(tr("lang_restart_hint").to_string()));
            }
            if let Some(client) = lp_client.borrow().clone() {
                spawn_load_library(client, lp_f.borrow().clone(), lp_tx.clone());
            }
            lp_pop.popdown();
        });

        let tp_client = st.client.clone();
        let tp_f = st.filter.clone();
        let tp_tx = tx.clone();
        let tp_pop = acc_pop.clone();
        let tp_theme = theme_l.clone();
        theme_btn.connect_activate(move |_| {
            let next = Theme::from_str(&config::get_setting("theme").unwrap_or_else(|| "dark".into())).next();
            config::set_setting("theme", next.as_str());
            theme::apply_theme(next);
            tp_theme.set_text(&format!("🎨 {}（{}）", tr("theme"), next.label()));
            if let Some(client) = tp_client.borrow().clone() {
                spawn_load_library(client, tp_f.borrow().clone(), tp_tx.clone());
            }
            tp_pop.popdown();
        });

        let lo_filter = st.filter.clone();
        let lo_sel_set = st.sel_set.clone();
        let lo_client = st.client.clone();
        let lo_photos = st.photos.clone();
        let lo_pmap = st.picture_map.clone();
        let lo_grid = grid.clone();
        let lo_stack = stack.clone();
        let lo_status = top_status.clone();
        logout_btn.connect_activate(move |_| {
            // 服务端吊销（fire-and-forget；token 取自持久化配置）
            if let Some(client) = lo_client.borrow().clone() {
                let c2 = client.clone();
                std::thread::spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("tokio runtime");
                    rt.block_on(async move {
                        let _ = c2.logout().await;
                    });
                });
            }
            // 本地清理：持久化 token 清空（防重启自动登录回原账号）
            config::set_setting("token", "");
            config::set_setting("refresh", "");
            *lo_client.borrow_mut() = None;
            lo_photos.borrow_mut().clear();
            lo_pmap.borrow_mut().clear();
            lo_grid.remove_all();
            // 过滤器与选择集重置（旧账号语境不残留）
            {
                let mut cur = lo_filter.borrow_mut();
                *cur = Filter::default();
            }
            lo_sel_set.borrow_mut().clear();
            lo_status.set_text("");
            lo_stack.set_visible_child_name("login");
        });
    }

    // ---------- 批量选择：入口/筛选/目标分类/批量加入 ----------
    {
        let st_c = st.clone();
        sel_btn.connect_clicked(move |_| {
            if !st_c.sel_mode.get() {
                enter_sel_mode(&st_c);
            }
        });
    }
    {
        let st_c = st.clone();
        sel_exit_btn.connect_clicked(move |_| {
            exit_sel_mode(&st_c);
        });
    }
    {
        let st_c = st.clone();
        sel_all_btn.connect_clicked(move |_| {
            sel_select_all_visible(&st_c);
        });
    }
    {
        let st_c = st.clone();
        sel_clear_btn.connect_clicked(move |_| {
            sel_clear(&st_c);
        });
    }
    {
        let f_list = ListBox::new();
        f_list.set_width_request(200);
        f_list.add_css_class("hv-menu");
        for (v, key) in [(0u8, "sel_f_all"), (1u8, "sel_f_checked"), (2u8, "sel_f_unchecked"), (3u8, "sel_f_in"), (4u8, "sel_f_out")] {
            let row = ListBoxRow::new();
            let base = tr(key);
            let l = Label::new(Some(&base));
            l.set_xalign(0.0);
            l.set_margin_start(10);
            l.set_margin_end(10);
            l.set_margin_top(6);
            l.set_margin_bottom(6);
            row.set_child(Some(&l));
            let st_c = st.clone();
            let pop_c = sel_filter_pop.clone();
            let rows = st.sel_filter_rows.clone();
            rows.borrow_mut().push((v, row.clone(), l.clone(), base.clone()));
            row.connect_activate(move |_| {
                if v >= 3 && st_c.sel_target.borrow().is_none() {
                    let _ = st_c.tx.try_send(UiMsg::LibraryStatus(tr("sel_need_target")));
                    return;
                }
                st_c.sel_filter.set(v);
                sel_refresh_filter_marks(&st_c);
                if st_c.sel_mode.get() {
                    render_photos(&st_c, &[], true);
                }
                pop_c.popdown();
            });
            f_list.append(&row);
        }
        sel_filter_pop.set_child(Some(&f_list));
        sel_refresh_filter_marks(&st);
    }
    rebuild_target_menu(&st);
    {
        let st_c = st.clone();
        sel_join_btn.connect_clicked(move |_| {
            let Some(client) = st_c.client.borrow().clone() else { return };
            let Some(target) = st_c.sel_target.borrow().clone() else {
                let _ = st_c.tx.try_send(UiMsg::LibraryStatus(tr("sel_need_target")));
                return;
            };
            let ids: Vec<String> = st_c.sel_set.borrow().iter().cloned().collect();
            if ids.is_empty() {
                let _ = st_c.tx.try_send(UiMsg::LibraryStatus(tr("sel_empty")));
                return;
            }
            let tx = st_c.tx.clone();
            let filter = st_c.filter.borrow().clone();
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("tokio runtime");
                rt.block_on(async move {
                    let mut ok = 0usize;
                    let mut fail = 0usize;
                    for id in &ids {
                        match client.move_photo(id, Some(&target.id)).await {
                            Ok(_) => ok += 1,
                            Err(_) => fail += 1,
                        }
                    }
                    let _ = tx.try_send(UiMsg::LibraryStatus(trf(
                        "batch_moved",
                        &[&ok.to_string(), &fail.to_string()],
                    )));
                    spawn_load_library(client, filter, tx);
                });
            });
        });
    }

    // ---------- 标签：添加按钮（查看器内，一图多打） ----------
    {
        let st_tag_add = st.clone();
        // 自审：Enter=添加标签（此前必须点按钮——输入习惯不一致）
        {
            let btn_e = tag_add_btn.clone();
            tag_entry.connect_activate(move |_| {
                btn_e.emit_clicked();
            });
        }
        tag_add_btn.connect_clicked(move |_| {
            let text = st_tag_add.tag_entry.text().trim().to_string();
            if text.is_empty() {
                return;
            }
            st_tag_add.tag_entry.set_text("");
            let pid = st_tag_add.viewer.borrow().current_id.clone();
            if pid.is_empty() {
                return;
            }
            if let Some(client) = st_tag_add.client.borrow().clone() {
                let tx = st_tag_add.tx.clone();
                // 自审：刷新用的 Send 值在进线程前提取（Rc 不可跨线程）
                let client_after = st_tag_add.client.borrow().clone();
                let f_after = st_tag_add.filter.borrow().clone();
                std::thread::spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("tokio runtime");
                    rt.block_on(async move {
                        match client.set_photo_tags(&pid, &[text]).await {
                            // set_photo_tags 直接返回新标签集（无需回查）
                            Ok(items) => {
                                let _ = tx.try_send(UiMsg::PhotoTags { photo_id: pid, items });
                                // 自审：库刷新移到变更成功之后（轮 238 曾置于请求前——刷到的是变更前数据，轮 242 重排）
                                if let Some(c) = client_after {
                                    spawn_load_library(c, f_after, tx.clone());
                                }
                            }
                            Err(e) => {
                                log_err("api", &e);
                    let _ = tx.try_send(UiMsg::LibraryStatus(e));
                            }
                        }
                    });
                });
            }
        });
    }

// ---------- 全屏（F 键 / 沉浸模式） ----------
    #[allow(dead_code)]
    fn toggle_immersive(st: &AppState) {
        let imm = !st.viewer.borrow().immersive;
        st.viewer.borrow_mut().immersive = imm;
        st.ui.list.set_visible(!imm);
        st.ui.file_label.set_visible(!imm);
        // 自审：真沉浸——批注面板整体隐藏（此前仅隐藏列表，面板仍占屏）
        if let Some(w) = st.stack.root().and_then(|r| r.downcast::<gtk::ApplicationWindow>().ok()) {
            if imm { w.fullscreen(); } else { w.unfullscreen(); }
        }
        let hint_text = if imm { tr("fullscreen_hint") } else { tr("viewer_hint") };
        st.ui.hint.set_text(&hint_text);
    }

    
    // ---------- 侧栏行激活重载 ----------
    install_click_reload(&cats_list, st.client.clone(), st.filter.clone(), tx.clone());
    install_click_reload(&dates_list, st.client.clone(), st.filter.clone(), tx.clone());

    // ---------- 网格双击/Enter → 查看器 ----------
    let st_grid = st.clone();
    grid.connect_child_activated(move |_, child| {
        if st_grid.sel_mode.get() {
            return; // 选择模式：单击=勾选，不打开查看器
        }
        let index = child.index() as usize;
        st_grid.open_viewer(index);
    });

    // ---------- 查看器拖拽画框 ----------
    let st_drag = st.clone();
    let drag = gtk::GestureDrag::new();
    let pic_for_drag = pic.clone();
    pic_for_drag.add_controller(drag.clone());
    {
        let st_d = st_drag.clone();
        drag.connect_drag_begin(move |_, x, y| {
            let mut v = st_d.viewer.borrow_mut();
            if v.tex_w == 0 {
                return;
            }
            v.pending_region = None;
            drop(v);
            st_d.ui.draft.set_visible(true);
            drag_state_start(&st_d, x, y);
        });
    }
    {
        let st_d = st_drag.clone();
        drag.connect_drag_update(move |_, dx, dy| {
            drag_state_update(&st_d, dx, dy);
        });
    }
    {
        let st_d = st_drag.clone();
        drag.connect_drag_end(move |_, dx, dy| {
            drag_state_end(&st_d, dx, dy);
        });
    }

    // ---------- 查看器按钮 ----------
    let st_back = st.clone();
    back_btn.connect_clicked(move |_| st_back.close_viewer());
    let st_in = st.clone();
    let zoom_label_in = zoom_label.clone();
    zoom_in.connect_clicked(move |_| {
        st_in.zoom(ZOOM_STEP);
        zoom_label_in.set_text(&format!("{}%", (st_in.viewer.borrow().zoom * 100.0) as i32));
    });
    let st_out = st.clone();
    let zoom_label_out = zoom_label.clone();
    zoom_out.connect_clicked(move |_| {
        st_out.zoom(1.0 / ZOOM_STEP);
        zoom_label_out.set_text(&format!("{}%", (st_out.viewer.borrow().zoom * 100.0) as i32));
    });
    let st_reset = st.clone();
    let zoom_label_reset = zoom_label.clone();
    zoom_reset.connect_clicked(move |_| {
        st_reset.zoom_reset();
        zoom_label_reset.set_text("100%");
    });

    // ---------- 批注输入 ----------
    let st_save = st.clone();
    entry.connect_activate(move |_| st_save.save_pending());
    let st_save2 = st.clone();
    save_btn.connect_clicked(move |_| st_save2.save_pending());
    let st_cancel = st.clone();
    cancel_btn.connect_clicked(move |_| {
        st_cancel.viewer.borrow_mut().pending_region = None;
        st_cancel.viewer.borrow_mut().editing = None;
        st_cancel.ui.entry.set_text("");
        st_cancel.ui.hint.set_text(&tr("anno_cancelled"));
    });

    // ---------- 格式转换按钮（VC-10） ----------
    {
        let st_c = st.clone();
        let tx_c = tx.clone();
        let wire = move |btn: &Button, format: &'static str, quality: Option<i32>, maxw: Option<i32>| {
            let st_b = st_c.clone();
            let tx_b = tx_c.clone();
            btn.connect_clicked(move |_| {
                let id = st_b.viewer.borrow().current_id.clone();
                if id.is_empty() {
                    return;
                }
                let Some(client) = st_b.client.borrow().clone() else { return };
                let filter = st_b.filter.borrow().clone();
                st_b.ui.hint.set_text(&tr("converting"));
                let tx_w = tx_b.clone();
                std::thread::spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("tokio runtime");
                    rt.block_on(async move {
                        match client.convert(&id, format, quality, maxw).await {
                            Ok((photo, reused)) => {
                                let _ = tx_w.try_send(UiMsg::LibraryStatus(if reused {
                                    trf("convert_reused", &[&photo.object_key])
                                } else {
                                    trf("convert_created", &[&photo.object_key])
                                }));
                                spawn_load_library(client, filter, tx_w);
                            }
                            Err(e) => {
                                let _ = tx_w.try_send(UiMsg::LibraryStatus(trf("convert_failed", &[&e])));
                            }
                        }
                    });
                });
            });
        };
        wire(&conv_jpg, "jpg", Some(85), None);
        wire(&conv_png, "png", None, None);
        wire(&conv_norm, "jpg", Some(85), Some(1024));
    }

    // ---------- 全局键盘 ----------
    let st_key = st.clone();
    let zoom_label_key = zoom_label.clone();
    let ek = EventControllerKey::new();
    window.add_controller(ek.clone());
    ek.connect_key_pressed(move |_, key, _, state| {
        // 批量选择模式：Esc 退出选择
        if st_key.sel_mode.get() && key == gdk::Key::Escape {
            exit_sel_mode(&st_key);
            return glib::Propagation::Stop;
        }
        let in_viewer = st_key.stack.visible_child_name().as_deref() == Some("viewer");
        // 自审：Ctrl+A 全选与数字键标记前置处理（轮 248）——原分支位于 in_viewer 早退之后，
        // 图库视图内全部落空（Ctrl+A 与网格数字标记是未接线的半成品）
        let entry_focused = st_key.ui.entry.has_focus() || st_key.tag_entry.has_focus();
        let digit_key = matches!(key,
            gdk::Key::_1 | gdk::Key::_2 | gdk::Key::_3 | gdk::Key::_4 | gdk::Key::_5
                | gdk::Key::_6 | gdk::Key::_7 | gdk::Key::_8 | gdk::Key::_9
                | gdk::Key::KP_1 | gdk::Key::KP_2 | gdk::Key::KP_3 | gdk::Key::KP_4
                | gdk::Key::KP_5 | gdk::Key::KP_6 | gdk::Key::KP_7 | gdk::Key::KP_8 | gdk::Key::KP_9);
        if !entry_focused
            && (digit_key
                || (key == gdk::Key::a && state.contains(gdk::ModifierType::CONTROL_MASK) && !in_viewer))
        {
            if key == gdk::Key::a {
                st_key.grid.select_all();
                return glib::Propagation::Stop;
            }
            let digit = match key {
                gdk::Key::_1 | gdk::Key::KP_1 => '1', gdk::Key::_2 | gdk::Key::KP_2 => '2',
                gdk::Key::_3 | gdk::Key::KP_3 => '3', gdk::Key::_4 | gdk::Key::KP_4 => '4',
                gdk::Key::_5 | gdk::Key::KP_5 => '5', gdk::Key::_6 | gdk::Key::KP_6 => '6',
                gdk::Key::_7 | gdk::Key::KP_7 => '7', gdk::Key::_8 | gdk::Key::KP_8 => '8',
                _ => '9',
            };
            let add = !state.contains(gdk::ModifierType::SHIFT_MASK);
            let ids: Vec<String> = if in_viewer {
                let id = st_key.viewer.borrow().current_id.clone();
                if id.is_empty() { Vec::new() } else { vec![id] }
            } else {
                st_key.grid.selected_children().iter()
                    .filter_map(|c| st_key.photos.borrow().get(c.index() as usize).map(|p| p.id.clone()))
                    .collect()
            };
            if !ids.is_empty() {
                st_key.mark_keys(digit, add, ids);
            }
            return glib::Propagation::Stop;
        }
        if !in_viewer {
            return glib::Propagation::Proceed;
        }
        // 自审修复：批注输入框聚焦时，除 Esc（取消/关闭）外的一切查看器快捷键放行给输入框
        // （原守卫仅在数字分支——批注文本含 r/0/-/Del/方向键时会误触旋转/缩放/切换甚至删除照片）
        if st_key.ui.entry.has_focus() && key != gdk::Key::Escape {
            return glib::Propagation::Proceed;
        }
        // 自审：tag_entry 同样需守卫（打 r/f/Del/数字会误触旋转/全屏/删除/标分类）
        if st_key.tag_entry.has_focus() {
            if key == gdk::Key::Escape {
                // Esc 在标签输入框=取消输入焦点（不关查看器，与批注输入取消语义对齐）
                if let Some(w) = main_window(&st_key) {
                    gtk4::prelude::GtkWindowExt::set_focus(&w, None::<&gtk::Widget>);
                }
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }
        match key {
            gdk::Key::Escape => {
                if st_key.viewer.borrow().immersive {
                    let imm = false;
                    st_key.viewer.borrow_mut().immersive = imm;
                    st_key.ui.list.set_visible(true);
                    st_key.ui.file_label.set_visible(true);
                    st_key.ui.anno_panel.set_visible(true);
                    if let Some(w) = st_key.stack.root().and_then(|r| r.downcast::<gtk::ApplicationWindow>().ok()) { w.unfullscreen(); }
                    st_key.ui.hint.set_text(&tr("viewer_hint"));
                } else {
                let has_pending = st_key.viewer.borrow().pending_region.is_some() || st_key.viewer.borrow().editing.is_some();
                if has_pending {
                    st_key.viewer.borrow_mut().pending_region = None;
                    st_key.viewer.borrow_mut().editing = None;
                    st_key.ui.entry.set_text("");
                    st_key.ui.hint.set_text(&tr("anno_cancelled"));
                } else {
                    st_key.close_viewer();
                }
                }
                glib::Propagation::Stop
            }
            gdk::Key::Left => { st_key.navigate(-1); glib::Propagation::Stop }
            gdk::Key::Right => { st_key.navigate(1); glib::Propagation::Stop }
            gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => {
                st_key.zoom(ZOOM_STEP);
                zoom_label_key.set_text(&format!("{}%", (st_key.viewer.borrow().zoom * 100.0) as i32));
                glib::Propagation::Stop
            }
            gdk::Key::minus | gdk::Key::KP_Subtract => {
                st_key.zoom(1.0 / ZOOM_STEP);
                zoom_label_key.set_text(&format!("{}%", (st_key.viewer.borrow().zoom * 100.0) as i32));
                glib::Propagation::Stop
            }
            gdk::Key::_0 | gdk::Key::KP_0 => {
                st_key.zoom_reset();
                zoom_label_key.set_text("100%");
                glib::Propagation::Stop
            }
            gdk::Key::Delete => {
                // VC-18：删除当前照片（确认 AlertDialog）
                let pid_del = st_key.viewer.borrow().current_id.clone();
                if pid_del.is_empty() {
                    glib::Propagation::Stop
                } else {
                    let win_d = main_window(&st_key);
                    let ad = gtk::AlertDialog::builder()
                        .modal(true)
                        .message(tr("del_photo_title"))
                        .detail(tr("del_photo_detail"))
                        .buttons([tr("cancel"), tr("del_photo_btn")])
                        .cancel_button(0)
                        .default_button(1)
                        .build();
                    let st_d = st_key.clone();
                    let pid_d = pid_del.clone();
                    ad.choose(win_d.as_ref(), gio::Cancellable::NONE, move |res| {
                        if !matches!(res, Ok(1)) { return; }
                        let Some(client) = st_d.client.borrow().clone() else { return };
                        let filter = st_d.filter.borrow().clone();
                        let tx = st_d.tx.clone();
                        let pid2 = pid_d.clone();
                        // 自审：已删照片先从选择集移除（UI 线程操作 Rc；防幽灵计数/批量操作打已删 ID）
                        st_d.sel_set.borrow_mut().remove(&pid2);
                        std::thread::spawn(move || {
                            let rt = tokio::runtime::Builder::new_current_thread()
                                .enable_all()
                                .build()
                                .expect("tokio runtime");
                            rt.block_on(async move {
                                match client.delete_photo(&pid2).await {
                                    Ok(()) => {
                                        let _ = tx.try_send(UiMsg::LibraryStatus(tr("del_photo_done").to_string()));
                                        spawn_load_library(client, filter, tx);
                                    }
                                    Err(e) => {
                                        let _ = tx.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                                    }
                                }
                            });
                        });
                        st_d.close_viewer();
                    });
                    glib::Propagation::Stop
                }
            }
            gdk::Key::r | gdk::Key::R => {
                // VC-3 收口：旋转当前照片（批注区域随动）
                st_key.rotate();
                glib::Propagation::Stop
            }

            gdk::Key::f | gdk::Key::F => {
                // viewer_hint 承诺的 F=全屏（toggle_immersive 此前从未被调用——死代码激活）
                toggle_immersive(&st_key);
                glib::Propagation::Stop
            }
            gdk::Key::n | gdk::Key::N => {
                st_key.viewer.borrow_mut().pending_region = None; // 整图批注
                st_key.ui.entry.grab_focus();
                st_key.ui.hint.set_text(&tr("whole_anno_hint"));
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    });

}

// ================= 右键菜单与分类管理（桌面原生交互） =================

/// 右键菜单项；action=None 为分节标题（不可点）
struct CtxItem {
    label: String,
    action: std::cell::RefCell<Option<Box<dyn FnOnce()>>>,
}

fn ctx(label: impl Into<String>, action: impl FnOnce() + 'static) -> CtxItem {
    CtxItem { label: label.into(), action: std::cell::RefCell::new(Some(Box::new(action))) }
}

fn ctx_header(label: impl Into<String>) -> CtxItem {
    CtxItem { label: label.into(), action: std::cell::RefCell::new(None) }
}

/// 在 widget 本地坐标 (x,y) 弹出右键菜单（Popover+ListBox 行；GTK4 原生弹出层，选择后自动收起）
fn show_ctx_menu<W: glib::object::IsA<gtk::Widget>>(anchor: &W, x: f64, y: f64, items: Vec<CtxItem>) {
    if items.is_empty() {
        return;
    }
    let pop = gtk::Popover::new();
    let list = gtk::ListBox::new();
    list.set_width_request(190);
    list.add_css_class("hv-menu");
    for item in items {
        let row = gtk::ListBoxRow::new();
        let l = Label::new(None);
        l.set_use_markup(true);
        l.set_markup(&item.label);
        l.set_xalign(0.0);
        l.set_margin_start(10);
        l.set_margin_end(10);
        l.set_margin_top(6);
        l.set_margin_bottom(6);
        row.set_child(Some(&l));
        let has_action = item.action.borrow().is_some();
        row.set_sensitive(has_action);
        let pop_c = pop.clone();
        row.connect_activate(move |_| {
            if let Some(a) = item.action.borrow_mut().take() {
                a();
            }
            pop_c.popdown();
        });
        list.append(&row);
    }
    pop.set_child(Some(&list));
    pop.set_parent(anchor);
    pop.connect_closed(|p| p.unparent());
    pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    pop.popup();
}

/// 主窗口引用（从 stack 向上取根）
fn main_window(st: &AppState) -> Option<gtk::Window> {
    st.stack.root().and_then(|r| r.downcast::<gtk::Window>().ok())
}

/// Markdown 行内子集 → Pango markup：`code` / **粗体** / *斜体* / ~~删除~~；先整体转义防注入
fn md_inline(s: &str) -> String {
    let s = replace_md_token(s, "**", "<b>", "</b>");
    let s = replace_md_token(&s, "~~", "<s>", "</s>");
    replace_md_token(&s, "*", "<i>", "</i>")
}

/// 成对定界符替换：逐对消费，不成对原样保留，空内容原样保留
fn replace_md_token(s: &str, delim: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        match rest.find(delim) {
            None => {
                out.push_str(rest);
                break;
            }
            Some(p) => {
                let after = &rest[p + delim.len()..];
                match after.find(delim) {
                    None => {
                        out.push_str(&rest[..p + delim.len()]);
                        rest = after;
                    }
                    Some(q) => {
                        let inner = &after[..q];
                        if inner.is_empty() {
                            out.push_str(&rest[..p + delim.len()]);
                            rest = after;
                        } else {
                            out.push_str(&rest[..p]);
                            out.push_str(open);
                            out.push_str(inner);
                            out.push_str(close);
                            rest = &after[q + delim.len()..];
                        }
                    }
                }
            }
        }
    }
    out
}

/// Markdown 子集转 Pango markup（批注正文渲染；服务端仍存原文）
fn md_to_pango(body: &str) -> String {
    let esc = glib::markup_escape_text(body).to_string();
    let mut parts: Vec<String> = Vec::new();
    let mut rest = esc.as_str();
    while let Some(pos) = rest.find('`') {
        let (head, tail) = rest.split_at(pos);
        match tail[1..].find('`') {
            Some(end_rel) => {
                parts.push(md_inline(head));
                parts.push(format!("<tt>{}</tt>", &tail[1..1 + end_rel]));
                rest = &tail[1 + end_rel + 1..];
            }
            None => {
                parts.push(md_inline(head));
                parts.push("`".to_string());
                rest = &tail[1..];
            }
        }
    }
    parts.push(md_inline(rest));
    parts.join("")
}

/// 分类色点 markup；无色用空心点
fn dot_markup(color: &Option<String>) -> String {
    match color {
        Some(c) if c.len() == 7 && c.starts_with('#') => format!("<span foreground=\"{}\">●</span>", c),
        _ => "<span foreground=\"#94a3b8\">○</span>".to_string(),
    }
}

/// 网格卡元信息行：分类色点 + 批注数（服务端聚合列）

/// 人性化字节大小（B/KB/MB/GB，一位小数）
fn human_size(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    if b >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} GB", b / (1024.0 * 1024.0 * 1024.0))
    } else if b >= 1024.0 * 1024.0 {
        format!("{:.1} MB", b / (1024.0 * 1024.0))
    } else if b >= 1024.0 {
        format!("{:.1} KB", b / 1024.0)
    } else {
        format!("{} B", bytes.max(0))
    }
}

/// 批注区域旋转正变换（原图归一化 → 旋转视图归一化；reposition_boxes 用）
fn region_to_rotated(rot: u32, x: f64, y: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
    match rot {
        90 => (1.0 - y - h, x, h, w),
        180 => (1.0 - x - w, 1.0 - y - h, w, h),
        270 => (y, 1.0 - x - w, h, w),
        _ => (x, y, w, h),
    }
}

/// 批注区域旋转逆变换（旋转视图归一化 → 原图归一化；drag_state_end 用）
fn region_from_rotated(rot: u32, dx: f64, dy: f64, dw: f64, dh: f64) -> (f64, f64, f64, f64) {
    match rot {
        90 => (dy, 1.0 - dx - dw, dh, dw),
        180 => (1.0 - dx - dw, 1.0 - dy - dh, dw, dh),
        270 => (1.0 - dy - dh, dx, dh, dw),
        _ => (dx, dy, dw, dh),
    }
}

fn cell_meta_markup(p: &Photo) -> String {
    let mut out = String::new();
    if let Some(csv) = &p.categories_csv {
        for pair in csv.split(";;") {
            if pair.is_empty() {
                continue;
            }
            let color = pair.splitn(2, '|').next().unwrap_or("").to_string();
            out.push_str(&dot_markup(&Some(color)));
        }
    }
    if let Some(csv) = &p.tags_csv {
        for t in csv.split(";;") {
            if t.is_empty() {
                continue;
            }
            out.push_str(&format!(" #{}", t));
        }
    }
    // 自审：尺寸展示（width×height；半成品字段激活）
    if let (Some(w), Some(h)) = (p.width, p.height) {
        if w > 0 && h > 0 {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&format!("{}×{}", w, h));
        }
    }
    let n = p.anno_count.unwrap_or(0);
    if n > 0 {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&trf("photo_anno_count", &[&n.to_string()]));
    }
    out
}

/// 列表模式行：小图/占位 + 名称 + 格式 + 日期 + 分类点/批注数；右键菜单与网格一致
fn build_list_row(st: &AppState, list: &ListBox, p: &Photo, map: &mut HashMap<String, gtk::Picture>) {
    let body = GtkBox::new(gtk::Orientation::Horizontal, 8);
    body.set_margin_start(8);
    body.set_margin_end(8);
    body.set_margin_top(3);
    body.set_margin_bottom(3);
    if p.thumb_key.is_some() {
        let mini = gtk::Picture::new();
        mini.set_size_request(48, 36);
        mini.set_halign(gtk::Align::Center);
        mini.set_valign(gtk::Align::Center);
        body.append(&mini);
        map.insert(p.id.clone(), mini);
    } else {
        let fmt = p.format.clone().unwrap_or_default().to_uppercase();
        let ph = Label::new(Some(if fmt.is_empty() { "IMG" } else { fmt.as_str() }));
        ph.add_css_class("hv-count");
        ph.set_halign(gtk::Align::Center);
        ph.set_valign(gtk::Align::Center);
        let phbox = GtkBox::new(gtk::Orientation::Vertical, 0);
        phbox.add_css_class("thumb-ph");
        phbox.set_size_request(48, 36);
        phbox.append(&ph);
        body.append(&phbox);
    }
    let name = p.object_key.rsplit('/').next().unwrap_or(&p.object_key).to_string();
    let name_l = Label::new(Some(&name));
    name_l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name_l.set_max_width_chars(30);
    name_l.set_hexpand(true);
    name_l.set_xalign(0.0);
    name_l.add_css_class("photo-name");
    body.append(&name_l);
    let fmt_l = Label::new(Some(&p.format.clone().unwrap_or_default().to_uppercase()));
    fmt_l.add_css_class("hv-count");
    fmt_l.set_size_request(46, -1);
    body.append(&fmt_l);
    // 自审：人性化文件大小（字节 → KB/MB；file_size 此前从未展示）
    {
        let size_l = Label::new(Some(&human_size(p.file_size.unwrap_or(0))));
        size_l.add_css_class("hv-count");
        size_l.set_size_request(64, -1);
        size_l.set_xalign(1.0);
        body.append(&size_l);
    }
    let date_txt = p.taken_at.clone().or_else(|| p.created_at.clone()).unwrap_or_default();
    let date_l = Label::new(Some(&date_txt.chars().take(10).collect::<String>()));
    date_l.add_css_class("hv-count");
    date_l.set_size_request(88, -1);
    body.append(&date_l);
    let meta = cell_meta_markup(p);
    if !meta.is_empty() {
        let meta_l = Label::new(None);
        meta_l.set_use_markup(true);
        meta_l.add_css_class("hv-count");
        meta_l.set_markup(&meta);
        body.append(&meta_l);
    }
    let lb = gtk::ListBoxRow::new();
    lb.set_child(Some(&body));
    let pid = p.id.clone();
    let st_o = st.clone();
    lb.connect_activate(move |_| {
        if st_o.sel_mode.get() {
            return;
        }
        let idx = st_o.photos.borrow().iter().position(|x| x.id == pid);
        if let Some(i) = idx {
            st_o.open_viewer(i);
        }
    });
    // 选择模式：行首勾选徽标 + 单击切换
    let badge = Label::new(Some(""));
    badge.add_css_class("sel-badge");
    badge.set_xalign(0.5);
    badge.set_yalign(0.5);
    badge.set_visible(false);
    body.prepend(&badge);
    st.sel_badges.borrow_mut().entry(p.id.clone()).or_default().push(badge.clone());
    st.sel_cards.borrow_mut().entry(p.id.clone()).or_default().push(lb.clone().into());

    // 自审：列表行右键菜单（此前仅网格卡有——列表视图完全无右键操作，补齐对等）
    {
        let st_menu = st.clone();
        let pid_menu = p.id.clone();
        let lb_menu = lb.clone();
        let gesture = gtk::GestureClick::new();
        gesture.set_button(gdk::BUTTON_SECONDARY);
        gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
        gesture.connect_pressed(move |g, _n, x, y| {
            if g.current_button() != gdk::BUTTON_SECONDARY {
                return;
            }
            let items = photo_menu_items(&st_menu, &pid_menu);
            if items.is_empty() {
                return;
            }
            show_ctx_menu(&lb_menu, x, y, items);
        });
        lb.add_controller(gesture);
    }
    if st.sel_mode.get() {
        let on = st.sel_set.borrow().contains(&p.id);
        badge.set_visible(true);
        if on {
            badge.set_text("✓");
            badge.add_css_class("sel-on");
            lb.add_css_class("sel-on");
        }
    }
    {
        let st_c = st.clone();
        let pid_c = p.id.clone();
        let g = gtk::GestureClick::new();
        g.set_button(gdk::BUTTON_PRIMARY);
        g.set_propagation_phase(gtk::PropagationPhase::Capture);
        g.connect_pressed(move |g2, _n, _x, _y| {
            if st_c.sel_mode.get() {
                sel_toggle(&st_c, &pid_c);
                g2.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        body.add_controller(g);
    }
    attach_cell_menu(&body, st, p.id.clone());
    list.append(&lb);
}

// ================= 批量选择（选择模式） =================

/// 目标分类归属判断（categories_csv 为 "color|name" 对，;; 分隔）
fn in_category(p: &Photo, c: &Option<Category>) -> bool {
    let Some(c) = c else { return false };
    let Some(csv) = &p.categories_csv else { return false };
    csv.split(";;").any(|pair| {
        let mut it = pair.splitn(2, '|');
        let color = it.next().unwrap_or("");
        let name = it.next().unwrap_or("");
        name == c.name && (color.is_empty() || c.color.as_deref() == Some(color))
    })
}

/// 选择阶段可见照片：0 全部 / 1 已勾选 / 2 未勾选 / 3 已在目标 / 4 未在目标
fn sel_visible(st: &AppState) -> Vec<Photo> {
    let target = st.sel_target.borrow().clone();
    let set = st.sel_set.borrow();
    st.photos
        .borrow()
        .iter()
        .filter(|p| match st.sel_filter.get() {
            1 => set.contains(&p.id),
            2 => !set.contains(&p.id),
            3 => in_category(p, &target),
            4 => !in_category(p, &target),
            _ => true,
        })
        .cloned()
        .collect()
}

/// 渲染可见照片（replace=清空重建；选择模式下自动取筛选子集）
fn render_photos(st: &AppState, batch: &[Photo], replace: bool) {
    if replace {
        st.grid.remove_all();
        st.grid_ids.borrow_mut().clear();
        st.picture_map.borrow_mut().clear();
        st.sel_badges.borrow_mut().clear();
        st.sel_cards.borrow_mut().clear();
        if st.view_mode.get() == 1 {
            st.list_box.remove_all();
        }
    }
    let list_mode = st.view_mode.get() == 1;
    let to_build: Vec<Photo> = if st.sel_mode.get() { sel_visible(st) } else { batch.to_vec() };
    let cw = st.view_cell_w.get();
    let ch = cw * 3 / 4;
    for p in &to_build {
        if list_mode {
            let mut map = st.picture_map.borrow_mut();
            build_list_row(st, &st.list_box, p, &mut map);
        } else {
            build_grid_card(st, p, cw, ch);
        }
    }
    if let Some(client) = st.client.borrow().clone() {
        let ids: Vec<String> = st
            .photos
            .borrow()
            .iter()
            .filter(|p| p.thumb_key.is_some())
            .map(|p| p.id.clone())
            .collect();
        let gen = st.gen.load(Ordering::SeqCst);
        spawn_thumb_loader(client, ids, gen, st.gen.clone(), st.tx.clone(), false);
    }
}

/// 网格卡：缩略图/占位 + 选择角标 + 名称 + 元信息；选择模式单击=勾选
fn build_grid_card(st: &AppState, p: &Photo, cw: i32, ch: i32) {
    let cell = GtkBox::new(gtk::Orientation::Vertical, 2);
    cell.add_css_class("photo-card");
    let overlay = gtk::Overlay::new();
    if p.thumb_key.is_some() {
        let pic = gtk::Picture::new();
        pic.set_size_request(cw, ch);
        overlay.set_child(Some(&pic));
        st.picture_map.borrow_mut().insert(p.id.clone(), pic);
    } else {
        let ph = GtkBox::new(gtk::Orientation::Vertical, 0);
        ph.add_css_class("thumb-ph");
        ph.set_size_request(cw, ch);
        let fmt = p.format.clone().unwrap_or_default().to_uppercase();
        let ph_label = Label::new(Some(if fmt.is_empty() { "IMG" } else { fmt.as_str() }));
        ph_label.set_halign(gtk::Align::Center);
        ph_label.set_valign(gtk::Align::Center);
        ph.append(&ph_label);
        overlay.set_child(Some(&ph));
    }
    let badge = Label::new(Some(""));
    badge.add_css_class("sel-badge");
    badge.set_xalign(0.5);
    badge.set_yalign(0.5);
    badge.set_halign(gtk::Align::Start);
    badge.set_valign(gtk::Align::Start);
    badge.set_visible(false);
    overlay.add_overlay(&badge);
    st.sel_badges.borrow_mut().entry(p.id.clone()).or_default().push(badge);
    cell.append(&overlay);
    let name = p.object_key.rsplit('/').next().unwrap_or(&p.object_key).to_string();
    let label = Label::new(Some(&name));
    label.add_css_class("photo-name");
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_max_width_chars(18);
    cell.append(&label);
    let meta = cell_meta_markup(p);
    if !meta.is_empty() {
        let meta_label = Label::new(None);
        meta_label.set_use_markup(true);
        meta_label.add_css_class("hv-count");
        meta_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        meta_label.set_max_width_chars(18);
        meta_label.set_xalign(0.0);
        meta_label.set_markup(&meta);
        cell.append(&meta_label);
    }
    {
        let st_c = st.clone();
        let pid = p.id.clone();
        let g = gtk::GestureClick::new();
        g.set_button(gdk::BUTTON_PRIMARY);
        g.set_propagation_phase(gtk::PropagationPhase::Capture);
        g.connect_pressed(move |g2, _n, _x, _y| {
            if st_c.sel_mode.get() {
                sel_toggle(&st_c, &pid);
                g2.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        cell.add_controller(g);
    }
    attach_cell_menu(&cell, st, p.id.clone());
    st.sel_cards.borrow_mut().entry(p.id.clone()).or_default().push(cell.clone().into());
    if st.sel_mode.get() {
        let on = st.sel_set.borrow().contains(&p.id);
        if on {
            cell.add_css_class("sel-on");
            if let Some(vs) = st.sel_badges.borrow().get(&p.id) {
                for l in vs {
                    l.set_visible(true);
                    l.set_text("✓");
                    l.add_css_class("sel-on");
                }
            }
        }
    }
    st.grid_ids.borrow_mut().push(p.id.clone());
    st.grid.append(&cell);
}

fn sel_toggle(st: &AppState, pid: &str) {
    let on = {
        let mut s = st.sel_set.borrow_mut();
        if s.contains(pid) {
            s.remove(pid);
            false
        } else {
            s.insert(pid.to_string());
            true
        }
    };
    sel_apply_visual(st, pid, on);
    sel_update_count(st);
    if matches!(st.sel_filter.get(), 1 | 2) {
        render_photos(st, &[], true);
    }
}

fn sel_apply_visual(st: &AppState, pid: &str, on: bool) {
    let mode_on = st.sel_mode.get();
    if let Some(vs) = st.sel_badges.borrow().get(pid) {
        for l in vs {
            l.set_visible(mode_on);
            if on {
                l.set_text("✓");
                l.add_css_class("sel-on");
            } else {
                l.set_text("");
                l.remove_css_class("sel-on");
            }
        }
    }
    if let Some(ws) = st.sel_cards.borrow().get(pid) {
        for w in ws {
            if on {
                w.add_css_class("sel-on");
            } else {
                w.remove_css_class("sel-on");
            }
        }
    }
}

fn sel_update_count(st: &AppState) {
    let n = st.sel_set.borrow().len();
    st.sel_count.set_text(&trf("sel_count", &[&n.to_string()]));
}

fn sel_refresh_all_visuals(st: &AppState) {
    let ids: Vec<String> = st.sel_badges.borrow().keys().cloned().collect();
    let set = st.sel_set.borrow();
    for id in ids {
        let on = set.contains(&id);
        sel_apply_visual(st, &id, on);
    }
}

fn sel_select_all_visible(st: &AppState) {
    for p in sel_visible(st) {
        st.sel_set.borrow_mut().insert(p.id.clone());
    }
    sel_refresh_all_visuals(st);
    sel_update_count(st);
}

fn sel_clear(st: &AppState) {
    st.sel_set.borrow_mut().clear();
    sel_refresh_all_visuals(st);
    sel_update_count(st);
}

fn enter_sel_mode(st: &AppState) {
    st.sel_mode.set(true);
    st.grid.set_selection_mode(gtk::SelectionMode::None);
    st.sel_bar.set_visible(true);
    sel_update_count(st);
    render_photos(st, &[], true);
}

fn exit_sel_mode(st: &AppState) {
    st.sel_mode.set(false);
    st.sel_filter.set(0);
    st.sel_set.borrow_mut().clear();
    st.grid.set_selection_mode(gtk::SelectionMode::Multiple);
    st.sel_bar.set_visible(false);
    sel_refresh_filter_marks(st);
    let all: Vec<Photo> = st.photos.borrow().clone();
    render_photos(st, &all, true);
}

fn sel_refresh_filter_marks(st: &AppState) {
    let cur = st.sel_filter.get();
    for (v, _row, l, base) in st.sel_filter_rows.borrow().iter() {
        let t = if cur == *v { format!("◉ {}", base) } else { format!("○ {}", base) };
        l.set_text(&t);
    }
}

fn sel_update_target_sensitivity(st: &AppState) {
    let has_target = st.sel_target.borrow().is_some();
    for (v, row, _l, _base) in st.sel_filter_rows.borrow().iter() {
        row.set_sensitive(*v < 3 || has_target);
    }
}

/// 工作线程：拉取照片标签
fn spawn_photo_tags(client: ApiClient, photo_id: String, tx: async_channel::Sender<UiMsg>) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async move {
            // 自审：错误与真空分流（轮 241）——此前失败也当空结果静默重试（自掩蔽）；
            // 现在：仅错误重试 1 次，「无标签」是合法状态不重试；最终失败经 LibraryStatus 上传
            let items = match client.photo_tags(&photo_id).await {
                Ok(v) => v,
                Err(first) => {
                    std::thread::sleep(std::time::Duration::from_millis(1200));
                    match client.photo_tags(&photo_id).await {
                        Ok(v) => v,
                        Err(e) => {
                            crate::log_app(&format!("photo tags load failed ({}): {}", photo_id, first));
                            log_err("api", &e);
                    let _ = tx.try_send(UiMsg::LibraryStatus(e));
                            Vec::new()
                        }
                    }
                }
            };
            let _ = tx.try_send(UiMsg::PhotoTags { photo_id, items });
        });
    });
}

/// v2：图库切换菜单重建（含新建入口）
fn rebuild_galleries_menu(st: &AppState) {
    let items = st.galleries.borrow().clone();
    let list = ListBox::new();
    list.set_width_request(210);
    list.add_css_class("hv-menu");
    for g in items.iter() {
        let row = ListBoxRow::new();
        let role_s = g.my_role.clone().unwrap_or_default();
        let cur_mark = if Some(g.id.as_str()) == Some(st.current_gallery.borrow().as_str()) { "◉ " } else { "" };
        let l = Label::new(Some(&format!("{}{}（{}）", cur_mark, g.name, role_s)));
        l.set_xalign(0.0);
        l.set_margin_start(10);
        l.set_margin_end(10);
        l.set_margin_top(6);
        l.set_margin_bottom(6);
        row.set_child(Some(&l));
        let st_c = st.clone();
        let pop_c = st.gallery_pop.clone();
        let gid = g.id.clone();
        row.connect_activate(move |_| {
            *st_c.current_gallery.borrow_mut() = gid.clone();
            {
                // 全量清理过滤器（轮 22 修复，恢复点回退丢失后重应用——旧图库的 category/date/album/uncategorized 不得跨库残留）
                let mut cur = st_c.filter.borrow_mut();
                cur.gallery_id = Some(gid.clone());
                cur.tag_id = None;
                cur.category_id = None;
                cur.date = None;
                cur.uncategorized = false;
                cur.album_id = None;
                cur.q = None;
            }
            st_c.search_entry.set_text("");
            {
                // 自审：批量选择状态是图库级——切库即退出（否则 A 库选择+B 库浏览+批量加入=跨库污染）
                st_c.sel_mode.set(false);
                st_c.sel_filter.set(0);
                st_c.sel_set.borrow_mut().clear();
                *st_c.sel_target.borrow_mut() = None;
                st_c.sel_bar.set_visible(false);
            }
            if let Some(client) = st_c.client.borrow().clone() {
                spawn_load_library(client, st_c.filter.borrow().clone(), st_c.tx.clone());
            }
            pop_c.popdown();
        });
        list.append(&row);
    }
    {
        let row = ListBoxRow::new();
        let l = Label::new(Some(&tr("new_gallery")));
        l.set_xalign(0.0);
        l.set_margin_start(10);
        l.set_margin_end(10);
        l.set_margin_top(6);
        l.set_margin_bottom(6);
        l.add_css_class("hv-secondary");
        row.set_child(Some(&l));
        let st_c = st.clone();
        row.connect_activate(move |_| open_gallery_dialog(&st_c));
        list.append(&row);
    }
    st.gallery_pop.set_child(Some(&list));
    let cur = st.current_gallery.borrow().clone();
    let label = items
        .iter()
        .find(|g| Some(g.id.as_str()) == Some(cur.as_str()))
        .map(|g| g.name.clone())
        .unwrap_or_else(|| tr("gallery"));
    st.gallery_btn_label.set_text(&format!("{}: {}", tr("gallery"), label));
}

/// v2：新建图库对话框（名称→创建→刷新列表并切换）
#[allow(deprecated)] // gtk4 0.11 AlertDialog lacks extra_child/present(Window); migrate with gtk4 upgrade
fn open_gallery_dialog(st: &AppState) {
    let Some(client) = st.client.borrow().clone() else { return };
    let parent = main_window(st);
    let dlg = gtk::Dialog::with_buttons(
        Some(&tr("new_gallery")),
        parent.as_ref(),
        gtk::DialogFlags::MODAL,
        &[("ok", gtk::ResponseType::Ok), ("cancel", gtk::ResponseType::Cancel)],
    );
    dlg.set_default_size(360, 120);
    let area = dlg.content_area();
    area.set_margin_top(12);
    area.set_margin_bottom(4);
    area.set_margin_start(14);
    area.set_margin_end(14);
    let name_label = Label::with_mnemonic(&tr("gallery_name"));
    name_label.set_xalign(0.0);
    let entry = Entry::new();
    let status = Label::new(Some(""));
    status.add_css_class("status-label");
    area.append(&name_label);
    area.append(&entry);
    area.append(&status);
    let client_c = client.clone();
    let st_c = st.clone();
    dlg.connect_response(move |d, resp| {
        if resp == gtk::ResponseType::Ok {
            let name = entry.text().trim().to_string();
            if name.is_empty() {
                status.set_text(&tr("err_empty"));
                return;
            }
            let cl = client_c.clone();
            let st_c = st_c.clone();
            let name_c = name.clone();
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("tokio runtime");
                rt.block_on(async move {
                    match cl.create_gallery(&name_c).await {
                        Ok(g) => {
                            // 自审：错误传播（静默吞错曾让图库列表/对话框空渲染——轮 240 同款）
            let items = match cl.galleries().await {
                Ok(v) => v,
                Err(e) => {
                    log_err("api", &e);
                    let _ = st_c.tx.try_send(UiMsg::LibraryStatus(e));
                    Vec::new()
                }
            };
                            let _ = st_c.tx.try_send(UiMsg::Galleries { items });
                            let _ = st_c.tx.try_send(UiMsg::LibraryStatus(trf("gallery_created", &[&g.name])));
                        }
                        Err(err) => {
                            let _ = st_c.tx.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&err])));
                        }
                    }
                });
            });
        }
        d.close();
    });
    dlg.present();
}

/// 目标分类菜单：分类集变化后整体重建
fn rebuild_target_menu(st: &AppState) {
    let list = ListBox::new();
    list.set_width_request(210);
    list.add_css_class("hv-menu");
    {
        let row = ListBoxRow::new();
        let l = Label::new(Some(&tr("sel_target_clear")));
        l.set_xalign(0.0);
        l.set_margin_start(10);
        l.set_margin_end(10);
        l.set_margin_top(6);
        l.set_margin_bottom(6);
        row.set_child(Some(&l));
        let st_c = st.clone();
        let pop_c = st.sel_target_pop.clone();
        row.connect_activate(move |_| {
            *st_c.sel_target.borrow_mut() = None;
            st_c.sel_target_label.set_text(&format!("{}: {}", tr("sel_target"), tr("sel_target_none")));
            sel_update_target_sensitivity(&st_c);
            pop_c.popdown();
        });
        list.append(&row);
    }
    for c in st.categories_state.borrow().iter() {
        let row = ListBoxRow::new();
        let l = Label::new(None);
        l.set_use_markup(true);
        l.set_markup(&format!("{} {}", dot_markup(&c.color), glib::markup_escape_text(&c.name)));
        l.set_xalign(0.0);
        l.set_margin_start(10);
        l.set_margin_end(10);
        l.set_margin_top(6);
        l.set_margin_bottom(6);
        row.set_child(Some(&l));
        let st_c = st.clone();
        let pop_c = st.sel_target_pop.clone();
        let cat = c.clone();
        row.connect_activate(move |_| {
            *st_c.sel_target.borrow_mut() = Some(cat.clone());
            st_c.sel_target_label.set_text(&format!("{}: {}", tr("sel_target"), cat.name));
            sel_update_target_sensitivity(&st_c);
            pop_c.popdown();
        });
        list.append(&row);
    }
    st.sel_target_pop.set_child(Some(&list));
    sel_update_target_sensitivity(st);
}

/// 照片右键菜单项构建（网格卡与列表行共用；此前仅网格卡有菜单——列表视图完全无右键操作）
fn photo_menu_items(st: &AppState, pid: &str) -> Vec<CtxItem> {
    let pid = pid.to_string();
    let Some(photo) = st.photos.borrow().iter().find(|p| p.id == pid).cloned() else { return Vec::new(); };
    let mut items: Vec<CtxItem> = Vec::new();
    let st_o = st.clone();
    let pid_o = pid.clone();
    items.push(ctx(tr("open_photo"), move || {
        let idx = st_o.photos.borrow().iter().position(|p| p.id == pid_o);
        if let Some(i) = idx {
            st_o.open_viewer(i);
        }
    }));
    let cats = st.categories_state.borrow();
    if !cats.is_empty() {
        items.push(ctx_header(format!("<b>{}</b>", tr("add_to"))));
        for c in cats.iter() {
            let key = st.keymap.borrow().iter().find(|(_, v)| v.as_str() == c.id).map(|(k, _)| *k);
            let key_s = key.map(|k| format!(" [{}]", k)).unwrap_or_default();
            let label = format!("{} {}{}", dot_markup(&c.color), glib::markup_escape_text(&c.name), key_s);
            let st_m = st.clone();
            let cid = c.id.clone();
            let cname = c.name.clone();
            let pid_m = pid.clone();
            items.push(ctx(label, move || {
                if let Some(client) = st_m.client.borrow().clone() {
                    let filter = st_m.filter.borrow().clone();
                    let tx = st_m.tx.clone();
                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .expect("tokio runtime");
                        rt.block_on(async move {
                            match client.move_photo(&pid_m, Some(&cid)).await {
                                Ok(_) => {
                                    let _ = tx.try_send(UiMsg::LibraryStatus(trf("mark_added", &[&cname, "1"])));
                                    spawn_load_library(client, filter, tx);
                                }
                                Err(e) => {
                                    let _ = tx.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                                }
                            }
                        });
                    });
                }
            }));
        }
    }
    drop(cats);
    // 移出：从照片当前所属分类中选（csv 名称匹配 id）
    let member_names: Vec<String> = photo
        .categories_csv
        .as_deref()
        .map(|s| {
            s.split(";;")
                .filter(|pair| !pair.is_empty())
                .filter_map(|pair| pair.splitn(2, '|').nth(1).map(String::from))
                .collect()
        })
        .unwrap_or_default();
    if !member_names.is_empty() {
        items.push(ctx_header(format!("<b>{}</b>", tr("remove_from"))));
        let cats = st.categories_state.borrow();
        for name in &member_names {
            let Some(c) = cats.iter().find(|x| &x.name == name) else { continue };
            let label = format!("{} {}", dot_markup(&c.color), glib::markup_escape_text(&c.name));
            let st_u = st.clone();
            let _cid = c.id.clone();
            let cname = c.name.clone();
            let pid_u = pid.clone();
            items.push(ctx(label, move || {
                if let Some(client) = st_u.client.borrow().clone() {
                    let filter = st_u.filter.borrow().clone();
                    let tx = st_u.tx.clone();
                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .expect("tokio runtime");
                        rt.block_on(async move {
                            match client.move_photo(&pid_u, None).await {
                                Ok(_) => {
                                    let _ = tx.try_send(UiMsg::LibraryStatus(trf("mark_removed", &[&cname, "1"])));
                                    spawn_load_library(client, filter, tx);
                                }
                                Err(e) => {
                                    let _ = tx.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                                }
                            }
                        });
                    });
                }
            }));
        }
    }
    // VC-19：加入相册（列出全部相册；单选加入）
    {
        let albums = st.albums_state.borrow().clone();
        if !albums.is_empty() {
            items.push(ctx_header(format!("<b>{}</b>", tr("add_to_album"))));
            for a in albums.iter() {
                let st_a = st.clone();
                let aid = a.id.clone();
                let aname = a.name.clone();
                let pid_a = pid.clone();
                items.push(ctx(aname, move || {
                    if let Some(client) = st_a.client.borrow().clone() {
                        let filter = st_a.filter.borrow().clone();
                        let tx = st_a.tx.clone();
                        let pid2 = pid_a.clone();
                        let aid2 = aid.clone();
                        std::thread::spawn(move || {
                            let rt = tokio::runtime::Builder::new_current_thread()
                                .enable_all()
                                .build()
                                .expect("tokio runtime");
                            rt.block_on(async move {
                                match client.add_album_photo(&aid2, &pid2).await {
                                    Ok(()) => {
                                        let _ = tx.try_send(UiMsg::LibraryStatus(tr("album_added").to_string()));
                                        spawn_load_library(client, filter, tx);
                                    }
                                    Err(e) => {
                                        let _ = tx.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                                    }
                                }
                            });
                        });
                    }
                }));
            }
        }
    }
    // VC-19：当前处于相册视图时——移出该相册
    {
        let cur_album = st.filter.borrow().album_id.clone();
        if let Some(aid_view) = cur_album {
            let st_rm = st.clone();
            let pid_rm = pid.clone();
            items.push(ctx(tr("remove_from_album"), move || {
                if let Some(client) = st_rm.client.borrow().clone() {
                    let filter = st_rm.filter.borrow().clone();
                    let tx = st_rm.tx.clone();
                    let pid2 = pid_rm.clone();
                    let aid2 = aid_view.clone();
                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .expect("tokio runtime");
                        rt.block_on(async move {
                            match client.remove_album_photo(&aid2, &pid2).await {
                                Ok(()) => {
                                    let _ = tx.try_send(UiMsg::LibraryStatus(tr("album_removed").to_string()));
                                    spawn_load_library(client, filter, tx);
                                }
                                Err(e) => {
                                    let _ = tx.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                                }
                            }
                        });
                    });
                }
            }));
        }
    }
    // VC-18：删除照片（确认 AlertDialog）
    {
        let st_del = st.clone();
        let pid_del = pid.clone();
        items.push(ctx(tr("delete"), move || {
            let Some(win_d) = main_window(&st_del) else { return };
            let ad = gtk::AlertDialog::builder()
                .modal(true)
                .message(tr("del_photo_title"))
                .detail(tr("del_photo_detail"))
                .buttons([tr("cancel"), tr("del_photo_btn")])
                .cancel_button(0)
                .default_button(1)
                .build();
            let st_d = st_del.clone();
            let pid_d = pid_del.clone();
            ad.choose(Some(&win_d), gio::Cancellable::NONE, move |res| {
                if !matches!(res, Ok(1)) { return; }
                let Some(client) = st_d.client.borrow().clone() else { return };
                let filter = st_d.filter.borrow().clone();
                let tx = st_d.tx.clone();
                let pid2 = pid_d.clone();
                std::thread::spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("tokio runtime");
                    rt.block_on(async move {
                        match client.delete_photo(&pid2).await {
                            Ok(()) => {
                                let _ = tx.try_send(UiMsg::LibraryStatus(tr("del_photo_done").to_string()));
                                spawn_load_library(client, filter, tx);
                            }
                            Err(e) => {
                                let _ = tx.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                            }
                        }
                    });
                });
            });
        }));
    }
    // 半成品收尾：分类标记 UI（API/i18n 早已具备，此前 GUI 未接线——照片永远无法归入分类）
    {
        let st_m = st.clone();
        let pid_m = pid.clone();
        items.push(ctx(tr("mark_category"), move || {
            let cats = st_m.categories_state.borrow().clone();
            if cats.is_empty() {
                let _ = st_m.tx.try_send(UiMsg::LibraryStatus(tr("mark_no_category").to_string()));
                return;
            }
            let Some(win_m) = main_window(&st_m) else { return };
            let pop = gtk::Popover::new();
            pop.set_parent(&win_m);
            let list = gtk::ListBox::new();
            list.set_selection_mode(gtk::SelectionMode::None);
            for c in &cats {
                let row = gtk::ListBoxRow::new();
                let l = Label::new(Some(&c.name));
                l.set_xalign(0.0);
                l.set_margin_start(10);
                l.set_margin_end(10);
                l.set_margin_top(6);
                l.set_margin_bottom(6);
                row.set_child(Some(&l));
                let st_p = st_m.clone();
                let pid_p = pid_m.clone();
                let cid_p = c.id.clone();
                let cname_p = c.name.clone();
                let pop_p = pop.clone();
                row.connect_activate(move |_| {
                    if let Some(client) = st_p.client.borrow().clone() {
                        let filter = st_p.filter.borrow().clone();
                        let tx2 = st_p.tx.clone();
                        let cid2 = cid_p.clone();
                        let pid2 = pid_p.clone();
                        let cname2 = cname_p.clone();
                        std::thread::spawn(move || {
                            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
                            rt.block_on(async move {
                                match client.mark(&cid2, std::slice::from_ref(&pid2)).await {
                                    Ok((added, _dup, _keys)) => {
                                        let _ = tx2.try_send(UiMsg::LibraryStatus(trf("mark_added", &[&cname2, &added.to_string()])));
                                        spawn_load_library(client, filter, tx2);
                                    }
                                    Err(e) => {
                                        let _ = tx2.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                                    }
                                }
                            });
                        });
                    }
                    pop_p.popdown();
                    pop_p.unparent();
                });
                list.append(&row);
            }
            pop.set_child(Some(&list));
            pop.popup();
        }));
        // 当前处于分类视图时——移出该分类
        let cur_cat = st.filter.borrow().category_id.clone();
        if let Some(cid) = cur_cat {
            let cat_name = st.categories_state.borrow().iter().find(|c| c.id == cid).map(|c| c.name.clone()).unwrap_or_default();
            let st_u = st.clone();
            let pid_u = pid.clone();
            items.push(ctx(tr("unmark_category"), move || {
                if let Some(client) = st_u.client.borrow().clone() {
                    let filter = st_u.filter.borrow().clone();
                    let tx2 = st_u.tx.clone();
                    let cid2 = cid.clone();
                    let pid2 = pid_u.clone();
                    let cn2 = cat_name.clone();
                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
                        rt.block_on(async move {
                            match client.unmark(&cid2, &pid2).await {
                                Ok(()) => {
                                    let _ = tx2.try_send(UiMsg::LibraryStatus(trf("mark_removed", &[&cn2, "1"])));
                                    spawn_load_library(client, filter, tx2);
                                }
                                Err(e) => {
                                    let _ = tx2.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                                }
                            }
                        });
                    });
                }
            }));
        }
    }
    items
}

/// 网格卡右键菜单：打开 / 加入分类 / 移出分类（桌面图片管理器惯例）
fn attach_cell_menu(cell: &GtkBox, st: &AppState, pid: String) {
    let st_c = st.clone();
    let cell_c = cell.clone();
    let gesture = gtk::GestureClick::new();
    gesture.set_button(gdk::BUTTON_SECONDARY);
    gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
    gesture.connect_pressed(move |g, _n, x, y| {
        if g.current_button() != gdk::BUTTON_SECONDARY {
            return;
        }
        let items = photo_menu_items(&st_c, &pid);
        if items.is_empty() {
            return;
        }
        show_ctx_menu(&cell_c, x, y, items);
    });
    cell.add_controller(gesture);
}

/// VC-19：相册新建/重命名对话框（无色板，仅名称）
/// gtk4 0.11 AlertDialog 缺文本输入位——沿用 Dialog deprecated API（升级专项统一迁移）
#[allow(deprecated)]
fn open_album_dialog(st: &AppState, editing: Option<Album>) {
    let Some(win) = main_window(st) else { return };
    let title = if editing.is_some() { tr("rename_album") } else { tr("new_album") };
    let dlg = gtk::Dialog::with_buttons(
        Some(&title),
        Some(&win),
        gtk::DialogFlags::MODAL,
        &[(&tr("save"), gtk::ResponseType::Ok), (&tr("cancel"), gtk::ResponseType::Cancel)],
    );
    dlg.set_transient_for(Some(&win));
    dlg.set_default_size(380, -1);
    let area = dlg.content_area();
    area.set_spacing(8);
    area.set_margin_top(12);
    area.set_margin_bottom(4);
    area.set_margin_start(14);
    area.set_margin_end(14);
    let name_label = Label::with_mnemonic(&tr("album_name"));
    name_label.set_xalign(0.0);
    let entry = Entry::new();
    if let Some(a) = &editing {
        entry.set_text(&a.name);
    }
    let status = Label::new(Some(""));
    status.add_css_class("status-label");
    area.append(&name_label);
    area.append(&entry);
    area.append(&status);
    let st_rsp = st.clone();
    let entry_rsp = entry.clone();
    dlg.connect_response(move |d, resp| {
        if !matches!(resp, gtk::ResponseType::Ok) {
            d.destroy();
            return;
        }
        let name = entry_rsp.text().trim().to_string();
        if name.is_empty() {
            status.set_text(&tr("album_name_empty"));
            return;
        }
        let Some(client) = st_rsp.client.borrow().clone() else { return };
        let filter = st_rsp.filter.borrow().clone();
        let tx = st_rsp.tx.clone();
        let editing_id = editing.as_ref().map(|a| a.id.clone());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                let r = match &editing_id {
                    Some(id) => client.rename_album(id, &name).await.map(|_| ()),
                    None => client.create_album(&name).await.map(|_| ()),
                };
                match r {
                    Ok(()) => {
                        let _ = tx.try_send(UiMsg::LibraryStatus(tr("album_saved").to_string()));
                        spawn_load_library(client, filter, tx);
                    }
                    Err(e) => {
                        let _ = tx.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                    }
                }
            });
        });
        d.destroy();
    });
    dlg.show();
}

/// 侧栏分类行：色点+名称+键位徽标+计数；单击=过滤；右键=重命名/删除/快捷键
fn build_category_row(st: &AppState, list: &ListBox, c: &Category) {
    let key_char = st.keymap.borrow().iter().find(|(_, v)| v.as_str() == c.id).map(|(k, _)| *k);
    let name_l = Label::new(None);
    name_l.set_use_markup(true);
    name_l.set_markup(&format!("{} {}", dot_markup(&c.color), glib::markup_escape_text(&c.name)));
    name_l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name_l.set_max_width_chars(10);
    name_l.set_hexpand(true);
    name_l.set_xalign(0.0);
    let body = GtkBox::new(gtk::Orientation::Horizontal, 4);
    body.set_margin_start(6);
    body.set_margin_end(6);
    body.append(&name_l);
    if let Some(k) = key_char {
        let badge = Label::new(Some(&k.to_string()));
        badge.add_css_class("hv-key");
        body.append(&badge);
    }
    let count = Label::new(Some(&c.photo_count.to_string()));
    count.add_css_class("hv-count");
    body.append(&count);
    let lb = gtk::ListBoxRow::new();
    lb.set_child(Some(&body));

    let click_f = st.filter.clone();
    let cid = c.id.clone();
    lb.connect_activate(move |_| {
        let mut cur = click_f.borrow_mut();
        cur.uncategorized = false;
        cur.date = None;
        cur.category_id =
            if cur.category_id.as_deref() == Some(cid.as_str()) { None } else { Some(cid.clone()) };
    });

    let st_m = st.clone();
    let c_m = c.clone();
    let lb_g = lb.clone();
    let gesture = gtk::GestureClick::new();
    gesture.set_button(gdk::BUTTON_SECONDARY);
    gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
    gesture.connect_pressed(move |g, _n, x, y| {
        if g.current_button() != gdk::BUTTON_SECONDARY {
            return;
        }
        let items = category_menu_items(&st_m, &c_m);
        show_ctx_menu(&lb_g, x, y, items);
    });
    lb.add_controller(gesture);

    list.append(&lb);
}

/// 分类行右键菜单项：重命名 / 删除 / 快捷键 1-9（◉=当前绑定，点击已绑键=取消）
fn category_menu_items(st: &AppState, c: &Category) -> Vec<CtxItem> {
    let mut items: Vec<CtxItem> = Vec::new();
    let st_r = st.clone();
    let c_r = c.clone();
    items.push(ctx(tr("rename"), move || open_category_dialog(&st_r, Some(c_r))));
    let st_d = st.clone();
    let c_d = c.clone();
    items.push(ctx(tr("delete"), move || confirm_delete_category(&st_d, c_d)));
    for k in "123456789".chars() {
        let bound_to_this = st.keymap.borrow().get(&k).map(|v| v.as_str()) == Some(c.id.as_str());
        let marker = if bound_to_this { "◉" } else { "○" };
        let label = format!("{} {}  {}", marker, k, tr("hotkey"));
        let st_k = st.clone();
        let c_k = c.clone();
        items.push(ctx(label, move || {
            let cid = c_k.id.clone();
            {
                let mut map = st_k.keymap.borrow_mut();
                if map.get(&k).map(|v| v.as_str()) == Some(cid.as_str()) {
                    map.remove(&k); // 已绑定 → 取消
                } else {
                    map.retain(|_, v| v.as_str() != cid.as_str()); // 分类旧键解绑
                    map.insert(k, cid.clone()); // 绑到当前键（覆盖原绑定）
                }
                config::save_keymap(&map);
            }
            if let Some(client) = st_k.client.borrow().clone() {
                let f = st_k.filter.borrow().clone();
                spawn_load_library(client, f, st_k.tx.clone());
            }
        }));
    }
    items
}

/// 新建/重命名分类对话框（名称+色板；桌面对话框惯例，无常驻输入框）
#[allow(deprecated)] // same: AlertDialog migration deferred to gtk4 upgrade
fn open_category_dialog(st: &AppState, editing: Option<Category>) {
    let Some(win) = main_window(st) else { return };
    let title = if editing.is_some() { tr("rename_category") } else { tr("new_category") };
    let dlg = gtk::Dialog::with_buttons(
        Some(&title),
        Some(&win),
        gtk::DialogFlags::MODAL,
        &[(&tr("save"), gtk::ResponseType::Ok), (&tr("cancel"), gtk::ResponseType::Cancel)],
    );
    dlg.set_transient_for(Some(&win));
    dlg.set_default_size(380, -1);
    let area = dlg.content_area();
    area.set_spacing(8);
    area.set_margin_top(12);
    area.set_margin_bottom(4);
    area.set_margin_start(14);
    area.set_margin_end(14);

    let name_label = Label::with_mnemonic(&tr("category_name"));
    name_label.set_xalign(0.0);
    let entry = Entry::new();
    if let Some(c) = &editing {
        entry.set_text(&c.name);
    }
    let status = Label::new(Some(""));
    status.add_css_class("status-label");

    area.append(&name_label);
    area.append(&entry);
    area.append(&status);

    // 色板（设计系统分类色 8 色 + 无色；◉=选中）
    const COLORS: [&str; 8] = ["#41ba41", "#38bdf8", "#7dd3fc", "#fbbf24", "#fb923c", "#f43146", "#a78bfa", "#94a3b8"];
    let mut defs: Vec<Option<&'static str>> = vec![None];
    defs.extend(COLORS.iter().copied().map(Some));
    let sel: Rc<std::cell::RefCell<Option<String>>> =
        Rc::new(std::cell::RefCell::new(editing.as_ref().and_then(|c| c.color.clone())));
    let palette = GtkBox::new(gtk::Orientation::Horizontal, 4);
    let mut glyphs_v: Vec<Label> = Vec::new();
    for defc in defs.iter().copied() {
        let bl = Label::new(None);
        let btn = Button::new();
        btn.set_child(Some(&bl));
        btn.set_size_request(34, 30);
        let sel_c = sel.clone();
        btn.connect_clicked(move |_| {
            *sel_c.borrow_mut() = defc.map(|s| s.to_string());
        });
        glyphs_v.push(bl);
        palette.append(&btn);
    }
    let glyphs = Rc::new(RefCell::new(glyphs_v));
    let refresh = {
        let glyphs = glyphs.clone();
        let sel = sel.clone();
        let defs = defs.clone();
        move || {
            let s = sel.borrow().clone();
            let gs = glyphs.borrow();
            for (l, defc) in gs.iter().zip(defs.iter()) {
                let g: &str = match defc {
                    Some(c) => {
                        if s.as_deref() == Some(*c) { "◉" } else { "●" }
                    }
                    None => {
                        if s.is_none() { "◉" } else { "○" }
                    }
                };
                let markup = match defc {
                    Some(c) => format!("<span foreground=\"{}\">{}</span>", c, g),
                    None => format!("<span foreground=\"#94a3b8\">{}</span>", g),
                };
                l.set_markup(&markup);
            }
        }
    };
    refresh();
    area.append(&palette);

    let st_rsp = st.clone();
    let entry_rsp = entry.clone();
    let sel_rsp = sel.clone();
    let status_rsp = status.clone();
    dlg.connect_response(move |d, resp| {
        if !matches!(resp, gtk::ResponseType::Ok) {
            d.destroy();
            return;
        }
        let name = entry_rsp.text().trim().to_string();
        if name.is_empty() {
            status_rsp.set_text(&tr("category_name_empty"));
            return;
        }
        let color = sel_rsp.borrow().clone();
        let Some(client) = st_rsp.client.borrow().clone() else { return };
        let filter = st_rsp.filter.borrow().clone();
        let tx = st_rsp.tx.clone();
        let editing_id = editing.as_ref().map(|c| c.id.clone());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                let result = match &editing_id {
                    Some(id) => client.update_category(id, &name, color.as_deref()).await.map(|_| ()),
                    None => client.create_category(&name, color.as_deref()).await.map(|_| ()),
                };
                match result {
                    Ok(()) => spawn_load_library(client, filter, tx),
                    Err(e) => {
                        let _ = tx.try_send(UiMsg::LibraryStatus(trf("create_failed", &[&e])));
                    }
                }
            });
        });
        d.destroy();
    });
    dlg.present();
}

/// 删除分类二次确认（AlertDialog 原生确认；照片保留变未分类）
fn confirm_delete_category(st: &AppState, c: Category) {
    let Some(win) = main_window(st) else { return };
    let detail = trf("delete_category_confirm", &[&c.name]);
    let ad = gtk::AlertDialog::builder()
        .modal(true)
        .message(tr("delete"))
        .detail(&detail)
        .buttons([tr("cancel"), tr("del_photo_btn")])
        .build();
    let st_c = st.clone();
    let cid = c.id.clone();
    ad.choose(Some(&win), gio::Cancellable::NONE, move |res| {
        if let Ok(1) = res {
            {
                // 自审：删除的分类若是当前过滤器——先清悬挂过滤（避免重载按已删 ID 过滤）
                let mut cur = st_c.filter.borrow_mut();
                if cur.category_id.as_deref() == Some(cid.as_str()) {
                    cur.category_id = None;
                }
            }
            {
                // 自审：批量目标若是被删分类——同步清空（批量加入不再打已删 ID）
                let mut tgt = st_c.sel_target.borrow_mut();
                if tgt.as_ref().map(|c| c.id.as_str()) == Some(cid.as_str()) {
                    *tgt = None;
                }
            }
            if let Some(client) = st_c.client.borrow().clone() {
                let filter = st_c.filter.borrow().clone();
                let tx = st_c.tx.clone();
                std::thread::spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("tokio runtime");
                    rt.block_on(async move {
                        match client.delete_category(&cid).await {
                            Ok(()) => spawn_load_library(client, filter, tx),
                            Err(e) => {
                                let _ = tx.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                            }
                        }
                    });
                });
            }
        }
    });
}

/// 侧栏行激活 → 以当前 filter 重载库
fn install_click_reload(
    list: &ListBox,
    client_state: Rc<RefCell<Option<ApiClient>>>,
    filter: Rc<RefCell<Filter>>,
    tx: async_channel::Sender<UiMsg>,
) {
    list.connect_row_activated(move |_, _| {
        if let Some(client) = client_state.borrow().clone() {
            let f = filter.borrow().clone();
            spawn_load_library(client, f, tx.clone());
        }
    });
}

// ================= 拖拽画框状态 =================
thread_local! {
    static DRAG_START: RefCell<Option<(f64, f64)>> = const { RefCell::new(None) };
}

fn drag_state_start(st: &AppState, x: f64, y: f64) {
    DRAG_START.with(|s| *s.borrow_mut() = Some((x, y)));
    st.ui.fixed.move_(&st.ui.draft, x as f64, y as f64);
    st.ui.draft.set_size_request(1, 1);
}

fn drag_state_update(st: &AppState, dx: f64, dy: f64) {
    let Some((sx, sy)) = DRAG_START.with(|s| *s.borrow()) else { return };
    let (x, y) = (sx.min(sx + dx), sy.min(sy + dy));
    let (w, h) = (dx.abs().max(1.0), dy.abs().max(1.0));
    st.ui.fixed.move_(&st.ui.draft, x as f64, y as f64);
    st.ui.draft.set_size_request(w as i32, h as i32);
}

fn drag_state_end(st: &AppState, dx: f64, dy: f64) {
    let Some((sx, sy)) = DRAG_START.with(|s| s.borrow_mut().take()) else { return };
    st.ui.draft.set_visible(false);
    let v = st.viewer.borrow();
    if v.tex_w == 0 || v.tex_h == 0 {
        return;
    }
    let (disp_w, disp_h) = (v.tex_w as f64 * v.zoom, v.tex_h as f64 * v.zoom);
    drop(v);
    let (ex, ey) = (sx + dx, sy + dy);
    let (x0, y0, x1, y1) = (sx.min(ex), sy.min(ey), sx.max(ex), sy.max(ey));
    if (x1 - x0) < 5.0 || (y1 - y0) < 5.0 {
        // 拖拽太小 → 整图批注
        st.viewer.borrow_mut().pending_region = None;
        st.ui.hint.set_text(&tr("whole_anno_hint"));
    } else {
        let region_disp = (
            (x0 / disp_w).clamp(0.0, 1.0),
            (y0 / disp_h).clamp(0.0, 1.0),
            ((x1 - x0) / disp_w).clamp(0.01, 1.0),
            ((y1 - y0) / disp_h).clamp(0.01, 1.0),
        );
        // 旋转视图坐标 → 原图归一化坐标（逆变换；批注永久存原图口径）
        let rot = st.viewer.borrow().rotation;
        let region = region_from_rotated(
            rot,
            region_disp.0,
            region_disp.1,
            region_disp.2,
            region_disp.3,
        );
        let region = (region.0.clamp(0.0, 1.0), region.1.clamp(0.0, 1.0), region.2.clamp(0.01, 1.0), region.3.clamp(0.01, 1.0));
        st.viewer.borrow_mut().pending_region = Some(region);
        st.viewer.borrow_mut().editing = None;
        st.ui.hint.set_text(&trf(
            "region_anno_hint",
            &[&format!("{:.0}", region.2 * 100.0), &format!("{:.0}", region.3 * 100.0)]
        ));
    }
    st.ui.entry.grab_focus();
}

/// VC-21: 删除图库标签（服务端级联；独立函数避免闭包嵌套地狱）
fn delete_tag_by_id(st: &AppState, tag_id: &str) {
    let Some(client) = st.client.borrow().clone() else { return };
    {
        // 自审：删除的标签若是当前过滤器——先清悬挂过滤（否则重载按已删 ID 过滤=空列表）
        let mut cur = st.filter.borrow_mut();
        if cur.tag_id.as_deref() == Some(tag_id) {
            cur.tag_id = None;
        }
    }
    let filter = st.filter.borrow().clone();
    let tx = st.tx.clone();
    let tid = tag_id.to_string();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async move {
            match client.delete_gallery_tag(&tid).await {
                Ok(()) => {
                    let _ = tx.try_send(UiMsg::LibraryStatus(tr("tag_deleted").to_string()));
                    spawn_load_library(client, filter, tx);
                }
                Err(e) => {
                    let _ = tx.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                }
            }
        });
    });
}

/// 会话过期/登出统一清理（mid-session 401 复用登出按钮的清理链；不调服务端吊销——token 已死）
fn force_logout_to_login(st: &AppState) {
    config::set_setting("token", "");
    *st.client.borrow_mut() = None;
    st.photos.borrow_mut().clear();
    st.picture_map.borrow_mut().clear();
    st.grid.remove_all();
    {
        let mut cur = st.filter.borrow_mut();
        *cur = Filter::default();
    }
    st.sel_set.borrow_mut().clear();
    st.ui.hint.set_text(&tr("session_expired"));
    if let Some(w) = main_window(st) {
        w.set_title(Some("Hermitix Vision"));
    }
    st.stack.set_visible_child_name("login");
}

#[cfg(test)]
mod md_tests {
    use super::{md_to_pango, region_from_rotated, region_to_rotated};

    #[test]
    fn rotation_region_roundtrip() {
        // 正逆往返：region_to_rotated 后 region_from_rotated 应回到原值（90/180/270 全角度）
        let cases = [(0.1, 0.2, 0.3, 0.25), (0.0, 0.0, 1.0, 1.0), (0.5, 0.5, 0.1, 0.1)];
        for rot in [0u32, 90, 180, 270] {
            for &(x, y, w, h) in &cases {
                let (dx, dy, dw, dh) = region_to_rotated(rot, x, y, w, h);
                let (bx, by, bw, bh) = region_from_rotated(rot, dx, dy, dw, dh);
                assert!((bx - x).abs() < 1e-9, "rot {} x: {} vs {}", rot, bx, x);
                assert!((by - y).abs() < 1e-9, "rot {} y: {} vs {}", rot, by, y);
                assert!((bw - w).abs() < 1e-9, "rot {} w: {} vs {}", rot, bw, w);
                assert!((bh - h).abs() < 1e-9, "rot {} h: {} vs {}", rot, bh, h);
            }
        }
    }

    #[test]
    fn escapes_html_first() {
        assert_eq!(md_to_pango("<b>&x</b>"), "&lt;b&gt;&amp;x&lt;/b&gt;");
    }

    #[test]
    fn bold_italic_strike() {
        assert_eq!(md_to_pango("a **bold** b"), "a <b>bold</b> b");
        assert_eq!(md_to_pango("*it*"), "<i>it</i>");
        assert_eq!(md_to_pango("~~s~~"), "<s>s</s>");
        assert_eq!(md_to_pango("**b** *i*"), "<b>b</b> <i>i</i>");
    }

    #[test]
    fn code_span_protected() {
        assert_eq!(md_to_pango("`c`"), "<tt>c</tt>");
        assert_eq!(md_to_pango("**x** `**y**`"), "<b>x</b> <tt>**y**</tt>");
    }

    #[test]
    fn unpaired_delimiter_kept() {
        assert_eq!(md_to_pango("a * b"), "a * b");
        assert_eq!(md_to_pango("a ** b"), "a ** b");
    }

    #[test]
    fn empty_inner_kept() {
        assert_eq!(md_to_pango("****"), "****");
    }
}
