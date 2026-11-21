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
    keymap_list: ListBox,
    cat_entry: Entry,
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
                    if has_region { region_of(&v.annotations, &anno_id) } else { None }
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

    /// 键位 → 分类名（显示用）
    fn keymap_label(&self, key: char) -> String {
        let map = self.keymap.borrow();
        match map.get(&key) {
            Some(cid) => {
                let cats = self.categories_state.borrow();
                let name = cats
                    .iter()
                    .find(|c| c.id == *cid)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| "?".into());
                format!("{} → {}", key, name)
            }
            None => format!("{} → (空)", key),
        }
    }

    /// 重建键位侧栏行（点击=循环切换绑定：分类1→分类2→…→空→分类1）
    fn render_keymap(&self) {
        self.keymap_list.remove_all();
        let keys: Vec<char> = "123456789".chars().collect();
        for key in keys {
            let label_txt = self.keymap_label(key);
            let row = Label::new(Some(&label_txt));
            row.set_xalign(0.0);
            row.set_margin_start(6);
            row.add_css_class("side-row");
            let lb = ListBoxRow::new();
            lb.set_child(Some(&row));
            let st = self.clone();
            lb.connect_activate(move |_| {
                let cats = st.categories_state.borrow().clone();
                let mut map = st.keymap.borrow_mut();
                let current = map.get(&key).cloned();
                let next = match &current {
                    None => cats.first().map(|c| c.id.clone()),
                    Some(cur) => {
                        let idx = cats.iter().position(|c| c.id == *cur);
                        match idx {
                            Some(i) if i + 1 < cats.len() => Some(cats[i + 1].id.clone()),
                            _ => None,
                        }
                    }
                };
                match next {
                    Some(id) => {
                        map.insert(key, id);
                    }
                    None => {
                        map.remove(&key);
                    }
                }
                config::save_keymap(&map);
                drop(map);
                st.render_keymap();
            });
            self.keymap_list.append(&lb);
        }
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

fn region_of(annos: &[Annotation], id: &str) -> Option<(f64, f64, f64, f64)> {
    annos.iter().find(|a| a.id == id).and_then(|a| {
        if a.has_region() {
            Some((a.region_x.unwrap(), a.region_y.unwrap(), a.region_w.unwrap(), a.region_h.unwrap()))
        } else {
            None
        }
    })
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

    let km_title = Label::new(Some("键位 1-9（VC-8，点击行循环绑定）"));
    km_title.add_css_class("list-title");
    km_title.set_wrap(true);
    let keymap_list = ListBox::new();
    keymap_list.add_css_class("hv-side-list");
    let km_scroll = ScrolledWindow::builder().child(&keymap_list).height_request(120).build();
    side.append(&km_title);
    side.append(&km_scroll);

    let cat_entry = Entry::new();
    cat_entry.set_placeholder_text(Some("新分类名（FR-4）"));
    let cat_add_btn = Button::with_label("+ 建分类");
    let cat_add_row = GtkBox::new(gtk::Orientation::Horizontal, 4);
    cat_add_row.append(&cat_entry);
    cat_add_row.append(&cat_add_btn);
    side.append(&cat_add_row);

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
        keymap_list: keymap_list.clone(),
        cat_entry: cat_entry.clone(),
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
                    st_loop.render_keymap();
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
                        let name = format!("{}  ({})", c.name, c.photo_count);
                        let row = Label::new(Some(&name));
                        row.set_xalign(0.0);
                        row.set_margin_start(6);
                        row.add_css_class("side-row");
                        let lb = ListBoxRow::new();
                        lb.set_child(Some(&row));
                        let click_f = st_loop.filter.clone();
                        let cid = c.id.clone();
                        lb.connect_activate(move |_| {
                            let mut cur = click_f.borrow_mut();
                            cur.uncategorized = false;
                            cur.date = None;
                            cur.category_id =
                                if cur.category_id.as_deref() == Some(cid.as_str()) { None } else { Some(cid.clone()) };
                        });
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
                            let pic = gtk::Picture::new();
                            pic.set_size_request(CELL_W, CELL_H);
                            let name = p.object_key.rsplit('/').next().unwrap_or(&p.object_key).to_string();
                            let label = Label::new(Some(&name));
                            label.add_css_class("photo-name");
                            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                            label.set_max_width_chars(18);
                            let cell = GtkBox::new(gtk::Orientation::Vertical, 2);
                            cell.append(&pic);
                            cell.append(&label);
                            st_loop.grid.append(&cell);
                            map.insert(p.id.clone(), pic);
                        }
                    }
                    if let Some(client) = st_loop.client.borrow().clone() {
                        let ids: Vec<String> = items.iter().map(|p| p.id.clone()).collect();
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

    // ---------- 新建分类（FR-4） ----------
    {
        let st_ca = st.clone();
        cat_add_btn.connect_clicked(move |_| {
            let name = st_ca.cat_entry.text().trim().to_string();
            if name.is_empty() {
                st_ca.ui.hint.set_text(&tr("category_name_empty"));
                return;
            }
            let Some(client) = st_ca.client.borrow().clone() else { return };
            let filter = st_ca.filter.borrow().clone();
            let tx = st_ca.tx.clone();
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("tokio runtime");
                rt.block_on(async move {
                    match client.create_category(&name, None).await {
                        Ok(_) => {
                            spawn_load_library(client, filter, tx);
                        }
                        Err(e) => {
                            let _ = tx.try_send(UiMsg::LibraryStatus(format!("{}: {}", tr("create_failed"), e)));
                        }
                    }
                });
            });
            st_ca.cat_entry.set_text("");
        });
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
                let entry_focused = st_key.ui.entry.has_focus() || st_key.cat_entry.has_focus();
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
