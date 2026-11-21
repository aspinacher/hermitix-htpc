//! GTK4 桌面界面（VC-2/3/4/5）：登录 → 网格墙（缩略图缓存）→ 大图查看器（缩放/切换）→ 文字批注（画框+侧栏）。
//!
//! 线程与内存模型（对齐 hermitix-media 实测模式）：
//! - 网络（reqwest/tokio）全部在工作线程执行，界面更新只经 async-channel 回主线程；
//! - 工作线程都是有限任务；缩略图/批注装载按代数取消；
//! - 主线程状态集中在 AppState（Rc 内部 RefCell），借用只在同步块内短暂持有。

use crate::api_client::{ApiClient, Annotation, Category, Photo};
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
use std::collections::HashMap;
use std::rc::Rc;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

const CELL_W: i32 = 150;
const CELL_H: i32 = 110;
const PAGE_SIZE: u32 = 300;
const ZOOM_STEP: f64 = 1.25;

/// 当前过滤条件（主线程状态）
#[derive(Default, Clone)]
struct Filter {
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
}

/// 工作线程 → GTK 主线程的消息（全部为可 Send 的纯数据）
enum UiMsg {
    LoginStatus(String),
    LibraryStatus(String),
    LoggedIn { client: ApiClient },
    Library { dates: Vec<String>, categories: Vec<Category> },
    Photos { items: Vec<Photo>, replace: bool },
    Thumb { id: String, bytes: Vec<u8> },
    Annotations { photo_id: String, items: Vec<Annotation> },
    AnnoSaved { a: Annotation },
    AnnoDone(String),
    AnnoFailed(String),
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
            let dates = client.dates().await.unwrap_or_default();
            let categories = client.categories().await.unwrap_or_default();
            let _ = tx.try_send(UiMsg::Library { dates, categories });
            let items = client
                .timeline_filtered(
                    filter.category_id.as_deref(),
                    filter.uncategorized,
                    filter.date.as_deref(),
                    filter.q.as_deref(),
                    PAGE_SIZE,
                )
                .await
                .unwrap_or_default();
            let n = items.len();
            let _ = tx.try_send(UiMsg::Photos { items, replace: true });
            log_app(&format!("library loaded: {} photos", n));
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
                if let Some(bytes) = cache::get(&id) {
                    let _ = tx.try_send(UiMsg::Thumb { id, bytes });
                    continue;
                }
                match client.thumb_url(&id).await {
                    Ok(url) => match client.download(&url).await {
                        Ok(bytes) => {
                            cache::put(&id, &bytes);
                            let _ = tx.try_send(UiMsg::Thumb { id, bytes });
                        }
                        Err(_) => continue,
                    },
                    Err(_) => continue,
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
            let resp = client.photo_detail(&photo_id).await;
            let items = match resp {
                Ok(data) => {
                    serde_json::from_value::<Vec<Annotation>>(data["annotations"].clone())
                        .unwrap_or_default()
                }
                Err(_) => Vec::new(),
            };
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
    ui: ViewerUi,
    anno_boxes: Rc<RefCell<Vec<gtk::Widget>>>,
    picture_map: Rc<RefCell<HashMap<String, gtk::Picture>>>,
    stack: gtk::Stack,
    grid: FlowBox,
    categories_state: Rc<RefCell<Vec<Category>>>,
    keymap: Rc<RefCell<HashMap<char, String>>>,
    view_cell_w: Rc<Cell<i32>>,
    tx: async_channel::Sender<UiMsg>,
}

impl AppState {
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
            v.zoom = 1.0;
            v.annotations.clear();
            v.pending_region = None;
            v.editing = None;
        }
        self.ui.file_label.set_text(&photo.object_key);
        self.ui.hint.set_text(&tr("viewer_hint"));
        self.load_texture_from_cache(&photo.id);
        self.stack.set_visible_child_name("viewer");
        if let Some(client) = self.client.borrow().clone() {
            spawn_load_annotations(client, photo.id.clone(), self.tx.clone());
        }
        // 无缓存则触发装载（Thumb 消息会回填查看器）
        if cache::get(&photo.id).is_none() {
            if let Some(client) = self.client.borrow().clone() {
                let gen = self.gen.load(Ordering::SeqCst);
                spawn_thumb_loader(client, vec![photo.id.clone()], gen, self.gen.clone(), self.tx.clone());
            }
        }
        self.refresh_anno_list();
        self.reposition_boxes();
    }

    fn close_viewer(&self) {
        self.stack.set_visible_child_name("library");
    }

    fn load_texture_from_cache(&self, id: &str) -> bool {
        if let Some(bytes) = cache::get(id) {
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
        if let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)) {
            let (w, h) = (texture.width(), texture.height());
            {
                let mut v = self.viewer.borrow_mut();
                v.tex_w = w as i32;
                v.tex_h = h as i32;
            }
            self.ui.pic.set_paintable(Some(&texture));
            self.apply_zoom_layout();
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
            v.zoom = 1.0;
            next
        };
        if let Some(photo) = self.photos.borrow().get(new_index).cloned() {
            self.viewer.borrow_mut().current_id = photo.id.clone();
            self.ui.file_label.set_text(&photo.object_key);
            self.ui.hint.set_text("拖拽图片=区域批注；N=整图批注；Esc=返回；←/→=切换；+/-/0=缩放");
            self.refresh_anno_list();
            self.reposition_boxes();
            if !self.load_texture_from_cache(&photo.id) {
                self.ui.hint.set_text(&tr("loading_original"));
                if let Some(client) = self.client.borrow().clone() {
                    let gen = self.gen.load(Ordering::SeqCst);
                    spawn_thumb_loader(client, vec![photo.id.clone()], gen, self.gen.clone(), self.tx.clone());
                }
            }
            if let Some(client) = self.client.borrow().clone() {
                spawn_load_annotations(client, photo.id.clone(), self.tx.clone());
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
            let (x, y, bw, bh) = (
                a.region_x.unwrap() * w,
                a.region_y.unwrap() * h,
                a.region_w.unwrap() * w,
                a.region_h.unwrap() * h,
            );
            let lbl = Label::new(Some(&a.body));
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
        let list = self.ui.list.clone();
        list.remove_all();
        for (i, a) in annos.iter().enumerate() {
            let tag = if a.has_region() { "▢" } else { "▣" };
            let body = GtkBox::new(gtk::Orientation::Horizontal, 6);
            let lbl = Label::new(Some(&format!("{} {}", tag, a.body)));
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
                st2.delete_annotation(&del_id);
            });
            let _ = i;
        }
    }

    fn save_pending(&self) {
        let body = self.ui.entry.text().trim().to_string();
        if body.is_empty() {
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
                if add {
                    match client.mark(&cid, &ids).await {
                        Ok((added, already, unknown)) => {
                            let _ = tx.try_send(UiMsg::LibraryStatus(format!(
                                "已加入「{}」：+{} 幂等重复 {} 未知 {}",
                                cname,
                                added,
                                already,
                                unknown.len()
                            )));
                        }
                        Err(e) => {
                            let _ = tx.try_send(UiMsg::LibraryStatus(trf("anno_failed", &[&e])));
                            return;
                        }
                    }
                } else {
                    let mut ok = 0usize;
                    for id in &ids {
                        if client.unmark(&cid, id).await.is_ok() {
                            ok += 1;
                        }
                    }
                    let _ = tx.try_send(UiMsg::LibraryStatus(trf("mark_removed", &[&cname, &ok.to_string()])));
                }
                // 刷新计数与网格（标记结果立即可见）
                spawn_load_library(client, filter, tx);
            });
        });
    }

    /// 拖拽/对话框上传（VC-11/VI-11）：逐个上传 → 进度反馈 → 完成后刷新库
    fn upload_files(&self, files: Vec<(String, Vec<u8>)>) {
        if files.is_empty() {
            return;
        }
        let Some(client) = self.client.borrow().clone() else { return };
        let filter = self.filter.borrow().clone();
        let tx = self.tx.clone();
        let total = files.len();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                let mut ok = 0usize;
                let mut fail = 0usize;
                for (i, (name, bytes)) in files.into_iter().enumerate() {
                    let _ = tx.try_send(UiMsg::LibraryStatus(format!(
                        "上传中 {}/{}：{}",
                        i + 1,
                        total,
                        name
                    )));
                    match client.upload(&name, bytes).await {
                        Ok(_) => ok += 1,
                        Err(e) => {
                            fail += 1;
                            let _ = tx.try_send(UiMsg::LibraryStatus(trf("upload_fail_one", &[&name, &e])));
                        }
                    }
                }
                let _ = tx.try_send(UiMsg::LibraryStatus(trf("upload_done", &[&ok.to_string(), &fail.to_string()])));
                spawn_load_library(client, filter, tx);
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
    login_card.set_width_request(420);

    let title = Label::new(Some("HERMITIX VISION"));
    title.add_css_class("app-title");
    let subtitle = Label::new(Some(&tr("tagline")));
    subtitle.add_css_class("app-sub");

    let server_label = Label::with_mnemonic(&tr("server_addr"));
    server_label.add_css_class("field-label");
    server_label.set_xalign(0.0);
    let server_entry = Entry::new();
    server_entry.set_text("http://127.0.0.1:18080");

    let user_label = Label::with_mnemonic(&tr("username"));
    user_label.add_css_class("field-label");
    user_label.set_xalign(0.0);
    let user_entry = Entry::new();
    user_entry.set_placeholder_text(Some("账号"));
    user_entry.set_text("musictest");

    let pass_label = Label::with_mnemonic(&tr("password"));
    pass_label.add_css_class("field-label");
    pass_label.set_xalign(0.0);
    let pass_entry = Entry::new();
    pass_entry.set_placeholder_text(Some("密码"));
    pass_entry.set_text("Music#2026pass");
    pass_entry.set_visibility(false);

    let login_btn = Button::with_label(&tr("login"));
    login_btn.add_css_class("primary-btn");
    let login_status = Label::new(Some(""));
    login_status.add_css_class("status-label");

    login_card.append(&title);
    login_card.append(&subtitle);
    login_card.append(&server_label);
    login_card.append(&user_label);
    login_card.append(&user_entry);
    login_card.append(&pass_label);
    login_card.append(&pass_entry);
    login_card.append(&login_btn);
    login_card.append(&login_status);

    // ---------- 图库页 ----------
    let topbar = GtkBox::new(gtk::Orientation::Horizontal, 10);
    topbar.add_css_class("topbar");
    let top_title = Label::new(Some("HERMITIX VISION"));
    top_title.add_css_class("list-title");
    let top_status = Label::new(Some(""));
    top_status.set_hexpand(true);
    top_status.set_xalign(0.0);
    let refresh_btn = Button::with_label(&tr("refresh"));
    let select_all_btn = Button::with_label(&tr("select_all"));
    let upload_btn = Button::with_label(&tr("upload"));
    let export_btn = Button::with_label(&tr("export"));
    let sidebar_btn = Button::with_label(&tr("sidebar_toggle"));
    let view_btn = Button::with_label(&trf("view_label", &[&tr("view_medium")]));
    let account_btn = Button::with_label(&tr("account"));
    let search_entry = Entry::new();
    search_entry.set_placeholder_text(Some(&tr("search_ph")));
    search_entry.set_width_request(230);
    topbar.append(&top_title);
    topbar.append(&search_entry);
    topbar.append(&top_status);
    topbar.append(&view_btn);
    topbar.append(&export_btn);
    topbar.append(&sidebar_btn);
    topbar.append(&upload_btn);
    topbar.append(&select_all_btn);
    topbar.append(&account_btn);
    topbar.append(&refresh_btn);

    let side = GtkBox::new(gtk::Orientation::Vertical, 6);
    side.set_width_request(230);
    side.set_margin_top(10);
    side.set_margin_start(10);

    let cats_title = Label::new(Some(&tr("categories_head")));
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

    let library = GtkBox::new(gtk::Orientation::Vertical, 0);
    let body = GtkBox::new(gtk::Orientation::Horizontal, 0);
    body.append(&side);
    body.append(&grid_scroll);
    library.append(&topbar);
    library.append(&body);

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
    let anno_title = Label::new(Some(&tr("annotations_n").replace("{}", "").trim().to_string()));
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
    stack.add_named(&login_card, Some("login"));
    stack.add_named(&library, Some("library"));
    stack.add_named(&viewer_page, Some("viewer"));

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Hermitix Vision")
        .default_width(1180)
        .default_height(760)
        .child(&stack)
        .build();
    window.present();

    // ---------- 状态 ----------
    let view_cell_w: std::rc::Rc<std::cell::Cell<i32>> = std::rc::Rc::new(std::cell::Cell::new(150));
    let mut st = AppState {
        client: Rc::new(RefCell::new(None)),
        filter: Rc::new(RefCell::new(Filter::default())),
        photos: Rc::new(RefCell::new(Vec::new())),
        viewer: Rc::new(RefCell::new(Viewer::new())),
        gen: Arc::new(AtomicU64::new(0)),
        ui: ViewerUi {
            pic: pic.clone(),
            fixed: fixed.clone(),
            draft: draft.clone(),
            file_label: file_label.clone(),
            hint: hint.clone(),
            list: anno_list.clone(),
            entry: entry.clone(),
        },
        anno_boxes: Rc::new(RefCell::new(Vec::new())),
        picture_map: Rc::new(RefCell::new(HashMap::new())),
        stack: stack.clone(),
        grid: grid.clone(),
        categories_state: Rc::new(RefCell::new(Vec::new())),
        keymap: Rc::new(RefCell::new(config::load_keymap())),
        view_cell_w: view_cell_w.clone(),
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
                if client.dates().await.is_ok() {
                    let _ = al_tx.try_send(UiMsg::LoggedIn { client });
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

    // ---------- 消息循环 ----------
    let st_loop = st.clone();
    let login_status_loop = login_status.clone();
    let cats_list_loop = cats_list.clone();
    let dates_list_loop = dates_list.clone();
    let top_status_loop = top_status.clone();
    let zoom_label_loop = zoom_label.clone();
    let view_cell_w_tx = view_cell_w.clone();
    glib::spawn_future_local(async move {
        while let Ok(msg) = rx.recv().await {
            match msg {
                UiMsg::LoginStatus(s) => login_status_loop.set_text(&s),
                UiMsg::LibraryStatus(s) => top_status_loop.set_text(&s),
                UiMsg::LoggedIn { client } => {
                    
                    *st_loop.client.borrow_mut() = Some(client.clone());
                    st_loop.stack.set_visible_child_name("library");
                    let f = st_loop.filter.borrow().clone();
                    spawn_load_library(client, f, st_loop.tx.clone());
                }
                UiMsg::Library { dates, categories } => {
                    // 分类状态 + 键位默认（按创建顺序补 1-9）
                    *st_loop.categories_state.borrow_mut() = categories.clone();
                    {
                        let mut map = st_loop.keymap.borrow_mut();
                        config::ensure_defaults(&mut map, &categories);
                        config::save_keymap(&map);
                    }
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
                }
                UiMsg::Photos { items, replace } => {
                    log_app(&format!("photos received: {} items (replace={})", items.len(), replace));
                    if replace {
                        st_loop.picture_map.borrow_mut().clear();
                        *st_loop.photos.borrow_mut() = items.clone();
                        st_loop.gen.fetch_add(1, Ordering::SeqCst);
                        st_loop.grid.remove_all();
                    }
                    let gen = st_loop.gen.load(Ordering::SeqCst);
                    {
                        let mut map = st_loop.picture_map.borrow_mut();
                        for p in &items {
                            let cell = GtkBox::new(gtk::Orientation::Vertical, 2);
                            if p.thumb_key.is_some() {
                                // 有服务端缩略图 → Picture（Thumb 消息回填）
                                let pic = gtk::Picture::new();
                                pic.set_size_request(CELL_W, CELL_H);
                                cell.append(&pic);
                                map.insert(p.id.clone(), pic);
                            } else {
                                // 无缩略图（老照片/HEIC 等解码失败）→ 格式文字占位卡
                                let ph = GtkBox::new(gtk::Orientation::Vertical, 0);
                                ph.add_css_class("thumb-ph");
                                ph.set_size_request(CELL_W, CELL_H);
                                let fmt = p.format.clone().unwrap_or_default().to_uppercase();
                                let ph_label = Label::new(Some(if fmt.is_empty() { "IMG" } else { fmt.as_str() }));
                                ph_label.set_halign(gtk::Align::Center);
                                ph_label.set_valign(gtk::Align::Center);
                                ph.append(&ph_label);
                                cell.append(&ph);
                            }
                            let name = p.object_key.rsplit('/').next().unwrap_or(&p.object_key).to_string();
                            let label = Label::new(Some(&name));
                            label.add_css_class("photo-name");
                            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                            label.set_max_width_chars(18);
                            cell.append(&label);
                            // 元信息行：分类色点 + 批注数（服务端聚合列）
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
                            attach_cell_menu(&cell, &st_loop, p.id.clone());
                            st_loop.grid.append(&cell);
                        }
                    }
                    if let Some(client) = st_loop.client.borrow().clone() {
                        let ids: Vec<String> = items.iter().filter(|p| p.thumb_key.is_some()).map(|p| p.id.clone()).collect();
                        spawn_thumb_loader(client, ids, gen, st_loop.gen.clone(), st_loop.tx.clone());
                    }
                }
                UiMsg::Thumb { id, bytes } => {
                    // 网格单元
                    if let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes.clone())) {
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
                    st_loop.ui.entry.set_text("");
                    st_loop.ui.hint.set_text(&tr("anno_saved"));
                    st_loop.reposition_boxes();
                    st_loop.refresh_anno_list();
                }
                UiMsg::AnnoDone(id) => {
                    st_loop.viewer.borrow_mut().annotations.retain(|x| x.id != id);
                    st_loop.ui.hint.set_text(&tr("anno_deleted"));
                    st_loop.reposition_boxes();
                    st_loop.refresh_anno_list();
                }
                UiMsg::AnnoFailed(e) => {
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
                match auth::login(&base, &user, &pass).await {
                    Ok(token) => {
                        config::set_setting("token", &token);
                        config::set_setting("server", &base);
                        let client = ApiClient::new(&base, &token);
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

    // ---------- 全选按钮（VC-7） ----------
    {
        let grid_sa = grid.clone();
        select_all_btn.connect_clicked(move |_| {
            grid_sa.select_all();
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

    // ---------- 视图三档循环（大220/中150/小100） ----------
    {
        let vw_cell = view_cell_w.clone();
        let vw_btn = view_btn.clone();
        let vw_client = st.client.clone();
        let vw_filter = st.filter.clone();
        let vw_tx = tx.clone();
        view_btn.connect_clicked(move |_| {
            let next = match vw_cell.get() { 220 => 150, 150 => 100, _ => 220 };
            vw_cell.set(next);
            let name = match next { 220 => tr("view_large"), 150 => tr("view_medium"), _ => tr("view_small") };
            vw_btn.set_label(&trf("view_label", &[&name]));
            if let Some(client) = vw_client.borrow().clone() {
                spawn_load_library(client, vw_filter.borrow().clone(), vw_tx.clone());
            }
        });
    }

    // ---------- 侧栏折叠 ----------
    {
        let sb_side = side.clone();
        let sb_btn = sidebar_btn.clone();
        sidebar_btn.connect_clicked(move |_| {
            let vis = !sb_side.is_visible();
            sb_side.set_visible(vis);
            config::set_setting("sidebar", if vis { "on" } else { "off" });
        });
    }

    // ---------- 一键导出（图片 + 批注 JSON） ----------
    {
        let ex_st = st.clone();
        let ex_tx = tx.clone();
        export_btn.connect_clicked(move |_| {
            let selected: Vec<String> = ex_st.grid.selected_children().iter().filter_map(|fc| {
                fc.child().and_then(|c| c.dynamic_cast::<gtk::FlowBoxChild>().ok())
            }).filter_map(|_| None).collect();
            // 直接用 photos 里选中的：FlowBoxChild 与 photo 顺序对应（replace 后按 items 顺序 append）
            let sel_idx: Vec<usize> = ex_st.grid.selected_children().iter().filter_map(|fc| Some(fc.index() as usize)).collect();
            let all = ex_st.photos.borrow().clone();
            let ids: Vec<String> = sel_idx.iter().filter_map(|i| all.get(*i).map(|p| p.id.clone())).collect();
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
                        for (i, id) in ids.iter().enumerate() {
                            if let (Ok(bytes), Ok(annos)) = (client.original_bytes(id).await, client.list_annotations(id).await) {
                                let base = id.clone();
                                let short: String = base.chars().take(8).collect();
                                let _ = std::fs::write(dir_path.join(format!("{}_{}.jpg", i + 1, short)), &bytes);
                                let _ = std::fs::write(dir_path.join(format!("{}_{}.annotations.json", i + 1, short)), serde_json::to_vec_pretty(&annos).unwrap_or_default());
                                okn += 1;
                            }
                        }
                        let _ = tx2.try_send(UiMsg::LibraryStatus(trf("export_done", &[&okn.to_string(), &dir_path.display().to_string()])));
                    });
                });
            });
        });
    }

    // ---------- 账号菜单（语言/皮肤/登出） ----------
    {
        let acc_pop = gtk::Popover::new();
        let acc_box = gtk::ListBox::new();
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
        acc_pop.set_parent(&account_btn);
        let acc_pop_click = acc_pop.clone();
        account_btn.connect_clicked(move |_| acc_pop_click.popup());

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

        let lo_client = st.client.clone();
        let lo_photos = st.photos.clone();
        let lo_pmap = st.picture_map.clone();
        let lo_grid = grid.clone();
        let lo_stack = stack.clone();
        let lo_status = top_status.clone();
        logout_btn.connect_activate(move |_| {
            *lo_client.borrow_mut() = None;
            lo_photos.borrow_mut().clear();
            lo_pmap.borrow_mut().clear();
            lo_grid.remove_all();
            lo_status.set_text("");
            lo_stack.set_visible_child_name("login");
        });
    }

    // ---------- 全屏（F 键 / 沉浸模式） ----------
    fn toggle_immersive(st: &AppState) {
        let imm = !st.viewer.borrow().immersive;
        st.viewer.borrow_mut().immersive = imm;
        st.ui.list.set_visible(!imm);
        st.ui.file_label.set_visible(!imm);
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
                                let _ = tx_w.try_send(UiMsg::LibraryStatus(format!(
                                    "{}派生图 {}",
                                    if reused { "复用" } else { "已生成" },
                                    photo.object_key
                                )));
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
        let in_viewer = st_key.stack.visible_child_name().as_deref() == Some("viewer");
        if !in_viewer {
            return glib::Propagation::Proceed;
        }
        match key {
            gdk::Key::Escape => {
                if st_key.viewer.borrow().immersive {
                    let imm = false;
                    st_key.viewer.borrow_mut().immersive = imm;
                    st_key.ui.list.set_visible(true);
                    st_key.ui.file_label.set_visible(true);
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
            gdk::Key::n | gdk::Key::N => {
                st_key.viewer.borrow_mut().pending_region = None; // 整图批注
                st_key.ui.entry.grab_focus();
                st_key.ui.hint.set_text(&tr("whole_anno_hint"));
                glib::Propagation::Stop
            }
            gdk::Key::_1 | gdk::Key::_2 | gdk::Key::_3 | gdk::Key::_4 | gdk::Key::_5
            | gdk::Key::_6 | gdk::Key::_7 | gdk::Key::_8 | gdk::Key::_9 => {
                // 输入框聚焦时不抢数字键
                let entry_focused = st_key.ui.entry.has_focus();
                if entry_focused {
                    return glib::Propagation::Proceed;
                }
                let digit = match key {
                    gdk::Key::_1 => '1', gdk::Key::_2 => '2', gdk::Key::_3 => '3',
                    gdk::Key::_4 => '4', gdk::Key::_5 => '5', gdk::Key::_6 => '6',
                    gdk::Key::_7 => '7', gdk::Key::_8 => '8', _ => '9',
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
                st_key.mark_keys(digit, add, ids);
                glib::Propagation::Stop
            }
            gdk::Key::a => {
                if state.contains(gdk::ModifierType::CONTROL_MASK) && !in_viewer {
                    st_key.grid.select_all();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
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
    list.add_css_class("hv-side-list");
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

/// 分类色点 markup；无色用空心点
fn dot_markup(color: &Option<String>) -> String {
    match color {
        Some(c) if c.len() == 7 && c.starts_with('#') => format!("<span foreground=\"{}\">●</span>", c),
        _ => "<span foreground=\"#94a3b8\">○</span>".to_string(),
    }
}

/// 网格卡元信息行：分类色点 + 批注数（服务端聚合列）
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
    let n = p.anno_count.unwrap_or(0);
    if n > 0 {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&trf("photo_anno_count", &[&n.to_string()]));
    }
    out
}

/// 网格卡右键菜单：打开 / 加入分类 / 移出分类（桌面图片管理器惯例）
fn attach_cell_menu(cell: &GtkBox, st: &AppState, pid: String) {
    let st_c = st.clone();
    let cell_c = cell.clone();
    let gesture = gtk::GestureClick::new();
    gesture.set_button(gdk::BUTTON_SECONDARY);
    gesture.connect_pressed(move |g, _n, x, y| {
        if g.current_button() != gdk::BUTTON_SECONDARY {
            return;
        }
        let Some(photo) = st_c.photos.borrow().iter().find(|p| p.id == pid).cloned() else { return };
        let mut items: Vec<CtxItem> = Vec::new();
        let st_o = st_c.clone();
        let pid_o = pid.clone();
        items.push(ctx(tr("open_photo"), move || {
            let idx = st_o.photos.borrow().iter().position(|p| p.id == pid_o);
            if let Some(i) = idx {
                st_o.open_viewer(i);
            }
        }));
        let cats = st_c.categories_state.borrow();
        if !cats.is_empty() {
            items.push(ctx_header(format!("<b>{}</b>", tr("add_to"))));
            for c in cats.iter() {
                let key = st_c.keymap.borrow().iter().find(|(_, v)| v.as_str() == c.id).map(|(k, _)| *k);
                let key_s = key.map(|k| format!(" [{}]", k)).unwrap_or_default();
                let label = format!("{} {}{}", dot_markup(&c.color), glib::markup_escape_text(&c.name), key_s);
                let st_m = st_c.clone();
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
                                match client.mark(&cid, &[pid_m]).await {
                                    Ok((added, _already, _)) => {
                                        let _ = tx.try_send(UiMsg::LibraryStatus(trf("mark_added", &[&cname, &added.to_string()])));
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
            let cats = st_c.categories_state.borrow();
            for name in &member_names {
                let Some(c) = cats.iter().find(|x| &x.name == name) else { continue };
                let label = format!("{} {}", dot_markup(&c.color), glib::markup_escape_text(&c.name));
                let st_u = st_c.clone();
                let cid = c.id.clone();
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
                                match client.unmark(&cid, &pid_u).await {
                                    Ok(()) => {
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
        show_ctx_menu(&cell_c, x, y, items);
    });
    cell.add_controller(gesture);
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
        .buttons(["取消", "删除"])
        .build();
    let st_c = st.clone();
    let cid = c.id.clone();
    ad.choose(Some(&win), gio::Cancellable::NONE, move |res| {
        if let Ok(1) = res {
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
        let region = (
            (x0 / disp_w).clamp(0.0, 1.0),
            (y0 / disp_h).clamp(0.0, 1.0),
            ((x1 - x0) / disp_w).clamp(0.01, 1.0),
            ((y1 - y0) / disp_h).clamp(0.01, 1.0),
        );
        st.viewer.borrow_mut().pending_region = Some(region);
        st.viewer.borrow_mut().editing = None;
        st.ui.hint.set_text(&format!(
            "区域批注 {:.0}%×{:.0}%：输入内容后 Enter 保存",
            region.2 * 100.0, region.3 * 100.0
        ));
    }
    st.ui.entry.grab_focus();
}
