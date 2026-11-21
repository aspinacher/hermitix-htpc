//! GTK4 桌面界面（VC-2/VC-5）：登录 → 分类/日期侧栏过滤 + 缩略图网格墙（懒加载+磁盘缓存）。
//!
//! 线程与内存模型（对齐 hermitix-media 实测模式）：
//! - 网络（reqwest/tokio）全部在工作线程执行，界面更新只经 async-channel 回主线程；
//! - 工作线程都是有限任务：登录、加载库、缩略图装载（按代数取消）；
//! - 主线程状态 Rc<RefCell<…>>，借用只在同步块内短暂持有；
//! - 缩略图装载带代数（generation）：切过滤/重载后旧装载线程自动退出，不堆积。

use crate::api_client::{ApiClient, Category, Photo};
use crate::auth;
use crate::cache;

use gtk4 as gtk;
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    Application, ApplicationWindow, Box as GtkBox, Button, Entry, FlowBox, Label, ListBox,
    ListBoxRow, ScrolledWindow, Stack,
};

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// 缩略图单元尺寸
const CELL_W: i32 = 150;
const CELL_H: i32 = 110;
/// 单次时间线批量
const PAGE_SIZE: u32 = 300;

/// 当前过滤条件（主线程状态）
#[derive(Default, Clone)]
struct Filter {
    category_id: Option<String>,
    uncategorized: bool,
    date: Option<String>,
}

/// 工作线程 → GTK 主线程的消息（全部为可 Send 的纯数据）
enum UiMsg {
    LoginStatus(String),
    LibraryStatus(String),
    LoggedIn { client: ApiClient },
    Library { dates: Vec<String>, categories: Vec<Category> },
    Photos { items: Vec<Photo>, replace: bool },
    Thumb { id: String, bytes: Vec<u8> },
}

pub fn run() {
    let app = Application::builder()
        .application_id("com.bb_docs.hermitix.vision.desktop")
        .build();
    app.connect_activate(build_ui);
    app.run();
}

/// 工作线程：拉取侧栏数据 + 当前过滤的时间线（有限任务，结束即退出）
fn spawn_load_library(
    client: ApiClient,
    filter: Filter,
    tx: async_channel::Sender<UiMsg>,
) {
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
                    PAGE_SIZE,
                )
                .await
                .unwrap_or_default();
            let _ = tx.try_send(UiMsg::Photos { items, replace: true });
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

fn build_ui(app: &Application) {
    // ---------- 深色主题（与 media 客户端一致的视觉语言） ----------
    let css = gtk::CssProvider::new();
    let css_data: &str = r#"
        window { background: #0b1220; }
        .login-card { background: #131d33; border-radius: 16px; padding: 32px; }
        .app-title { font-size: 26px; font-weight: 700; color: #7dd3fc; letter-spacing: 2px; }
        .app-sub { font-size: 13px; color: #64748b; margin-bottom: 18px; }
        .field-label { font-size: 13px; color: #94a3b8; margin-top: 10px; }
        .primary-btn { background: #0ea5e9; color: #ffffff; padding: 10px 18px; border-radius: 8px; font-weight: 600; }
        .status-label { font-size: 13px; color: #fbbf24; }
        .list-title { font-size: 13px; font-weight: 600; color: #94a3b8; margin: 6px 2px; }
        .photo-name { font-size: 11px; color: #cbd5e1; }
        .side-row { padding: 4px 8px; }
        .topbar { background: #131d33; padding: 8px 12px; }
    "#;
    css.load_from_string(css_data);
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
    let subtitle = Label::new(Some("图片浏览器 · 图片管理器"));
    subtitle.add_css_class("app-sub");

    let server_label = Label::with_mnemonic("服务端地址");
    server_label.add_css_class("field-label");
    server_label.set_xalign(0.0);
    let server_entry = Entry::new();
    server_entry.set_text("http://127.0.0.1:18080");

    let user_label = Label::with_mnemonic("用户名");
    user_label.add_css_class("field-label");
    user_label.set_xalign(0.0);
    let user_entry = Entry::new();
    user_entry.set_placeholder_text(Some("账号"));
    user_entry.set_text("musictest");

    let pass_label = Label::with_mnemonic("密码");
    pass_label.add_css_class("field-label");
    pass_label.set_xalign(0.0);
    let pass_entry = Entry::new();
    pass_entry.set_placeholder_text(Some("密码"));
    pass_entry.set_text("Music#2026pass");
    pass_entry.set_visibility(false);

    let login_btn = Button::with_label("登 录");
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

    // ---------- 图库页：顶栏 + 侧栏 + 网格 ----------
    let topbar = GtkBox::new(gtk::Orientation::Horizontal, 10);
    topbar.add_css_class("topbar");
    let top_title = Label::new(Some("HERMITIX VISION"));
    top_title.add_css_class("list-title");
    let top_status = Label::new(Some(""));
    top_status.set_hexpand(true);
    top_status.set_xalign(0.0);
    let refresh_btn = Button::with_label("刷新");
    topbar.append(&top_title);
    topbar.append(&top_status);
    topbar.append(&refresh_btn);

    let side = GtkBox::new(gtk::Orientation::Vertical, 6);
    side.set_width_request(230);
    side.set_margin_top(10);
    side.set_margin_start(10);

    let cats_title = Label::new(Some("分类（FR-4/6）"));
    cats_title.add_css_class("list-title");
    let cats_list = ListBox::new();
    let cats_scroll = ScrolledWindow::builder()
        .child(&cats_list)
        .vexpand(true)
        .height_request(230)
        .build();

    let dates_title = Label::new(Some("日期"));
    dates_title.add_css_class("list-title");
    let dates_list = ListBox::new();
    let dates_scroll = ScrolledWindow::builder().child(&dates_list).height_request(150).build();

    side.append(&cats_title);
    side.append(&cats_scroll);
    side.append(&dates_title);
    side.append(&dates_scroll);

    // 网格墙（FlowBox 多选——V-M4 一键标记复用）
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

    // ---------- Stack：登录 ↔ 图库 ----------
    let stack = Stack::new();
    stack.add_named(&login_card, Some("login"));
    stack.add_named(&library, Some("library"));

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Hermitix Vision")
        .default_width(1180)
        .default_height(760)
        .child(&stack)
        .build();
    window.present();

    // ---------- 主线程状态 ----------
    let filter: Rc<RefCell<Filter>> = Rc::new(RefCell::new(Filter::default()));
    let picture_map: Rc<RefCell<HashMap<String, gtk::Picture>>> = Rc::new(RefCell::new(HashMap::new()));
    let load_gen: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));
    let client_state: Rc<RefCell<Option<ApiClient>>> = Rc::new(RefCell::new(None));

    let (tx, rx) = async_channel::unbounded::<UiMsg>();
    let tx_loop = tx.clone();
    let login_status_loop = login_status.clone();
    let cats_list_loop = cats_list.clone();
    let dates_list_loop = dates_list.clone();

    // ---------- 消息循环 ----------
    let stack_tx = stack.clone();
    let grid_tx = grid.clone();
    let pmap_tx = picture_map.clone();
    let gen_tx = load_gen.clone();
    let client_tx = client_state.clone();
    let filter_tx = filter.clone();
    let top_status_tx = top_status.clone();
    glib::spawn_future_local(async move {
        while let Ok(msg) = rx.recv().await {
            match msg {
                UiMsg::LoginStatus(s) => login_status_loop.set_text(&s),
                UiMsg::LibraryStatus(s) => top_status_tx.set_text(&s),
                UiMsg::LoggedIn { client } => {
                    *client_tx.borrow_mut() = Some(client.clone());
                    stack_tx.set_visible_child_name("library");
                    let f = filter_tx.borrow().clone();
                    spawn_load_library(client, f, tx_loop.clone());
                }
                UiMsg::Library { dates, categories } => {
                    // 日期侧栏（点击=按日期过滤，再点取消）
                    for d in &dates {
                        let row = Label::new(Some(d));
                        row.set_xalign(0.0);
                        row.set_margin_start(6);
                        row.add_css_class("side-row");
                        let lb = ListBoxRow::new();
                        lb.set_child(Some(&row));
                        let click_tx = tx_loop.clone();
                        let click_f = filter_tx.clone();
                        let day = d.clone();
                        lb.connect_activate(move |_| {
                            let mut cur = click_f.borrow_mut();
                            cur.date = if cur.date.as_deref() == Some(day.as_str()) {
                                None
                            } else {
                                Some(day.clone())
                            };
                            drop(cur);
                            let _ = click_tx.try_send(UiMsg::LibraryStatus("按日期过滤…".into()));
                            // 触发重载：向自己发一个带 client 的消息不可行——用 client_state 由 loop 发起
                        });
                        dates_list_loop.append(&lb);
                    }
                    // 分类侧栏（全部/未分类/各分类，含计数）
                    cats_list_loop.remove_all();
                    // 全部
                    {
                        let row = Label::new(Some("● 全部"));
                        row.set_xalign(0.0);
                        row.set_margin_start(6);
                        row.add_css_class("side-row");
                        let lb = ListBoxRow::new();
                        lb.set_child(Some(&row));
                        let click_tx = tx_loop.clone();
                        let click_f = filter_tx.clone();
                        lb.connect_activate(move |_| {
                            *click_f.borrow_mut() = Filter::default();
                            let _ = click_tx.try_send(UiMsg::LibraryStatus("显示全部…".into()));
                        });
                        cats_list_loop.append(&lb);
                    }
                    // 未分类
                    {
                        let row = Label::new(Some("● 未分类"));
                        row.set_xalign(0.0);
                        row.set_margin_start(6);
                        row.add_css_class("side-row");
                        let lb = ListBoxRow::new();
                        lb.set_child(Some(&row));
                        let click_tx = tx_loop.clone();
                        let click_f = filter_tx.clone();
                        lb.connect_activate(move |_| {
                            let mut cur = click_f.borrow_mut();
                            cur.uncategorized = !cur.uncategorized;
                            cur.category_id = None;
                            drop(cur);
                            let _ = click_tx.try_send(UiMsg::LibraryStatus("未分类过滤…".into()));
                        });
                        cats_list_loop.append(&lb);
                    }
                    for c in &categories {
                        let name = format!("● {}  ({})", c.name, c.photo_count);
                        let row = Label::new(Some(&name));
                        row.set_xalign(0.0);
                        row.set_margin_start(6);
                        row.add_css_class("side-row");
                        let lb = ListBoxRow::new();
                        lb.set_child(Some(&row));
                        let click_tx = tx_loop.clone();
                        let click_f = filter_tx.clone();
                        let cid = c.id.clone();
                        lb.connect_activate(move |_| {
                            let mut cur = click_f.borrow_mut();
                            cur.uncategorized = false;
                            cur.date = None;
                            cur.category_id =
                                if cur.category_id.as_deref() == Some(cid.as_str()) { None } else { Some(cid.clone()) };
                            drop(cur);
                            let _ = click_tx.try_send(UiMsg::LibraryStatus("切换分类过滤…".into()));
                        });
                        cats_list_loop.append(&lb);
                    }
                }
                UiMsg::Photos { items, replace } => {
                    if replace {
                        grid_tx.remove_all();
                        pmap_tx.borrow_mut().clear();
                        load_gen.fetch_add(1, Ordering::SeqCst);
                    }
                    let gen = load_gen.load(Ordering::SeqCst);
                    for p in &items {
                        let pic = gtk::Picture::new();
                        pic.set_size_request(CELL_W, CELL_H);
                        let name = p
                            .object_key
                            .rsplit('/')
                            .next()
                            .unwrap_or(&p.object_key)
                            .to_string();
                        let label = Label::new(Some(&name));
                        label.add_css_class("photo-name");
                        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                        label.set_max_width_chars(18);
                        let cell = GtkBox::new(gtk::Orientation::Vertical, 2);
                        cell.append(&pic);
                        cell.append(&label);
                        grid_tx.append(&cell);
                        pmap_tx.borrow_mut().insert(p.id.clone(), pic);
                    }
                    if let Some(client) = client_tx.borrow().clone() {
                        let ids: Vec<String> = items.iter().map(|p| p.id.clone()).collect();
                        spawn_thumb_loader(client, ids, gen, gen_tx.clone(), tx_loop.clone());
                    }
                }
                UiMsg::Thumb { id, bytes } => {
                    if let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(bytes)) {
                        if let Some(pic) = picture_map.borrow().get(&id) {
                            pic.set_paintable(Some(&texture));
                        }
                    }
                }
            }
        }
    });

    // ---------- 侧栏点击后的重载驱动：轮询 filter 变化代价高——改为在点击里直接发起 ----------
    // （本骨架用「点击即发 UiMsg::LibraryStatus + 独立加载」的两段式会导致时序问题；
    //   简化：点击处理里直接 spawn_load_library——需要 client，见下方三个 install 函数）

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
            let _ = tx_login.try_send(UiMsg::LoginStatus("地址/账号/密码均不能为空".into()));
            return;
        }
        let tx_w = tx_login.clone();
        login_status.set_text("登录中…");
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(async move {
                match auth::login(&base, &user, &pass).await {
                    Ok(token) => {
                        let client = ApiClient::new(&base, &token);
                        let _ = tx_w.try_send(UiMsg::LoggedIn { client });
                    }
                    Err(e) => {
                        let _ = tx_w.try_send(UiMsg::LoginStatus(format!("登录失败：{}", e)));
                    }
                }
            });
        });
    });

    // ---------- 刷新按钮 ----------
    let refresh_client = client_state.clone();
    let refresh_filter = filter.clone();
    let refresh_tx = tx.clone();
    refresh_btn.connect_clicked(move |_| {
        if let Some(client) = refresh_client.borrow().clone() {
            let f = refresh_filter.borrow().clone();
            spawn_load_library(client, f, refresh_tx.clone());
        }
    });

    // 注：分类/日期行点击的重载在 install_click_reload 中接线（避免上面闭包重复借 client_state）
    install_click_reload(&cats_list, client_state.clone(), filter.clone(), tx.clone(), true);
    install_click_reload(&dates_list, client_state.clone(), filter.clone(), tx.clone(), false);
}

/// 在 ListBox 行激活后追加一次库重载（先触发已注册的过滤变更，再拉新数据）。
/// GTK 信号按注册顺序触发：行内 connect_activate 先改 filter，这里随后重载。
fn install_click_reload(
    list: &ListBox,
    client_state: Rc<RefCell<Option<ApiClient>>>,
    filter: Rc<RefCell<Filter>>,
    tx: async_channel::Sender<UiMsg>,
    _is_category: bool,
) {
    list.connect_row_activated(move |_, _| {
        if let Some(client) = client_state.borrow().clone() {
            let f = filter.borrow().clone();
            spawn_load_library(client, f, tx.clone());
        }
    });
}
