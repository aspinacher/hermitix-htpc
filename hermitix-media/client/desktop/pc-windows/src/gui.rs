//! GTK4 桌面界面：连接服务端 → 扫码一键登录（二维码）→ 媒体列表（分类筛选）→ mpv 播放 / 转码。
//!
//! 线程与内存模型：
//! - 网络（reqwest/tokio）全部在工作线程执行，界面更新只经 `async-channel` 回主线程，
//!   工作线程不触碰任何 GTK 控件；
//! - 每个工作线程都是有限任务：登录、播放地址取回、刷新列表为单次请求；
//!   转码轮询上限 [`POLL_LIMIT`] 次，结束后线程必然退出，不堆积；
//! - 刷新与转码用 `Arc<AtomicBool>` 防重入，连点不会叠加线程；
//! - 主线程状态用 `Rc<RefCell<…>>`，借用只在同步块内短暂持有，
//!   不跨 await、不跨线程；窗口销毁时控件与闭包一起释放，消息循环随之结束。

use crate::api_client::ApiClient;
use crate::auth;
use crate::cache;
use crate::discovery;
use crate::library::{self, Category, MediaItem};
use crate::qr;
use crate::transcode;
use crate::ui::library_page::LibraryPage;
use crate::ui::player_page::PlayerPage;

use gtk4 as gtk;
use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    Application, ApplicationWindow, Box as GtkBox, Button, Entry, Label, ListBox, ListBoxRow,
    Picture, ScrolledWindow, Stack,
};

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// 转码进度轮询上限（2s 间隔，约 5 分钟），保证轮询线程必然退出
const POLL_LIMIT: usize = 150;
/// 二维码像素边长（静区 4 模块 × 8 像素缩放，图像小而清晰）
const QR_SCALE: usize = 8;
const QR_MARGIN: usize = 4;

/// 工作线程 → GTK 主线程的消息（全部为可 Send 的纯数据）
enum UiMsg {
    /// 状态栏文本
    Status(String),
    /// 流程失败
    Failed(String),
    /// 登录成功的 access_token
    Token(String),
    /// 账密登录失败（登录页提示）
    LoginFailed(String),
    /// 配对二维码（RGBA 像素，正方形边长 size）
    PairQr { rgba: Vec<u8>, size: i32 },
    /// 扫码提示文本（显示在二维码上方）
    PairHint(String),
    /// 分类列表（含首项"全部分类"对应的 None）
    Categories(Vec<Category>),
    /// 媒体列表
    Media(Vec<MediaItem>),
    /// 待播放的地址
    /// 待播放的地址（转码代理流时附 Authorization 头）
    PlayUrl(String, Option<String>, Option<f64>, String),
    ResumeReady(Option<String>),
    /// 主线程刷新列表（工作线程完成写操作后触发，经通道回主线程）
    Refresh,
    /// token 过期/失效（401）——清凭据回登录页
    SessionExpired,
}

pub enum ExternalMsg {
    /// 唤起既有窗口（第二实例经 TCP 发来）
    Present,
}

pub fn run(external: async_channel::Receiver<ExternalMsg>) {
    let app = Application::builder()
        .application_id("com.bb_docs.hermitix.media.desktop")
        .build();
    app.connect_activate(move |app| build_ui(app, external.clone()));
    app.run();
}

fn build_ui(app: &Application, external: async_channel::Receiver<ExternalMsg>) {
    // ---------- 控件 ----------

    // U1/U2：i18n 初始化（偏好 lang）+ 皮肤应用（偏好 theme）
    crate::i18n::init_table();
    if let Some(l) = cache::get_pref("lang") {
        crate::i18n::set_lang(crate::i18n::Lang::from_str(&l));
    }
    let cur_theme = crate::theme::Theme::from_str(
        &cache::get_pref("theme").unwrap_or_else(|| "dark".to_string()));
    crate::theme::apply_theme(cur_theme);
    // U1 动态文案：语言切换时重应用的控件文本（retext 注册表，仅主线程）
    let retext: Rc<RefCell<Vec<Box<dyn Fn()>>>> = Rc::new(RefCell::new(Vec::new()));
    // 当前皮肤快照（语言切换重译皮肤名；皮肤切换时同步更新）
    let cur_theme_cell = Rc::new(Cell::new(cur_theme));


    // ---------- EN 登录页（账密为主，扫码为次） ----------
    let login_card = GtkBox::new(gtk::Orientation::Vertical, 4);
    login_card.add_css_class("login-card");
    login_card.set_hexpand(true);
    login_card.set_halign(gtk::Align::Fill);

    let form_title = Label::new(Some(&crate::i18n::tr("form_title")));
    form_title.add_css_class("form-title");
    form_title.set_xalign(0.0);
    let server_label = Label::with_mnemonic(&crate::i18n::tr("server_addr"));
    server_label.add_css_class("field-label");
    server_label.set_xalign(0.0);
    let user_label = Label::with_mnemonic(&crate::i18n::tr("username"));
    user_label.add_css_class("field-label");
    user_label.set_xalign(0.0);
    let pass_label = Label::with_mnemonic(&crate::i18n::tr("password"));
    pass_label.add_css_class("field-label");
    pass_label.set_xalign(0.0);

    let login_btn = Button::with_label(&crate::i18n::tr("login_btn"));
    login_btn.add_css_class("primary-btn");
    let pair_btn = Button::with_label(&crate::i18n::tr("pair_link"));
    pair_btn.add_css_class("hint-label");
    pair_btn.set_has_frame(false);
    { let w = form_title.clone(); retext.borrow_mut().push(Box::new(move || w.set_text(&crate::i18n::tr("form_title")))); }
    { let w = server_label.clone(); retext.borrow_mut().push(Box::new(move || w.set_label(&crate::i18n::tr("server_addr")))); }
    { let w = user_label.clone(); retext.borrow_mut().push(Box::new(move || w.set_label(&crate::i18n::tr("username")))); }
    { let w = pass_label.clone(); retext.borrow_mut().push(Box::new(move || w.set_label(&crate::i18n::tr("password")))); }
    { let w = login_btn.clone(); retext.borrow_mut().push(Box::new(move || w.set_label(&crate::i18n::tr("login_btn")))); }
    { let w = pair_btn.clone(); retext.borrow_mut().push(Box::new(move || w.set_label(&crate::i18n::tr("pair_link")))); }
    let login_status = Label::new(Some(""));
    login_status.add_css_class("status-label");
    login_status.set_wrap(true);

    // EN：三个输入框先声明，再按「标签→输入框」成对布局
    let server_entry = Entry::new();
    server_entry.set_hexpand(true);
    server_entry.set_placeholder_text(Some("http://127.0.0.1:18080"));
    if let Some(saved) = cache::last_server() {
        server_entry.set_text(&saved);
    } else {
        server_entry.set_text("http://127.0.0.1:18080");
    }
    let user_entry = Entry::new();
    user_entry.set_hexpand(true);
    user_entry.set_text("musictest");
    let pass_entry = Entry::new();
    pass_entry.set_hexpand(true);
    pass_entry.set_visibility(false);
    pass_entry.set_text("Music#2026pass");

    login_card.append(&form_title);
    let discover_btn = gtk::Button::with_label(&crate::i18n::tr("discover_btn"));
    discover_btn.set_tooltip_text(Some(&crate::i18n::tr("tip_discover")));
    { let w = discover_btn.clone(); retext.borrow_mut().push(Box::new(move || w.set_label(&crate::i18n::tr("discover_btn")))); }
    let server_row = GtkBox::new(gtk::Orientation::Horizontal, 6);
    server_row.append(&server_entry);
    server_row.append(&discover_btn);
    login_card.append(&server_label);
    login_card.append(&server_row);
    login_card.append(&user_label);
    login_card.append(&user_entry);
    login_card.append(&pass_label);
    login_card.append(&pass_entry);
    login_card.append(&login_btn);
    login_card.append(&pair_btn);
    login_card.append(&login_status);

    // ---------- 自动发现（mDNS，服务类型与 discovery 插件一致） ----------
    {
        let entry_d = server_entry.clone();
        let status_d = login_status.clone();
        let discovering_d = Rc::new(Cell::new(false));
        let btn_click = discover_btn.clone();
        let btn_off = discover_btn.clone();
        let btn_inner = discover_btn.clone();
        btn_click.connect_clicked(move |_| {
            if discovering_d.get() {
                return;
            }
            discovering_d.set(true);
            btn_off.set_sensitive(false);
            let (stop_tx, rx) = discovery::start_discovery();
            status_d.set_text(&crate::i18n::tr("discovering"));
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            // 内层闭包用独立克隆（外层 connect_clicked 是 Fn，不可 move 捕获变量）
            let entry_t = entry_d.clone();
            let status_t = status_d.clone();
            let btn_t = btn_inner.clone();
            let discovering_t = discovering_d.clone();
            let stop2 = std::cell::RefCell::new(Some(stop_tx));
            glib::timeout_add_local(std::time::Duration::from_millis(400), move || {
                match rx.try_recv() {
                    Ok(info) => {
                        let addr = format!("http://{}:{}", info.addr, info.port);
                        entry_t.set_text(&addr);
                        status_t.set_text(&crate::i18n::trf("discovered_fmt", &[&addr]));
                        if let Some(s) = stop2.borrow_mut().take() {
                            let _ = s.send(());
                        }
                        discovering_t.set(false);
                        btn_t.set_sensitive(true);
                        glib::ControlFlow::Break
                    }
                    _ if std::time::Instant::now() >= deadline => {
                        status_t.set_text(&crate::i18n::tr("discover_none"));
                        if let Some(s) = stop2.borrow_mut().take() {
                            let _ = s.send(());
                        }
                        discovering_t.set(false);
                        btn_t.set_sensitive(true);
                        glib::ControlFlow::Break
                    }
                    _ => glib::ControlFlow::Continue,
                }
            });
        });
    }
    let stack = Stack::new();
    stack.set_vhomogeneous(true);
    stack.set_hhomogeneous(true);

    let connect_btn = Button::with_label(&crate::i18n::tr("pair_backup_btn"));
    let refresh_btn = Button::with_label(&crate::i18n::tr("refresh_btn"));
    refresh_btn.set_sensitive(false);
    refresh_btn.set_tooltip_text(Some(&crate::i18n::tr("tip_refresh")));

    let status = Label::new(Some(&crate::i18n::tr("not_connected")));
    status.set_xalign(0.0);
    status.set_wrap(true);
    status.set_selectable(true);

    let pair_hint = Label::new(Some(&crate::i18n::tr("qr_placeholder")));
    pair_hint.set_height_request(48);
    pair_hint.set_xalign(0.0);
    pair_hint.set_wrap(true);

    let qr_pic = Picture::new();
    qr_pic.set_size_request(240, 240);
    qr_pic.set_halign(gtk::Align::Start);

    let page = LibraryPage::new();

    // 侧边分类树：首项"全部分类"，父分类在前、子分类缩进（见 library::flatten_categories）
    let category_list = ListBox::new();
    category_list.set_selection_mode(gtk::SelectionMode::Single);
    let sidebar = ScrolledWindow::builder()
        .vexpand(true)
        .child(&category_list)
        .build();
    sidebar.set_size_request(210, -1);
    sidebar.set_sensitive(false);

    // 分类树右键菜单交互（用户指定）：右键分类行 → 新建子分类/删除分类；右键空白/「全部分类」→ 新建分类。
    // 此处只准备名称输入弹层（父级由右键行直接决定，不再需要父级下拉）；菜单动作见下方"分类树右键菜单"块。
    let add_cat_pop = gtk::Popover::new();
    let cat_box = GtkBox::new(gtk::Orientation::Vertical, 6);
    cat_box.set_margin_top(10);
    cat_box.set_margin_bottom(10);
    cat_box.set_margin_start(12);
    cat_box.set_margin_end(12);
    let cat_name = gtk::Entry::new();
    cat_name.set_placeholder_text(Some(&crate::i18n::tr("cat_name_ph")));
    cat_name.set_width_chars(18);
    cat_box.append(&cat_name);
    let cat_submit = Button::with_label(&crate::i18n::tr("cat_submit"));
    cat_submit.add_css_class("primary-btn");
    cat_box.append(&cat_submit);
    let cat_hint = Label::new(Some(""));
    cat_hint.add_css_class("hint-label");
    cat_hint.set_wrap(true);
    cat_box.append(&cat_hint);
    add_cat_pop.set_child(Some(&cat_box));
    add_cat_pop.set_parent(&category_list); // 弹层锚定分类树，坐标与右键手势一致
    {
        let submit = cat_submit.clone();
        cat_name.connect_activate(move |_| submit.emit_clicked()); // 回车直接提交
    }
    // 右键菜单本体（菜单项在手势闭包中按点击位置动态装配）
    let ctx_menu = gtk::PopoverMenu::from_model(None::<&gio::Menu>);
    ctx_menu.set_parent(&category_list);

    let hint = Label::new(Some(&crate::i18n::tr("hint_main")));
    hint.set_xalign(0.0);
    hint.set_wrap(true);

    let play_btn = Button::with_label(&crate::i18n::tr("play_btn"));
    play_btn.set_sensitive(false);
    play_btn.set_tooltip_text(Some(&crate::i18n::tr("tip_play")));
    let transcode_btn = Button::with_label(&crate::i18n::tr("transcode_btn"));
    transcode_btn.set_tooltip_text(Some(&crate::i18n::tr("tip_transcode")));
    let resume_btn = Button::with_label(&crate::i18n::tr("resume_base"));
    resume_btn.set_sensitive(false);
    let del_btn = Button::with_label(&crate::i18n::tr("del_sel_btn"));
    del_btn.set_sensitive(false);
    del_btn.add_css_class("destructive-action");
    del_btn.set_tooltip_text(Some(&crate::i18n::tr("tip_del")));
    let upload_btn = Button::with_label(&crate::i18n::tr("upload_btn"));
    upload_btn.set_tooltip_text(Some(&crate::i18n::tr("tip_upload")));
    { let w = connect_btn.clone(); retext.borrow_mut().push(Box::new(move || w.set_label(&crate::i18n::tr("pair_backup_btn")))); }
    { let w = refresh_btn.clone(); retext.borrow_mut().push(Box::new(move || { w.set_label(&crate::i18n::tr("refresh_btn")); w.set_tooltip_text(Some(&crate::i18n::tr("tip_refresh"))); })); }
    { let w = play_btn.clone(); retext.borrow_mut().push(Box::new(move || { w.set_label(&crate::i18n::tr("play_btn")); w.set_tooltip_text(Some(&crate::i18n::tr("tip_play"))); })); }
    { let w = transcode_btn.clone(); retext.borrow_mut().push(Box::new(move || { w.set_label(&crate::i18n::tr("transcode_btn")); w.set_tooltip_text(Some(&crate::i18n::tr("tip_transcode"))); })); }
    { let w = del_btn.clone(); retext.borrow_mut().push(Box::new(move || { w.set_label(&crate::i18n::tr("del_sel_btn")); w.set_tooltip_text(Some(&crate::i18n::tr("tip_del"))); })); }
    { let w = upload_btn.clone(); retext.borrow_mut().push(Box::new(move || { w.set_label(&crate::i18n::tr("upload_btn")); w.set_tooltip_text(Some(&crate::i18n::tr("tip_upload"))); })); }
    { let w = hint.clone(); retext.borrow_mut().push(Box::new(move || w.set_text(&crate::i18n::tr("hint_main")))); }
    let scan_btn = Button::with_label(&crate::i18n::tr("scan_btn"));
    scan_btn.set_tooltip_text(Some(&crate::i18n::tr("tip_scan")));
    { let w = scan_btn.clone(); retext.borrow_mut().push(Box::new(move || { w.set_label(&crate::i18n::tr("scan_btn")); w.set_tooltip_text(Some(&crate::i18n::tr("tip_scan"))); })); }



    // 左侧分类树 + 右侧媒体列表（刷新按钮与播放/转码放同一行）
    let content = GtkBox::new(gtk::Orientation::Horizontal, 10);
    content.append(&sidebar);
    content.append(page.widget());

    let actions = GtkBox::new(gtk::Orientation::Horizontal, 6);
    // U6 搜索框：输入即过滤（titleRaw 包含匹配，客户端过滤）
    let search_entry = gtk::Entry::new();
    search_entry.set_placeholder_text(Some(&crate::i18n::tr("search_hint")));
    search_entry.set_hexpand(true);
    search_entry.set_size_request(200, -1);
    actions.append(&resume_btn);
    actions.append(&del_btn);
    actions.append(&upload_btn);
    actions.append(&scan_btn);
    actions.append(&refresh_btn);
    actions.append(&play_btn);
    actions.append(&transcode_btn);

    // U3 账号菜单（语言/皮肤/登出）：PopoverMenu 轻量实现
    let account_btn = gtk::MenuButton::new();
    account_btn.set_label(&format!("{} ▾", crate::i18n::tr("account")));
    account_btn.set_always_show_arrow(true);
    let account_pop = gtk::Popover::new();
    let pop_box = GtkBox::new(gtk::Orientation::Vertical, 2);
    pop_box.set_margin_top(6);
    pop_box.set_margin_bottom(6);
    pop_box.set_margin_start(4);
    pop_box.set_margin_end(4);
    let lang_row = gtk::ListBox::new();
    lang_row.add_css_class("hv-menu");
    let lang_row_item = gtk::ListBoxRow::new();
    let lang_label = gtk::Label::new(Some(&format!(
        "{}: {}",
        crate::i18n::tr("lang_menu"),
        crate::i18n::current().label()
    )));
    lang_label.set_xalign(0.0);
    lang_label.set_margin_start(10);
    lang_label.set_margin_end(10);
    lang_label.set_margin_top(4);
    lang_label.set_margin_bottom(4);
    lang_row_item.set_child(Some(&lang_label));
    lang_row.append(&lang_row_item);
    let theme_row = gtk::ListBox::new();
    theme_row.add_css_class("hv-menu");
    let theme_row_item = gtk::ListBoxRow::new();
    let theme_label = gtk::Label::new(Some(&format!(
        "{}: {}",
        crate::i18n::tr("theme_menu"),
        cur_theme.label()
    )));
    theme_label.set_xalign(0.0);
    theme_label.set_margin_start(10);
    theme_label.set_margin_end(10);
    theme_label.set_margin_top(4);
    theme_label.set_margin_bottom(4);
    theme_row_item.set_child(Some(&theme_label));
    theme_row.append(&theme_row_item);
    let logout_btn = gtk::Button::with_label(&crate::i18n::tr("logout"));
    { let w = search_entry.clone(); retext.borrow_mut().push(Box::new(move || w.set_placeholder_text(Some(&crate::i18n::tr("search_hint"))))); }
    { let w = account_btn.clone(); retext.borrow_mut().push(Box::new(move || w.set_label(&format!("{} ▾", crate::i18n::tr("account"))))); }
    { let w = lang_label.clone(); retext.borrow_mut().push(Box::new(move || w.set_text(&format!("{}: {}", crate::i18n::tr("lang_menu"), crate::i18n::current().label())))); }
    { let cell = cur_theme_cell.clone(); let w = theme_label.clone(); retext.borrow_mut().push(Box::new(move || w.set_text(&format!("{}: {}", crate::i18n::tr("theme_menu"), cell.get().label())))); }
    logout_btn.set_has_frame(false);
    logout_btn.set_margin_start(6);
    logout_btn.set_margin_end(6);
    logout_btn.set_margin_top(2);
    logout_btn.set_margin_bottom(2);
    pop_box.append(&lang_row);
    pop_box.append(&theme_row);
    pop_box.append(&logout_btn);
    account_pop.set_child(Some(&pop_box));
    account_btn.set_popover(Some(&account_pop));
    // 主界面（登录成功后显示；EN 重构：从 root 更名并移出登录控件）
    let root = GtkBox::new(gtk::Orientation::Vertical, 8);
    root.set_margin_top(10);
    root.set_margin_bottom(10);
    root.set_margin_start(10);
    root.set_margin_end(10);
    root.append(&status);
    root.append(&content);

    // 登录页容器：卡片垂直居中
    // EN 重设计：全窗口左右分栏（左品牌区 55% + 右表单区 45%），替代居中小卡片
    let login_wrap = GtkBox::new(gtk::Orientation::Horizontal, 0);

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
    brand.set_valign(gtk::Align::Fill);
    let brand_title = Label::new(Some("HERMITIX\nMEDIA"));
    brand_title.add_css_class("brand-title");
    brand_title.set_xalign(0.0);
    brand_title.set_justify(gtk::Justification::Left);
    let brand_tag = Label::new(Some(&crate::i18n::tr("app_tagline")));
    brand_tag.add_css_class("brand-tag");
    brand_tag.set_xalign(0.0);
    let feat1 = Label::new(Some(&format!("✓  {}", crate::i18n::tr("feat_domains"))));
    feat1.add_css_class("brand-feat");
    feat1.set_xalign(0.0);
    let feat2 = Label::new(Some(&format!("✓  {}", crate::i18n::tr("feat_lan"))));
    feat2.add_css_class("brand-feat");
    feat2.set_xalign(0.0);
    let feat3 = Label::new(Some(&format!("✓  {}", crate::i18n::tr("feat_chain"))));
    feat3.add_css_class("brand-feat");
    feat3.set_xalign(0.0);
    { let w = brand_tag.clone(); retext.borrow_mut().push(Box::new(move || w.set_text(&crate::i18n::tr("app_tagline")))); }
    { let w = feat1.clone(); retext.borrow_mut().push(Box::new(move || w.set_text(&format!("✓  {}", crate::i18n::tr("feat_domains"))))); }
    { let w = feat2.clone(); retext.borrow_mut().push(Box::new(move || w.set_text(&format!("✓  {}", crate::i18n::tr("feat_lan"))))); }
    { let w = feat3.clone(); retext.borrow_mut().push(Box::new(move || w.set_text(&format!("✓  {}", crate::i18n::tr("feat_chain"))))); }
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
    form_pane.append(&login_card);

    login_wrap.append(&brand);
    login_wrap.append(&form_pane);

    let stack = stack;
    stack.add_named(&login_wrap, Some("login"));
    stack.add_named(&root, Some("main"));
    stack.set_visible_child_name("login");

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Hermitix Media")
        .default_width(1080)
        .default_height(760)
        .child(&stack)
        .build();

    // B-UI：菜单与标题栏合并（HeaderBar）——搜索/账号菜单入标题栏
    let header = gtk::HeaderBar::new();
    header.set_show_title_buttons(true);
    window.set_titlebar(Some(&header));
    header.pack_start(&search_entry);
    header.pack_end(&account_btn);
    // 登录页隐藏 HeaderBar 子元素（搜索/账号菜单仅主界面有意义；登录成功后 set_visible(true)）
    search_entry.set_visible(false);
    account_btn.set_visible(false);

    // ---------- 共享状态（仅主线程访问，短借用） ----------
    let items: Rc<RefCell<Vec<MediaItem>>> = Rc::new(RefCell::new(Vec::new()));
    let search_filter: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    let token: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

    let base: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    let resume_id: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let player: Rc<RefCell<PlayerPage>> = Rc::new(RefCell::new(PlayerPage::new()));
    // 分类 id 列表，与侧边栏条目一一对应（首项 None = 全部）
    let category_ids: Rc<RefCell<Vec<Option<String>>>> = Rc::new(RefCell::new(vec![None]));
    // 分类树快照（含深度）：右键菜单判"是否有子分类"与取名称用
    let cat_tree: Rc<RefCell<Vec<library::CategoryNode>>> = Rc::new(RefCell::new(Vec::new()));
    // 右键"新建(子)分类"暂存的父级 id（None = 顶级），提交时取走
    let pending_parent: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    // 右键"重命名分类"暂存的目标 id（Some = 本次提交走重命名路径 PUT）
    let pending_rename: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    // 右键"媒体重命名"暂存的目标条目 id
    let pending_media_rename: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    // 当前正在播放的媒体 id：15s 上报循环据此判断自己是否仍属于当前播放（切条目后旧循环静默退出，防续播记录被交叉污染）
    let now_playing: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    // 防重入标记：刷新 / 转码进行中忽略新的点击，避免线程堆积。
    // 用 Arc<AtomicBool> 而非 Rc<Cell<_>>：标记需要随回调进入工作线程（Rc/Label 均 !Send）
    let refreshing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let transcoding = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let scanning = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    // 模型重建期间抑制 selected_notify 的自动触发
    let rebuilding_model = Rc::new(Cell::new(false));

    // ---------- 消息循环（主线程） ----------
    let (tx, rx) = async_channel::unbounded::<UiMsg>();
    {
        let status = status.clone();
        let pair_hint = pair_hint.clone();
        let qr_pic = qr_pic.clone();
        let play_btn = play_btn.clone();
        let transcode_btn = transcode_btn.clone();
        let refresh_btn = refresh_btn.clone();
        let category_list = category_list.clone();
        let sidebar = sidebar.clone();
        let items = items.clone();
        let token = token.clone();
        let player = player.clone();
        let category_ids = category_ids.clone();
        let rebuilding_model = rebuilding_model.clone();
        let login_status_loop = login_status.clone();
        let server_entry_loop = server_entry.clone();
        let search_entry_loop = search_entry.clone();
        let account_btn_loop = account_btn.clone();
        let cat_tree_loop = cat_tree.clone();
        let stack_loop = stack.clone();
        let page_loop = page.clone();
        let search_filter_loop = search_filter.clone();
        let base_msg = base.clone();
        let tx_msg = tx.clone();
        let resume_id_msg = resume_id.clone();
        let now_playing_msg = now_playing.clone();
        let resume_btn_msg = resume_btn.clone();
        glib::spawn_future_local(async move {
            // 所有发送方销毁后 recv 返回 Err，循环结束，无泄漏
            while let Ok(msg) = rx.recv().await {
                match msg {
                    UiMsg::Status(text) => status.set_text(&text),
                    UiMsg::Failed(err) => status.set_text(&crate::i18n::trf("failed_prefix", &[&err])),
                    UiMsg::Token(value) => {
                        // 登录完成后二维码已完成使命：隐藏，避免误导（实测发现登录后 QR 仍挂界面）
                        pair_hint.set_text(&crate::i18n::tr("qr_done"));
                        *token.borrow_mut() = Some(value.clone());
                        // B2 记住我：token/server 持久化，下次启动自动登录
                        cache::remember_token(&value);
                        cache::remember_server(&server_entry_loop.text().trim());
                        // 手动登录直达主界面（此前缺失：登录后滞留登录页）+ 显示标题栏搜索/账号 + 拉取列表
                        stack_loop.set_visible_child_name("main");
                        search_entry_loop.set_visible(true);
                        account_btn_loop.set_visible(true);
                        refresh_btn.emit_clicked();
                        // 分类树此前只在扫码流程加载：账密登录/自动登录侧边栏永远空白——登录即拉取
                        spawn_categories(base_msg.borrow().clone(), Some(value.clone()), tx_msg.clone());
                    }
                    UiMsg::LoginFailed(text) => login_status_loop.set_text(&text),
                    UiMsg::SessionExpired => {
                        // token 过期（401）：清凭据回登录页，提示重新登录（不自动重连）
                        cache::clear_token();
                        *token.borrow_mut() = None;
                        pair_hint.set_text("");
                        login_status_loop.set_text(&crate::i18n::tr("login_expired"));
                        stack_loop.set_visible_child_name("login");
                        // 回登录页同时隐藏标题栏搜索/账号（与登录页约定一致）
                        search_entry_loop.set_visible(false);
                        account_btn_loop.set_visible(false);
                    }
                    UiMsg::PairHint(text) => pair_hint.set_text(&text),
                    UiMsg::PairQr { rgba, size } => {
                        // Bytes 拷贝一份交给 GTK，原缓冲随即释放
                        let texture = gdk::MemoryTexture::new(
                            size,
                            size,
                            gdk::MemoryFormat::R8g8b8a8,
                            &glib::Bytes::from(&rgba),
                            (size as usize) * 4,
                        );
                        qr_pic.set_paintable(Some(&texture));
                        qr_pic.set_visible(true);
                    }
                    UiMsg::Categories(cats) => {
                        // 展开为树：父在前、子缩进；重建期间守卫住选中信号
                        let tree = library::flatten_categories(&cats);
                        *cat_tree_loop.borrow_mut() = tree.clone();
                        // 记住重建前选中的分类（重建后恢复，避免选中态跳回"全部"而列表仍是旧分类）
                        let prev_id = category_list
                            .selected_row()
                            .map(|r| r.index())
                            .filter(|i| *i >= 0)
                            .and_then(|i| category_ids.borrow().get(i as usize).cloned());
                        rebuilding_model.set(true);
                        while let Some(child) = category_list.first_child() {
                            category_list.remove(&child);
                        }
                        // 「全部分类」带总数：父分类计数已含子孙（服务端子树语义），只汇总顶层避免双计
                        let total_all: i32 = tree.iter().filter(|n| n.depth == 0).filter_map(|n| n.item_count).sum();
                        let all_label = if tree.is_empty() {
                            crate::i18n::tr("all_categories")
                        } else {
                            format!("{} ({})", crate::i18n::tr("all_categories"), total_all)
                        };
                        category_list.append(&sidebar_row(&all_label));
                        let mut ids = vec![None];
                        for node in &tree {
                            let suffix = node
                                .item_count
                                .map(|n| format!(" ({})", n))
                                .unwrap_or_default();
                            let label = format!("{}{}{}", "　".repeat(node.depth), node.name, suffix);
                            category_list.append(&sidebar_row(&label));
                            ids.push(node.id.clone());
                        }
                        // 重建后恢复到重建前选中的分类（找不到则回落"全部"）
                        let restore_idx = prev_id
                            .and_then(|pid| ids.iter().position(|x| x == &pid))
                            .unwrap_or(0);
                        *category_ids.borrow_mut() = ids;
                        if let Some(row) = category_list.row_at_index(restore_idx as i32) {
                            category_list.select_row(Some(&row));
                        }
                        rebuilding_model.set(false);
                        sidebar.set_sensitive(true);
                    }
                    UiMsg::Media(list) => {
                        // U6：搜索过滤（titleRaw 不含关键词的隐藏）
                        let q = search_filter_loop.borrow().to_lowercase();
                        let shown: Vec<MediaItem> = if q.is_empty() {
                            list.clone()
                        } else {
                            list.iter()
                                .filter(|m| m.title().to_lowercase().contains(&q))
                                .cloned()
                                .collect()
                        };
                        let titles: Vec<String> = shown.iter().map(|m| m.title()).collect();
                        if titles.is_empty() {
                            page_loop.set_items(&[]);
                            if q.is_empty() {
                                page_loop.set_placeholder(&crate::i18n::tr("empty_category"));
                            } else {
                                page_loop.set_placeholder(&crate::i18n::trf("no_match", &[&q]));
                            }
                        } else {
                            page_loop.set_items(&shown);
                        }
                        // items 保留全量（过滤仅影响展示）；旧列表随赋值整体释放
                        *items.borrow_mut() = list;
                        play_btn.set_sensitive(!shown.is_empty());
                        transcode_btn.set_sensitive(!shown.is_empty());
                        refresh_btn.set_sensitive(true);
                        // resume: pull latest playback id via worker thread
                        {
                            let base_now = base_msg.borrow().clone();
                            let tok_now = token.borrow().clone();
                            let tx_resume = tx_msg.clone();
                            std::thread::spawn(move || {
                                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
                                let mut latest = None;
                                if let Ok(rt) = rt {
                                    let mut client = ApiClient::new(base_now);
                                    client.set_token(tok_now.unwrap_or_default());
                                    if let Ok(hist) = rt.block_on(client.get_playback_history()) {
                                        if let Some((id, _pos, _dur)) = hist.first().cloned() {
                                            latest = Some(id);
                                        }
                                    }
                                }
                                let _ = tx_resume.send_blocking(UiMsg::ResumeReady(latest));
                            });
                        }
                    }
                    UiMsg::ResumeReady(latest) => {
                        if let Some(id) = latest {
                            *resume_id_msg.borrow_mut() = Some(id.clone());
                            resume_btn_msg.set_sensitive(true);
                            // 按钮文字动态化：显示要续播的条目标题（找不到则保留通用文案）
                            let title_now = items.borrow().iter().find(|m| m.id == id).map(|m| m.title());
                            if let Some(t) = title_now {
                                let short = if t.chars().count() > 18 { let s: String = t.chars().take(18).collect(); format!("{}…", s) } else { t };
                                resume_btn_msg.set_label(&crate::i18n::trf("resume_fmt", &[&short]));
                            } else {
                                resume_btn_msg.set_label(&crate::i18n::tr("resume_base"));
                            }
                        } else {
                            resume_btn_msg.set_sensitive(false);
                            resume_btn_msg.set_label(&crate::i18n::tr("resume_base"));
                        }
                    }
                    UiMsg::Refresh => refresh_btn.emit_clicked(),
                    UiMsg::PlayUrl(url, auth, start, media_id_play) => match player.borrow_mut().play(&url, auth.as_deref(), start, &play_title_for(items.borrow().iter(), &media_id_play)) {
                        Ok(()) => {
                            *now_playing_msg.borrow_mut() = Some(media_id_play.clone());
                            // 状态栏显示条目标题而非原始 URL（内部地址对用户是噪音；查不到标题时回退 URL）
                            let play_title = items
                                .borrow()
                                .iter()
                                .find(|m| m.id == media_id_play.as_str())
                                .map(|m| m.title())
                                .unwrap_or_else(|| url.clone());
                            status.set_text(&crate::i18n::trf("playing_fmt", &[&play_title]));
                            // 周期上报播放位置（15s）：续播精度的进度记录；mpv 退出自动停（Break 前补报最终位置）
                            let player_rep = player.clone();
                            let media_rep = media_id_play.clone();
                            let token_rep = token.clone();
                            let base_rep = base_msg.clone();
                            let status_rep = status.clone();
                            let now_playing_rep = now_playing_msg.clone();
                            glib::timeout_add_local(std::time::Duration::from_secs(15), move || {
                                // 已切换到其它条目：本循环作废，静默退出（不把新条目的进度写进旧条目的续播记录）
                                if now_playing_rep.borrow().as_deref() != Some(media_rep.as_str()) {
                                    return glib::ControlFlow::Break;
                                }
                                let running = player_rep.borrow_mut().is_running();
                                let pos_opt = player_rep.borrow().position();
                                if !running {
                                    if let Some((pos, dur)) = pos_opt {
                                        if pos > 1.0 {
                                            let media_id = media_rep.clone();
                                            let tok = token_rep.borrow().clone();
                                            let base = base_rep.borrow().clone();
                                            std::thread::spawn(move || {
                                                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
                                                if let Ok(rt) = rt {
                                                    let mut client = ApiClient::new(base);
                                                    client.set_token(tok.unwrap_or_default());
                                                    let _ = rt.block_on(client.record_playback(&media_id, pos as i64, Some(dur as i64)));
                                                }
                                            });
                                        }
                                    }
                                    status_rep.set_text(&crate::i18n::tr("playback_ended"));
                                    return glib::ControlFlow::Break;
                                }
                                if let Some((pos, dur)) = pos_opt {
                                    if pos > 1.0 {
                                        let media_id = media_rep.clone();
                                        let tok = token_rep.borrow().clone();
                                        let base = base_rep.borrow().clone();
                                        std::thread::spawn(move || {
                                            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
                                            if let Ok(rt) = rt {
                                                let mut client = ApiClient::new(base);
                                                client.set_token(tok.unwrap_or_default());
                                                let _ = rt.block_on(client.record_playback(&media_id, pos as i64, Some(dur as i64)));
                                            }
                                        });
                                    }
                                }
                                glib::ControlFlow::Continue
                            });
                        }
                        Err(e) => status.set_text(&crate::i18n::trf("mpv_failed", &[&e.to_string()])),
                    },
                }
            }
        });
    }

    // ---------- 分类切换：按 category_id 重新拉列表 ----------
    {
        let tx = tx.clone();
        let status = status.clone();
        let base = base.clone();
        let token = token.clone();
        let category_ids = category_ids.clone();
        let refreshing = refreshing.clone();
        let rebuilding_model = rebuilding_model.clone();
        category_list.connect_row_selected(move |_, row| {
            if rebuilding_model.get() {
                return;
            }
            let idx = row.map(|r| r.index()).unwrap_or(-1);
            if idx < 0 {
                return;
            }
            let cid = category_ids.borrow().get(idx as usize).cloned().flatten();
            let server = base.borrow().clone();
            if server.is_empty() || refreshing.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            let access_token = token.borrow().clone();
            refreshing.store(true, std::sync::atomic::Ordering::Relaxed);
            status.set_text(&crate::i18n::tr("refreshing_by_cat"));
            spawn_refresh(server, access_token, cid, tx.clone(), {
                let refreshing = refreshing.clone();
                move || refreshing.store(false, std::sync::atomic::Ordering::Relaxed)
            });
        });
    }

    // ---------- 刷新列表按钮 ----------
    {
        let tx = tx.clone();
        let status = status.clone();
        let base = base.clone();
        let token = token.clone();
        let category_ids = category_ids.clone();
        let refreshing = refreshing.clone();
        let category_list = category_list.clone();
        refresh_btn.connect_clicked(move |_| {
            let server = base.borrow().clone();
            if server.is_empty() || refreshing.load(std::sync::atomic::Ordering::Relaxed) {
                if server.is_empty() {
                    status.set_text(&crate::i18n::tr("need_connect"));
                }
                return;
            }
            let idx = category_list
                .selected_row()
                .map(|r| r.index())
                .unwrap_or(0)
                .max(0) as usize;
            let cid = category_ids.borrow().get(idx).cloned().flatten();
            let access_token = token.borrow().clone();
            refreshing.store(true, std::sync::atomic::Ordering::Relaxed);
            status.set_text(&crate::i18n::tr("refreshing"));
            spawn_refresh(server, access_token, cid, tx.clone(), {
                let refreshing = refreshing.clone();
                move || refreshing.store(false, std::sync::atomic::Ordering::Relaxed)
            });
        });
    }

    // ---------- 新建分类（侧边栏 ＋ 按钮 → 弹层表单 → POST /api/categories） ----------
    {
        let base = base.clone();
        let token = token.clone();
        let tx = tx.clone();
        let name_e = cat_name.clone();
        let hint = cat_hint.clone();
        let pop = add_cat_pop.clone();
        let pending_parent = pending_parent.clone();
        let pending_rename = pending_rename.clone();
        cat_submit.connect_clicked(move |_| {
            let name = name_e.text().trim().to_string();
            if name.is_empty() {
                hint.set_text(&crate::i18n::tr("cat_name_required"));
                return;
            }
            let server = base.borrow().clone();
            if server.is_empty() {
                hint.set_text(&crate::i18n::tr("cat_need_login"));
                return;
            }
            let access_token = token.borrow().clone();
            // pending_rename 有值 = 重命名路径（PUT）；否则新建路径（父级由右键菜单暂存，None = 顶级）
            let rename_id = pending_rename.borrow_mut().take();
            let parent_id = if rename_id.is_some() {
                None
            } else {
                pending_parent.borrow_mut().take()
            };
            pop.popdown();
            name_e.set_text("");
            hint.set_text("");
            let tx2 = tx.clone();
            std::thread::spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| crate::i18n::trf("runtime_failed", &[&e.to_string()]))
                    .and_then(|rt| {
                        rt.block_on(async {
                            let res = if let Some(id) = rename_id.as_deref() {
                                library::rename_category(
                                    &server,
                                    access_token.as_deref().unwrap_or_default(),
                                    id,
                                    &name,
                                )
                                .await
                            } else {
                                library::create_category(
                                    &server,
                                    access_token.as_deref().unwrap_or_default(),
                                    &name,
                                    parent_id.as_deref(),
                                )
                                .await
                            };
                            res.map_err(|e| e.to_string())
                        })
                    });
                match result {
                    Ok(()) => {
                        let msg = if rename_id.is_some() {
                            crate::i18n::trf("rename_done", &[&name])
                        } else {
                            crate::i18n::trf("cat_created", &[&name])
                        };
                        let _ = tx2.send_blocking(UiMsg::Status(msg));
                        // 重建侧边栏（复用 Categories 通道与选中态恢复逻辑）
                        spawn_categories(server, access_token, tx2);
                    }
                    Err(e) => {
                        let key = if rename_id.is_some() { "rename_failed" } else { "cat_create_failed" };
                        let _ = tx2.send_blocking(UiMsg::Failed(crate::i18n::trf(key, &[&e])));
                    }
                }
            });
        });
    }

    // ---------- 分类树右键菜单（新建分类 / 新建子分类 / 删除分类） ----------
    {
        // win.newcat：顶级新建
        let pending = pending_parent.clone();
        let pending_ren = pending_rename.clone();
        let pop = add_cat_pop.clone();
        let name_e = cat_name.clone();
        let hint = cat_hint.clone();
        let submit_btn = cat_submit.clone();
        let act_new = gio::SimpleAction::new("newcat", None);
        act_new.connect_activate(move |_, _| {
            *pending.borrow_mut() = None;
            *pending_ren.borrow_mut() = None;
            name_e.set_text("");
            hint.set_text("");
            submit_btn.set_label(&crate::i18n::tr("cat_submit"));
            pop.popup();
        });
        window.add_action(&act_new);

        // win.newsub(id)：以右键行为父级新建
        let pending = pending_parent.clone();
        let pending_ren = pending_rename.clone();
        let pop = add_cat_pop.clone();
        let name_e = cat_name.clone();
        let hint = cat_hint.clone();
        let submit_btn = cat_submit.clone();
        let act_newsub = gio::SimpleAction::new("newsub", Some(glib::VariantTy::STRING));
        act_newsub.connect_activate(move |_, param| {
            *pending.borrow_mut() = param.and_then(|v| v.str()).map(|s| s.to_string());
            *pending_ren.borrow_mut() = None;
            name_e.set_text("");
            hint.set_text("");
            submit_btn.set_label(&crate::i18n::tr("cat_submit"));
            pop.popup();
        });
        window.add_action(&act_newsub);

        // win.rencat(id)：重命名（预填现名，提交按钮切"保存"）
        let pending_ren = pending_rename.clone();
        let pop = add_cat_pop.clone();
        let name_e = cat_name.clone();
        let hint = cat_hint.clone();
        let submit_btn = cat_submit.clone();
        let tree_ren = cat_tree.clone();
        let act_rencat = gio::SimpleAction::new("rencat", Some(glib::VariantTy::STRING));
        act_rencat.connect_activate(move |_, param| {
            let Some(id) = param.and_then(|v| v.str()).map(|s| s.to_string()) else { return };
            let Some(cur) = tree_ren
                .borrow()
                .iter()
                .find(|n| n.id.as_deref() == Some(id.as_str()))
                .map(|n| n.name.clone())
            else {
                return;
            };
            *pending_ren.borrow_mut() = Some(id);
            name_e.set_text(&cur);
            hint.set_text("");
            submit_btn.set_label(&crate::i18n::tr("cat_save"));
            pop.popup();
        });
        window.add_action(&act_rencat);

        // win.delcat(id)：确认后删除。有子分类先拦下——服务端无级联（parent_id 无外键），
        // 删父留孤儿会让孤儿在树中隐身（flatten 只从根遍历）。
        let ids = category_ids.clone();
        let tree = cat_tree.clone();
        let list = category_list.clone();
        let base = base.clone();
        let token = token.clone();
        let tx = tx.clone();
        let status = status.clone();
        let refreshing = refreshing.clone();
        let window_d = window.clone();
        let act_del = gio::SimpleAction::new("delcat", Some(glib::VariantTy::STRING));
        act_del.connect_activate(move |_, param| {
            let Some(id) = param.and_then(|v| v.str()).map(|s| s.to_string()) else { return };
            let (name, has_child, viewing, count) = {
                let tree = tree.borrow();
                let Some(idx) = tree.iter().position(|n| n.id.as_deref() == Some(id.as_str())) else {
                    return;
                };
                let d = tree[idx].depth;
                let has_child = tree[idx + 1..]
                    .iter()
                    .take_while(|n| n.depth > d)
                    .any(|n| n.depth == d + 1);
                let sel = list.selected_row().map(|r| r.index()).unwrap_or(-1);
                let viewing = sel >= 0
                    && ids.borrow().get(sel as usize).cloned().flatten().as_deref()
                        == Some(id.as_str());
                (tree[idx].name.clone(), has_child, viewing, tree[idx].item_count.unwrap_or(0))
            };
            if has_child {
                status.set_text(&crate::i18n::tr("del_cat_has_child"));
                return;
            }
            #[allow(deprecated)] // gtk4 4.10 弃用提示（adw::AlertDialog 迁移待排期），与删除条目对话框一致
            let dlg = gtk::MessageDialog::new(
                Some(&window_d),
                gtk::DialogFlags::MODAL,
                gtk::MessageType::Warning,
                gtk::ButtonsType::None,
                &{
                    if count > 0 {
                        crate::i18n::trf("del_cat_confirm_items", &[&name, &count.to_string()])
                    } else {
                        crate::i18n::trf("del_cat_confirm", &[&name])
                    }
                },
            );
            #[allow(deprecated)]
            dlg.add_button(&crate::i18n::tr("dlg_cancel"), gtk::ResponseType::Cancel);
            #[allow(deprecated)]
            dlg.add_button(&crate::i18n::tr("dlg_delete"), gtk::ResponseType::Accept);
            #[allow(deprecated)]
            dlg.set_default_response(gtk::ResponseType::Cancel);
            let status_d = status.clone();
            let base_d = base.clone();
            let token_d = token.clone();
            let tx_d = tx.clone();
            let refreshing_d = refreshing.clone();
            let name_d = name.clone();
            #[allow(deprecated)]
            dlg.connect_response(move |d, resp| {
                d.close();
                if resp != gtk::ResponseType::Accept {
                    return;
                }
                let id = id.clone(); // connect_response 是 Fn 闭包：克隆进线程，本体保留供下次调用
                let server = base_d.borrow().clone();
                if server.is_empty() {
                    status_d.set_text(&crate::i18n::tr("cat_need_login"));
                    return;
                }
                let tok = token_d.borrow().clone();
                let tx2 = tx_d.clone();
                let server2 = server.clone();
                let tok2 = tok.clone();
                let server3 = server.clone();
                let tok3 = tok.clone();
                let tx3 = tx_d.clone();
                let refreshing = refreshing_d.clone();
                let name2 = name_d.clone();
                status_d.set_text(&crate::i18n::tr("del_cat_doing"));
                std::thread::spawn(move || {
                    let result = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|e| crate::i18n::trf("runtime_failed", &[&e.to_string()]))
                        .and_then(|rt| {
                            rt.block_on(async {
                                library::delete_category(&server, &tok.unwrap_or_default(), &id)
                                    .await
                                    .map_err(|e| e.to_string())
                            })
                        });
                    match result {
                        Ok(()) => {
                            let _ = tx2.send_blocking(UiMsg::Status(crate::i18n::trf(
                                "del_cat_done",
                                &[&name2],
                            )));
                            // 树重建：若删的是当前查看的分类，选中态回落"全部"，列表同步刷新
                            spawn_categories(server2, tok2, tx2);
                            if viewing
                                && !refreshing.swap(true, std::sync::atomic::Ordering::Relaxed)
                            {
                                spawn_refresh(server3, tok3, None, tx3, move || {
                                    refreshing.store(false, std::sync::atomic::Ordering::Relaxed)
                                });
                            }
                        }
                        Err(e) => {
                            let _ = tx2.send_blocking(UiMsg::Failed(crate::i18n::trf(
                                "del_cat_failed",
                                &[&e],
                            )));
                        }
                    }
                });
            });
            dlg.present();
        });
        window.add_action(&act_del);

        // 右键弹菜单：分类行 → 新建子分类/删除分类（+ 新建分类）；空白/「全部分类」→ 仅新建分类
        let ids = category_ids.clone();
        let list = category_list.clone();
        let ctx = ctx_menu.clone();
        let gesture = gtk::GestureClick::new();
        gesture.set_button(3);
        list.add_controller(gesture.clone());
        gesture.connect_pressed(move |_, _n, x, y| {
            let menu = gio::Menu::new();
            let row = list.row_at_y(y as i32);
            let idx = row.map(|r| r.index()).unwrap_or(-1);
            if idx > 0 {
                if let Some(id) = ids.borrow().get(idx as usize).cloned().flatten() {
                    menu.append(
                        Some(&crate::i18n::tr("ctx_new_subcat")),
                        Some(&format!("win.newsub('{}')", id)),
                    );
                    menu.append(
                        Some(&crate::i18n::tr("ctx_rename")),
                        Some(&format!("win.rencat('{}')", id)),
                    );
                    menu.append(
                        Some(&crate::i18n::tr("ctx_del_cat")),
                        Some(&format!("win.delcat('{}')", id)),
                    );
                }
            }
            menu.append(Some(&crate::i18n::tr("ctx_new_cat")), Some("win.newcat"));
            ctx.set_menu_model(Some(&menu));
            let rect = gdk::Rectangle::new(x as i32, y as i32, 1, 1);
            ctx.set_pointing_to(Some(&rect));
            ctx.popup();
        });
    }

    // retext 动态项：侧边栏首行 / 弹层占位 / 弹层按钮（按 pending 状态）/ 续播按钮（按续播目标）
    { let l = category_list.clone(); let tree_s = cat_tree.clone(); retext.borrow_mut().push(Box::new(move || {
        let total: i32 = tree_s.borrow().iter().filter(|n| n.depth == 0).filter_map(|n| n.item_count).sum();
        let text = if tree_s.borrow().is_empty() {
            crate::i18n::tr("all_categories")
        } else {
            format!("{} ({})", crate::i18n::tr("all_categories"), total)
        };
        if let Some(row) = l.row_at_index(0) {
            if let Some(lbl) = row.child().and_then(|c| c.downcast::<gtk::Label>().ok()) {
                lbl.set_text(&text);
            }
        }
    })); }
    { let w = cat_name.clone(); retext.borrow_mut().push(Box::new(move || w.set_placeholder_text(Some(&crate::i18n::tr("cat_name_ph"))))); }
    { let w = cat_submit.clone(); let pr = pending_rename.clone(); retext.borrow_mut().push(Box::new(move || {
        w.set_label(&crate::i18n::tr(if pr.borrow().is_some() { "cat_save" } else { "cat_submit" }));
    })); }
    { let b = resume_btn.clone(); let rid = resume_id.clone(); let its = items.clone(); retext.borrow_mut().push(Box::new(move || {
        let label = match rid.borrow().clone().and_then(|id| its.borrow().iter().find(|m| m.id == id).map(|m| m.title())) {
            Some(t) => {
                let short = if t.chars().count() > 18 { let s: String = t.chars().take(18).collect(); format!("{}…", s) } else { t };
                crate::i18n::trf("resume_fmt", &[&short])
            }
            None => crate::i18n::tr("resume_base"),
        };
        b.set_label(&label);
    })); }

    // ---------- 媒体行右键菜单（移动到分类 / 移出分类） ----------
    {
        let page_m = page.clone();
        let tree_m = cat_tree.clone();
        let base_m = base.clone();
        let token_m = token.clone();
        let tx_m = tx.clone();
        let status_m = status.clone();
        let ctx_media = gtk::PopoverMenu::from_model(None::<&gio::Menu>);
        ctx_media.set_parent(page_m.list());
        // 媒体重命名弹层（预填现标题，保存走 PUT title）
        let media_pop = gtk::Popover::new();
        let media_box = GtkBox::new(gtk::Orientation::Vertical, 6);
        media_box.set_margin_top(10);
        media_box.set_margin_bottom(10);
        media_box.set_margin_start(12);
        media_box.set_margin_end(12);
        let media_name = gtk::Entry::new();
        media_name.set_placeholder_text(Some(&crate::i18n::tr("media_title_ph")));
        media_name.set_width_chars(22);
        media_box.append(&media_name);
        let media_submit = Button::with_label(&crate::i18n::tr("cat_save"));
        media_submit.add_css_class("primary-btn");
        media_box.append(&media_submit);
        media_pop.set_child(Some(&media_box));
        media_pop.set_parent(page_m.list());
        {
            let submit = media_submit.clone();
            media_name.connect_activate(move |_| submit.emit_clicked());
        }
        // win.assigncat('mediaId|catId')：catId 空 = 移出分类（服务端 updateMeta 语义）
        let act = gio::SimpleAction::new("assigncat", Some(glib::VariantTy::STRING));
        act.connect_activate(move |_, param| {
            let Some(payload) = param.and_then(|v| v.str()).map(|s| s.to_string()) else { return };
            let Some((media_id, cat_id)) = payload.split_once('|') else { return };
            let media_id = media_id.to_string();
            let cat_id = cat_id.to_string();
            let server = base_m.borrow().clone();
            if server.is_empty() {
                status_m.set_text(&crate::i18n::tr("need_connect"));
                return;
            }
            let tok = token_m.borrow().clone();
            let cat_name = if cat_id.is_empty() {
                crate::i18n::tr("ctx_move_out")
            } else {
                tree_m
                    .borrow()
                    .iter()
                    .find(|n| n.id.as_deref() == Some(cat_id.as_str()))
                    .map(|n| n.name.clone())
                    .unwrap_or_else(|| cat_id.clone())
            };
            status_m.set_text(&crate::i18n::tr("moving"));
            let tx2 = tx_m.clone();
            let server2 = server.clone();
            let tok2 = tok.clone();
            std::thread::spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| crate::i18n::trf("runtime_failed", &[&e.to_string()]))
                    .and_then(|rt| {
                        rt.block_on(async {
                            crate::library::assign_category(
                                &server2,
                                &tok2.unwrap_or_default(),
                                &media_id,
                                &cat_id,
                            )
                            .await
                            .map_err(|e| e.to_string())
                        })
                    });
                match result {
                    Ok(()) => {
                        let _ = tx2.send_blocking(UiMsg::Status(if cat_id.is_empty() {
                            crate::i18n::tr("moved_out")
                        } else {
                            crate::i18n::trf("moved_fmt", &[&cat_name])
                        }));
                        // 主线程刷新列表：移入/移出后当前分类视图即时反映（经通道回主线程，不跨线程碰控件）
                        let _ = tx2.send_blocking(UiMsg::Refresh);
                    }
                    Err(e) => {
                        let _ = tx2.send_blocking(UiMsg::Failed(crate::i18n::trf(
                            "move_failed",
                            &[&e],
                        )));
                    }
                }
            });
        });
        window.add_action(&act);

        // win.renmedia(id)：重命名媒体标题（预填现名，保存走 PUT title）
        let pending_ren_m = pending_media_rename.clone();
        let pop_m2 = media_pop.clone();
        let name_m2 = media_name.clone();
        let submit_m2 = media_submit.clone();
        let page_m2 = page.clone();
        let act_ren = gio::SimpleAction::new("renmedia", Some(glib::VariantTy::STRING));
        act_ren.connect_activate(move |_, param| {
            let Some(id) = param.and_then(|v| v.str()).map(|s| s.to_string()) else { return };
            let Some(cur) = (0..200)
                .filter_map(|i| page_m2.media_at(i))
                .find(|m| m.id == id)
                .map(|m| m.title())
            else {
                return;
            };
            *pending_ren_m.borrow_mut() = Some(id);
            name_m2.set_text(&cur);
            submit_m2.set_label(&crate::i18n::tr("cat_save"));
            pop_m2.popup();
        });
        window.add_action(&act_ren);

        let base_r = base.clone();
        let token_r = token.clone();
        let tx_r = tx.clone();
        let status_r = status.clone();
        let pending_ren_s = pending_media_rename.clone();
        let name_s = media_name.clone();
        let pop_s = media_pop.clone();
        media_submit.connect_clicked(move |_| {
            let new_title = name_s.text().trim().to_string();
            if new_title.is_empty() {
                status_r.set_text(&crate::i18n::tr("media_title_required"));
                return;
            }
            let Some(id) = pending_ren_s.borrow_mut().take() else { return };
            let server = base_r.borrow().clone();
            if server.is_empty() {
                status_r.set_text(&crate::i18n::tr("need_connect"));
                return;
            }
            let tok = token_r.borrow().clone();
            pop_s.popdown();
            name_s.set_text("");
            status_r.set_text(&crate::i18n::tr("media_renaming"));
            let tx2 = tx_r.clone();
            std::thread::spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| crate::i18n::trf("runtime_failed", &[&e.to_string()]))
                    .and_then(|rt| {
                        rt.block_on(async {
                            let mut client = ApiClient::new(server.clone());
                            client.set_token(tok.unwrap_or_default());
                            client.rename_media(&id, &new_title).await
                        })
                    });
                match result {
                    Ok(()) => {
                        let _ = tx2.send_blocking(UiMsg::Status(crate::i18n::tr("media_rename_done")));
                        let _ = tx2.send_blocking(UiMsg::Refresh);
                    }
                    Err(e) => {
                        let _ = tx2.send_blocking(UiMsg::Failed(crate::i18n::trf(
                            "media_rename_failed",
                            &[&e],
                        )));
                    }
                }
            });
        });

        let page_r = page.clone();
        let tree_r = cat_tree.clone();
        let ctx_r = ctx_media.clone();
        let gesture = gtk::GestureClick::new();
        gesture.set_button(3);
        page_r.list().add_controller(gesture.clone());
        gesture.connect_pressed(move |_, _n, x, y| {
            let Some(row) = page_r.list().row_at_y(y as i32) else { return };
            let idx = row.index();
            if idx < 0 {
                return;
            }
            let Some(item) = page_r.media_at(idx as usize) else { return };
            // 子菜单列出全部分类（树序带缩进）；末项"移出分类"
            let sub = gio::Menu::new();
            for node in tree_r.borrow().iter() {
                let Some(id) = &node.id else { continue };
                sub.append(
                    Some(&format!("{}{}", "　".repeat(node.depth), node.name)),
                    Some(&format!("win.assigncat('{}|{}')", item.id, id)),
                );
            }
            sub.append(
                Some(&crate::i18n::tr("ctx_move_out")),
                Some(&format!("win.assigncat('{}|')", item.id)),
            );
            let menu = gio::Menu::new();
            menu.append_submenu(Some(&crate::i18n::tr("ctx_move_to")), &sub);
            ctx_r.set_menu_model(Some(&menu));
            let rect = gdk::Rectangle::new(x as i32, y as i32, 1, 1);
            ctx_r.set_pointing_to(Some(&rect));
            ctx_r.popup();
        });
    }

    // ---------- 扫描入库（顺序扫描各媒体库 → 汇总 → 刷新列表） ----------
    {
        let base_s = base.clone();
        let token_s = token.clone();
        let tx_s = tx.clone();
        let status_s = status.clone();
        let scanning_s = scanning.clone();
        scan_btn.connect_clicked(move |_| {
            let server = base_s.borrow().clone();
            if server.is_empty() {
                status_s.set_text(&crate::i18n::tr("need_connect"));
                return;
            }
            if scanning_s.swap(true, std::sync::atomic::Ordering::Relaxed) {
                status_s.set_text(&crate::i18n::tr("scan_busy"));
                return;
            }
            let tok = token_s.borrow().clone();
            let tx2 = tx_s.clone();
            let scanning2 = scanning_s.clone();
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| crate::i18n::trf("runtime_failed", &[&e.to_string()]));
                let rt = match rt {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = tx2.send_blocking(UiMsg::Failed(e));
                        scanning2.store(false, std::sync::atomic::Ordering::Relaxed);
                        return;
                    }
                };
                rt.block_on(async {
                    match library::fetch_libraries(&server, &tok.clone().unwrap_or_default()).await {
                        Ok(libs) if libs.is_empty() => {
                            let _ = tx2.send_blocking(UiMsg::Status(crate::i18n::tr("no_libraries")));
                        }
                        Ok(libs) => {
                            let (mut added_t, mut refreshed_t, mut skipped_t, mut fail) = (0u64, 0u64, 0u64, 0usize);
                            for lib in &libs {
                                let _ = tx2.send_blocking(UiMsg::Status(crate::i18n::trf(
                                    "scan_running_fmt",
                                    &[&lib.name],
                                )));
                                match library::scan_library(&server, &tok.clone().unwrap_or_default(), &lib.id).await {
                                    Ok((a, r, s)) => {
                                        added_t += a;
                                        refreshed_t += r;
                                        skipped_t += s;
                                    }
                                    Err(e) => {
                                        fail += 1;
                                        let _ = tx2.send_blocking(UiMsg::Failed(crate::i18n::trf(
                                            "scan_lib_failed",
                                            &[&lib.name, &e],
                                        )));
                                    }
                                }
                            }
                            let _ = tx2.send_blocking(UiMsg::Status(crate::i18n::trf(
                                "scan_done_fmt",
                                &[&added_t.to_string(), &refreshed_t.to_string(), &skipped_t.to_string()],
                            )));
                            if fail == 0 {
                                let _ = tx2.send_blocking(UiMsg::Refresh);
                            }
                        }
                        Err(e) => {
                            let _ = tx2.send_blocking(UiMsg::Failed(crate::i18n::trf(
                                "fetch_libs_failed",
                                &[&e],
                            )));
                        }
                    }
                });
                scanning2.store(false, std::sync::atomic::Ordering::Relaxed);
            });
        });
    }

    // ---------- 播放选中条目 ----------
    {
        let tx = tx.clone();
        let status = status.clone();
        let token = token.clone();
        let base = base.clone();
        let page_h = page.clone();
        play_btn.connect_clicked(move |_| {
            let media_id = match selected_media_id(&page_h) {
                Some(id) => id,
                None => {
                    status.set_text(&crate::i18n::tr("select_first"));
                    return;
                }
            };
            let server = base.borrow().clone();
            if server.is_empty() {
                status.set_text(&crate::i18n::tr("need_connect"));
                return;
            }
            status.set_text(&crate::i18n::tr("fetching_url"));
            let access_token = token.borrow().clone();
            spawn_play_by_id(server, access_token, media_id, tx.clone());
        });
    }

    // ---------- 继续上次观看（一键从最近播放位置恢复） ----------
    {
        let tx = tx.clone();
        let status = status.clone();
        let token = token.clone();
        let base = base.clone();
        resume_btn.connect_clicked(move |_| {
            let media_id = match resume_id.borrow().clone() {
                Some(id) => id,
                None => {
                    status.set_text(&crate::i18n::tr("no_history"));
                    return;
                }
            };
            let server = base.borrow().clone();
            if server.is_empty() {
                status.set_text(&crate::i18n::tr("need_connect"));
                return;
            }
            status.set_text(&crate::i18n::tr("fetching_url"));
            let access_token = token.borrow().clone();
            let tx = tx.clone();
            std::thread::spawn(move || match fetch_play_url(&server, access_token.as_deref(), &media_id) {
                Ok((url, auth, start)) => {
                    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
                    if let Ok(rt) = rt {
                        let mut client = ApiClient::new(server.clone());
                        client.set_token(access_token.unwrap_or_default());
                        let _ = rt.block_on(client.record_playback(&media_id, 0, None));
                    }
                    let _ = tx.send_blocking(UiMsg::PlayUrl(url, auth, start, media_id));
                }
                Err(e) => {
                    let _ = tx.send_blocking(UiMsg::Failed(e));
                }
            });
        });
    }

    // 双击/回车播放（平台惯例：单击选中、双击激活）——复用播放按钮路径（守卫一致）
    {
        let play_d = play_btn.clone();
        page.list().connect_row_activated(move |_, _row| {
            play_d.emit_clicked();
        });
    }

    // ---------- 删除选中条目（确认对话框 → 级联清理） ----------
    {
        let status = status.clone();
        let token = token.clone();
        let base = base.clone();
        let page_h = page.clone();
        let window = window.clone();
        let tx = tx.clone();
        del_btn.connect_clicked(move |_| {
            let media_id = match selected_media_id(&page_h) {
                Some(id) => id,
                None => {
                    status.set_text(&crate::i18n::tr("select_first"));
                    return;
                }
            };
            // 确认对话框：删除不可恢复
#[allow(deprecated)] // gtk4 4.10 弃用提示（adw::AlertDialog 迁移待排期），功能正常
            let dlg = gtk::MessageDialog::new(
                Some(&window),
                gtk::DialogFlags::MODAL,
                gtk::MessageType::Warning,
                gtk::ButtonsType::None,
                &crate::i18n::tr("del_media_confirm"),
            );
            #[allow(deprecated)]
            dlg.add_button(&crate::i18n::tr("dlg_cancel"), gtk::ResponseType::Cancel);
            #[allow(deprecated)]
            dlg.add_button(&crate::i18n::tr("dlg_delete"), gtk::ResponseType::Accept);
            #[allow(deprecated)]
            dlg.set_default_response(gtk::ResponseType::Cancel);
            let status_d = status.clone();
            let token_d = token.clone();
            let base_d = base.clone();
            let media_id_d = media_id.clone();
            let tx_d = tx.clone();
            #[allow(deprecated)]
            dlg.connect_response(move |d, resp| {
                d.close();
                if resp != gtk::ResponseType::Accept {
                    return;
                }
                status_d.set_text(&crate::i18n::tr("deleting"));
                let media_id = media_id_d.clone();
                let tok = token_d.borrow().clone();
                let base = base_d.borrow().clone();
                let tx_d = tx_d.clone();
                std::thread::spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
                    if let Ok(rt) = rt {
                        let base_s = base.clone();
                        let tok_s = tok.clone();
                        let mut client = ApiClient::new(base_s.clone());
                        client.set_token(tok_s.clone().unwrap_or_default());
                        match rt.block_on(client.delete_media(&media_id)) {
                            Ok(()) => {
                                let _ = tx_d.send_blocking(UiMsg::Status(crate::i18n::tr("deleted")));
                                // 线程内直接重拉列表并发 Media 消息（复用主线程刷新臂，续播状态随刷新臂更新）
                                if let Ok(list) = rt.block_on(crate::library::fetch_library(&base_s, &tok_s.clone().unwrap_or_default())) {
                                    let _ = tx_d.send_blocking(UiMsg::Media(list));
                                }
                                let _ = tx_d.send_blocking(UiMsg::ResumeReady(None));
                            }
                            Err(e) => {
                                let _ = tx_d.send_blocking(UiMsg::Failed(crate::i18n::trf("delete_failed", &[&e])));
                            }
                        }
                    }
                });
            });
            dlg.present();
        });
    }

    // ---------- 转码选中条目 ----------
    {
        let tx = tx.clone();
        let status = status.clone();
        let token = token.clone();
        let base = base.clone();
        let transcoding = transcoding.clone();
        let page_h = page.clone();
        transcode_btn.connect_clicked(move |_| {
            let media_id = match selected_media_id(&page_h) {
                Some(id) => id,
                None => {
                    status.set_text(&crate::i18n::tr("select_first"));
                    return;
                }
            };
            let server = base.borrow().clone();
            if server.is_empty() {
                status.set_text(&crate::i18n::tr("need_connect"));
                return;
            }
            if transcoding.load(std::sync::atomic::Ordering::Relaxed) {
                status.set_text(&crate::i18n::tr("transcode_busy"));
                return;
            }
            let access_token = token.borrow().clone();
            transcoding.store(true, std::sync::atomic::Ordering::Relaxed);
            status.set_text(&crate::i18n::tr("transcode_submitting"));
            let tx = tx.clone();
            spawn_transcode(server, access_token, media_id, tx, {
                let transcoding = transcoding.clone();
                move || transcoding.store(false, std::sync::atomic::Ordering::Relaxed)
            });
        });
    }

    // ---------- 账密登录（EN：主路径） ----------
    {
        let entry = server_entry.clone();
        let user_e = user_entry.clone();
        let pass_e = pass_entry.clone();
        let tx = tx.clone();
        let login_status = login_status.clone();
        let base = base.clone();
        login_btn.connect_clicked(move |_| {
            let server = entry.text().trim().to_string();
            let user = user_e.text().trim().to_string();
            let pass = pass_e.text().trim().to_string();
            if server.is_empty() {
                login_status.set_text(&crate::i18n::tr("fill_server_login"));
                return;
            }
            if user.is_empty() || pass.is_empty() {
                login_status.set_text(&crate::i18n::tr("fill_user_pass"));
                return;
            }
            login_status.set_text(&crate::i18n::tr("logging_in"));
            *base.borrow_mut() = server.clone();
            let server2 = server.clone();
            let user2 = user.clone();
            let pass2 = pass.clone();
            let tx2 = tx.clone();
            std::thread::spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| crate::i18n::trf("runtime_failed", &[&e.to_string()]))
                    .and_then(|rt| rt.block_on(auth::login(&server2, &user2, &pass2)));
                match result {
                    Ok(token) => {
                        let _ = tx2.send_blocking(UiMsg::Token(token));
                        let _ = tx2.send_blocking(UiMsg::Status(
                            crate::i18n::tr("login_ok"),
                        ));
                    }
                    Err(e) => {
                        let _ = tx2.send_blocking(UiMsg::LoginFailed(crate::i18n::trf("login_failed", &[&e])));
                    }
                }
            });
        });
    }

    // ---------- 连接并登录（扫码配对，备用路径） ----------
    {
        let entry = server_entry.clone();
        let tx = tx.clone();
        let status = status.clone();
        let base = base.clone();
        connect_btn.connect_clicked(move |_| {
            let server = entry.text().trim().to_string();
            if server.is_empty() {
                status.set_text(&crate::i18n::tr("fill_server_pair"));
                return;
            }
            *base.borrow_mut() = server.clone();
            status.set_text(&crate::i18n::tr("connecting_wait"));
            spawn_connect(server, tx.clone());
        });
    }
    {
        // 扫码配对（EN：次要路径）——展示二维码并轮询
        let entry = server_entry.clone();
        let tx = tx.clone();
        let base = base.clone();
        let login_status = login_status.clone();
        pair_btn.connect_clicked(move |_| {
            let server = entry.text().trim().to_string();
            if server.is_empty() {
                login_status.set_text(&crate::i18n::tr("fill_server_short"));
                return;
            }
            login_status.set_text(&crate::i18n::tr("pairing_started"));
            *base.borrow_mut() = server.clone();
            spawn_connect(server, tx.clone());
        });
    }

    // ---------- 上传视频（EN/CL-2）：FileDialog 单选 → upload 端点 → 完成后刷新列表 ----------
    {
        let base = base.clone();
        let tx = tx.clone();
        let status = status.clone();
        let token = token.clone();
        let window_w = window.clone();
        let category_list_u = category_list.clone();
        let category_ids_u = category_ids.clone();
        upload_btn.connect_clicked(move |_| {
            let server = base.borrow().clone();
            let access_token = token.borrow().clone();
            // 当前分类视图：上传后列表保持该分类过滤，新条目自动归入
            let sel_idx = category_list_u
                .selected_row()
                .map(|r| r.index())
                .unwrap_or(0)
                .max(0) as usize;
            let cur_cid = category_ids_u.borrow().get(sel_idx).cloned().flatten();
            if server.is_empty() {
                status.set_text(&crate::i18n::tr("login_required_server"));
                return;
            }
            if access_token.is_none() {
                status.set_text(&crate::i18n::tr("login_required_upload"));
                return;
            }
            status.set_text(&crate::i18n::tr("pick_video"));
            let dialog = gtk::FileDialog::new();
            dialog.set_title(&crate::i18n::tr("upload_dlg_title"));
            // CL-U4 对齐（vision 模式）：记住上次上传目录
            if let Some(dir) = crate::cache::get_pref("upload_dir") {
                if !dir.is_empty() {
                    let p = std::path::PathBuf::from(&dir);
                    if p.is_dir() {
                        dialog.set_initial_folder(Some(&gio::File::for_path(&p)));
                    }
                }
            }
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(&crate::i18n::tr("upload_filter_name")));
            for ext in ["mp4", "mkv", "avi", "mov", "webm", "flv", "wmv"] {
                filter.add_pattern(&format!("*.{}", ext));
            }
            dialog.set_default_filter(Some(&filter));
            let tx2 = tx.clone();
            let server2 = server.clone();
            let status2 = status.clone();
            // U4：多选上传——open_multiple 回调收 gio::ListModel，逐项 downcast gio::File
            dialog.open_multiple(Some(&window_w), None::<&gio::Cancellable>, move |result| {
                if let Ok(list) = result {
                    let mut paths: Vec<std::path::PathBuf> = Vec::new();
                    for i in 0..list.n_items() {
                        if let Some(item) = list.item(i) {
                            if let Ok(f) = item.downcast::<gio::File>() {
                                if let Some(p) = f.path() {
                                    paths.push(p);
                                }
                            }
                        }
                    }
                    if paths.is_empty() {
                        status2.set_text(&crate::i18n::tr("no_file_selected"));
                        return;
                    }
                    // 记住本次上传目录（下次对话框预置）
                    if let Some(parent) = paths[0].parent() {
                        if parent.is_dir() {
                            crate::cache::set_pref("upload_dir", &parent.to_string_lossy());
                        }
                    }
                    let total = paths.len();
                    let server3 = server2.clone();
                    let token3 = access_token.clone();
                    let tx3 = tx2.clone();
                    let cid3 = cur_cid.clone();
                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .map_err(|e| crate::i18n::trf("runtime_failed", &[&e.to_string()]));
                        let rt = match rt {
                            Ok(r) => r,
                            Err(e) => {
                                let _ = tx3.send_blocking(UiMsg::Failed(e));
                                return;
                            }
                        };
                        let mut ok_cnt = 0usize;
                        for (idx, path) in paths.iter().enumerate() {
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| "video.mp4".to_string());
                            let _ = tx3.send_blocking(UiMsg::Status(crate::i18n::trf(
                                "uploading",
                                &[&(idx + 1).to_string(), &total.to_string(), &name],
                            )));
                            let ts = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis())
                                .unwrap_or(0);
                            let key = format!("media/{}-{}", ts, name);
                            let title = name
                                .rsplit_once('.')
                                .map(|(t, _)| t.to_string())
                                .unwrap_or_else(|| name.clone());
                            let result = (|| -> Result<(), String> {
                                let bytes = std::fs::read(path)
                                    .map_err(|e| crate::i18n::trf("read_file_failed", &[&e.to_string()]))?;
                                rt.block_on(async {
                                    let mut client = ApiClient::new(server3.clone());
                                    client.set_token(token3.clone().unwrap_or_default());
                                    let new_id = client
                                        .upload(&key, &title, "application/octet-stream", bytes)
                                        .await?;
                                    // 分类视图下上传：新条目自动归入当前分类（失败不中断后续文件）
                                    if let Some(cid) = cid3.as_deref() {
                                        if !cid.is_empty() {
                                            if let Err(e) = library::assign_category(
                                                &server3,
                                                token3.as_deref().unwrap_or(""),
                                                &new_id,
                                                cid,
                                            )
                                            .await
                                            {
                                                let _ = tx3.send_blocking(UiMsg::Failed(crate::i18n::trf(
                                                    "upload_assign_failed",
                                                    &[&e.to_string()],
                                                )));
                                            }
                                        }
                                    }
                                    Ok(())
                                })
                            })();
                            match result {
                                Ok(()) => {
                                    ok_cnt += 1;
                                }
                                Err(e) => {
                                    let _ = tx3.send_blocking(UiMsg::Failed(crate::i18n::trf(
                                        "upload_failed",
                                        &[&name, &e],
                                    )));
                                }
                            }
                        }
                        if ok_cnt > 0 {
                            // 全部成功后一次性按当前分类拉取（每文件全量分页拉取在大库下过重）
                            let last_list = rt.block_on(async {
                                library::fetch_media(
                                    &server3,
                                    token3.as_deref().unwrap_or(""),
                                    cid3.as_deref(),
                                )
                                .await
                                .unwrap_or_default()
                            });
                            let _ = tx3.send_blocking(UiMsg::Status(crate::i18n::trf(
                                "upload_done",
                                &[&ok_cnt.to_string(), &total.to_string()],
                            )));
                            let _ = tx3.send_blocking(UiMsg::Media(last_list));
                        }
                    });
                }
            });
        });
    }

    // B2 自动登录：记住的 token 直接进主界面并拉取媒体库；401（token 过期）→ 清凭据回登录页。
    // 优先级：有 token 走自动登录；无 token 且记住过服务端才触发扫码配对（备用路径）。
    let has_token = cache::last_token()
        .map(|t| !t.is_empty())
        .unwrap_or(false);
    if !has_token && !server_entry.text().is_empty() {
        // 启动自动连接：已记住的服务端直接发起扫码配对（失败时状态栏给出可读报错，按钮可手动重试）
        connect_btn.emit_clicked();
    }
    if has_token && !server_entry.text().trim().is_empty() {
        let saved_token = cache::last_token().unwrap_or_default();
        *token.borrow_mut() = Some(saved_token);
        *base.borrow_mut() = server_entry.text().trim().to_string();
        stack.set_visible_child_name("main");
        // 自动登录直达主界面：标题栏搜索/账号一并显示（与手动登录路径一致）
        search_entry.set_visible(true);
        account_btn.set_visible(true);
        status.set_text(&crate::i18n::tr("auto_logged_in"));
        refresh_btn.emit_clicked();
        // 自动登录同样拉取分类树（此前只拉媒体列表，侧边栏空白）
        spawn_categories(
            server_entry.text().trim().to_string(),
            Some(cache::last_token().unwrap_or_default()),
            tx.clone(),
        );
    }


    // U3 账号菜单行为：语言切换（持久化+标签更新）/ 皮肤切换（即时应用+持久化）/ 登出（清凭据回登录页）
    {
        let status_lang = status.clone();
        let status_theme = status.clone();
        let status_logout = status.clone();
        let token_logout = token.clone();
        let stack_logout = stack.clone();
        let lang_label_acc = lang_label.clone();
        let theme_label_acc = theme_label.clone();
        let pop_lang = account_pop.clone();
        let pop_theme = account_pop.clone();
        let pop_logout = account_pop.clone();
        let retext_lang = retext.clone();
        lang_row_item.connect_activate(move |_| {
            pop_lang.popdown();
            let next = crate::i18n::current().next();
            crate::i18n::set_lang(next);
            cache::set_pref("lang", next.as_str());
            lang_label_acc.set_text(&format!("{}: {}", crate::i18n::tr("lang_menu"), next.label()));
            // U1 动态文案：构建期文本即时重应用（动态项按当前状态重算）
            for f in retext_lang.borrow().iter() {
                f();
            }
            status_lang.set_text(&crate::i18n::tr("lang_switched"));
        });
        let theme_cell_acc = cur_theme_cell.clone();
        theme_row_item.connect_activate(move |_| {
            let next = theme_cell_acc.get().next();
            theme_cell_acc.set(next);
            crate::theme::apply_theme(next);
            cache::set_pref("theme", next.as_str());
            theme_label_acc.set_text(&format!("{}: {}", crate::i18n::tr("theme_menu"), next.label()));
            status_theme.set_text(&crate::i18n::tr("theme_switched"));
            pop_theme.popdown();
        });
        logout_btn.connect_clicked(move |_| {
            cache::clear_token();
            *token_logout.borrow_mut() = None;
            pop_logout.popdown();
            stack_logout.set_visible_child_name("login");
            status_logout.set_text(&crate::i18n::tr("logged_out"));
        });
    }

    // U6 搜索过滤：输入即过滤（从全量 items 重渲染）
    {
        let search_filter_w = search_filter.clone();
        let items_w = items.clone();
        let page_w = page.clone();
        let play_w = play_btn.clone();
        let tc_w = transcode_btn.clone();
        let status_w = status.clone();
        search_entry.connect_changed(move |entry| {
            let q = entry.text().trim().to_lowercase();
            *search_filter_w.borrow_mut() = q.clone();
            let all = items_w.borrow();
            let shown: Vec<MediaItem> = if q.is_empty() {
                all.clone()
            } else {
                all.iter()
                    .filter(|m| m.title().to_lowercase().contains(&q))
                    .cloned()
                    .collect()
            };
            let titles: Vec<String> = shown.iter().map(|m| m.title()).collect();
            if titles.is_empty() {
                page_w.set_items(&[]);
                if q.is_empty() {
                    page_w.set_placeholder(&crate::i18n::tr("empty_category"));
                } else {
                    page_w.set_placeholder(&crate::i18n::trf("no_match", &[&q]));
                }
            } else {
                page_w.set_items(&shown);
            }
            play_w.set_sensitive(!shown.is_empty());
            tc_w.set_sensitive(!shown.is_empty());
            if !q.is_empty() {
                status_w.set_text(&crate::i18n::trf("no_match_searching", &[&q]));
            }
        });
    }

    // U5/U7：全屏（F 进入/Esc 退出）+ 快捷键（F5 刷新 / Ctrl+F 聚焦搜索）
    {
        let win_key = window.clone();
        let refresh_key = refresh_btn.clone();
        let search_key = search_entry.clone();
        let controller = gtk::EventControllerKey::new();
        controller.set_propagation_phase(gtk::PropagationPhase::Capture);
        controller.connect_key_pressed(move |_, keyval, _code, modifier| {
            let name = keyval.name().unwrap_or_default().to_string();
            let ctrl = modifier.contains(gtk::gdk::ModifierType::CONTROL_MASK);
            match name.as_str() {
                "F5" => {
                    refresh_key.emit_clicked();
                    glib::Propagation::Stop
                }
                "f" if ctrl => {
                    search_key.grab_focus();
                    glib::Propagation::Stop
                }
                "F" | "f" if !ctrl && modifier.is_empty() => {
                    if win_key.is_fullscreen() {
                        win_key.unfullscreen();
                    } else {
                        win_key.fullscreen();
                    }
                    glib::Propagation::Stop
                }
                "Escape" => {
                    if win_key.is_fullscreen() {
                        win_key.unfullscreen();
                        glib::Propagation::Stop
                    } else {
                        glib::Propagation::Proceed
                    }
                }
                _ => glib::Propagation::Proceed,
            }
        });
        window.add_controller(controller);
    }

    // EN：第二实例唤起（TCP 锁转发 Present 消息 → present 窗口）
    {
        let app_ext = app.clone();
        glib::spawn_future_local(async move {
            while let Ok(msg) = external.recv().await {
                match msg {
                    ExternalMsg::Present => {
                        if let Some(w) = app_ext.windows().first() {
                            w.present();
                        }
                    }
                }
            }
        });
    }

    // 窗口关闭守卫：mpv 播放中时确认（vision 同款数据保护模式；防误触 X 直接杀掉播放）
    {
        let player_c = player.clone();
        let window_c = window.clone();
        window.connect_close_request(move |_| {
            if !player_c.borrow_mut().is_running() {
                return glib::Propagation::Proceed;
            }
            #[allow(deprecated)] // gtk4 4.10 弃用提示（adw::AlertDialog 迁移待排期），与其它对话框一致
            let dlg = gtk::MessageDialog::new(
                Some(&window_c),
                gtk::DialogFlags::MODAL,
                gtk::MessageType::Warning,
                gtk::ButtonsType::None,
                &crate::i18n::tr("close_playing_confirm"),
            );
            #[allow(deprecated)]
            dlg.add_button(&crate::i18n::tr("dlg_cancel"), gtk::ResponseType::Cancel);
            #[allow(deprecated)]
            dlg.add_button(&crate::i18n::tr("dlg_quit"), gtk::ResponseType::Accept);
            #[allow(deprecated)]
            dlg.set_default_response(gtk::ResponseType::Cancel);
            {
                let player_d = player_c.clone();
                let window_d = window_c.clone();
                #[allow(deprecated)]
                dlg.connect_response(move |d, resp| {
                    d.close();
                    if resp == gtk::ResponseType::Accept {
                        player_d.borrow_mut().stop(); // 先停 mpv（子进程不随窗口自动终止）
                        window_d.close(); // 复次 close_request：播放器已停 → Proceed 正常退出
                    }
                });
            }
            dlg.present();
            glib::Propagation::Stop
        });
    }
    window.present();
    window.present();
}

/// 按 id 从当前渲染子集取标题（找不到回退通用名；供 mpv 窗口标题与状态栏共用）
fn play_title_for<'a>(mut iter: impl Iterator<Item = &'a MediaItem>, id: &str) -> String {
    iter.find(|m| m.id == id).map(|m| m.title()).unwrap_or_else(|| "Hermit Media".to_string())
}

/// 取当前选中条目的 id（未选中或越界返回 None；行序按当前渲染子集，搜索过滤后与全量列表不同序）
fn selected_media_id(page: &LibraryPage) -> Option<String> {
    let row = page.list().selected_row()?;
    let idx = row.index();
    if idx < 0 {
        return None;
    }
    page.media_at(idx as usize).map(|m| m.id)
}

/// 构建侧边分类树的一行
fn sidebar_row(label: &str) -> ListBoxRow {
    let row = ListBoxRow::new();
    let lb = Label::new(Some(label));
    lb.set_xalign(0.0);
    lb.set_ellipsize(gtk::pango::EllipsizeMode::End);
    lb.set_margin_top(5);
    lb.set_margin_bottom(5);
    lb.set_margin_start(8);
    lb.set_margin_end(8);
    row.set_child(Some(&lb));
    row
}

/// 在独立线程里跑完整登录 + 拉分类 + 拉列表流程，结果经通道回主线程
fn spawn_connect(server: String, tx: async_channel::Sender<UiMsg>) {
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build();
        let runtime = match runtime {
            Ok(rt) => rt,
            Err(e) => {
                let _ = tx.send_blocking(UiMsg::Failed(crate::i18n::trf("runtime_failed", &[&e.to_string()])));
                return;
            }
        };
        if let Err(e) = runtime.block_on(connect_flow(server, tx.clone())) {
            let _ = tx.send_blocking(UiMsg::Failed(e));
        }
        // runtime 在此 drop，工作线程结束
    });
}

async fn connect_flow(server: String, tx: async_channel::Sender<UiMsg>) -> Result<(), String> {
    let send = |msg: UiMsg| {
        let _ = tx.send_blocking(msg);
    };

    send(UiMsg::Status(crate::i18n::trf("connecting_fmt", &[&server])));
    let client = ApiClient::new(server.clone());
    let info = client
        .discover()
        .await
        .map_err(|e| crate::i18n::trf("connect_failed", &[&e.to_string()]))?;
    send(UiMsg::Status(crate::i18n::trf("connected_fmt", &[&info])));
    cache::remember_server(&server);

    let pair_id = auth::request_pair(&server)
        .await
        .map_err(|e| crate::i18n::trf("pair_start_failed", &[&e.to_string()]))?;
    let qr_content = format!("hermitix://pair/{}", pair_id);
    let (rgba, size, _) = qr::rgba(&qr_content, QR_SCALE, QR_MARGIN);
    send(UiMsg::PairQr { rgba, size });
    send(UiMsg::PairHint(
        crate::i18n::tr("scan_hint"),
    ));

    let access_token = loop {
        let (state, value) = auth::poll_pair(&server, &pair_id)
            .await
            .map_err(|e| crate::i18n::trf("poll_pair_failed", &[&e.to_string()]))?;
        match state.as_str() {
            "bound" => break value.unwrap_or_default(),
            "expired" => return Err(crate::i18n::tr("pair_expired")),
            _ => tokio::time::sleep(Duration::from_secs(2)).await,
        }
    };
    send(UiMsg::Token(access_token.clone()));
    send(UiMsg::Status(crate::i18n::tr("login_ok")));

    let categories = library::fetch_categories(&server, &access_token)
        .await
        .unwrap_or_default();
    send(UiMsg::Categories(categories));

    let list = library::fetch_media(&server, &access_token, None)
        .await
        .map_err(|e| crate::i18n::trf("fetch_media_failed", &[&e.to_string()]))?;
    send(UiMsg::Status(crate::i18n::trf("media_count", &[&list.len().to_string()])));
    send(UiMsg::Media(list));
    send(UiMsg::PairHint(crate::i18n::tr("qr_done")));
    Ok(())
}

/// 按分类刷新媒体列表（有限任务：单次请求后线程退出；on_done 只重置防重入标记）
fn spawn_refresh(
    server: String,
    token: Option<String>,
    category_id: Option<String>,
    tx: async_channel::Sender<UiMsg>,
    on_done: impl FnOnce() + Send + 'static,
) {
    std::thread::spawn(move || {
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| crate::i18n::trf("runtime_failed", &[&e.to_string()]))
            .and_then(|rt| {
                rt.block_on(async {
                    let t = token.unwrap_or_default();
                    library::fetch_media(&server, &t, category_id.as_deref())
                        .await
                        .map_err(|e| crate::i18n::trf("refresh_failed", &[&e.to_string()]))
                })
            });
        match result {
            Ok(list) => {
                let _ = tx.send_blocking(UiMsg::Status(crate::i18n::trf("list_refreshed", &[&list.len().to_string()])));
                let _ = tx.send_blocking(UiMsg::Media(list));
            }
            Err(e) => {
                if e.contains("401") {
                    let _ = tx.send_blocking(UiMsg::SessionExpired);
                } else {
                    let _ = tx.send_blocking(UiMsg::Failed(e));
                }
            }
        }
        on_done();
    });
}

/// 拉取分类树（有限任务：单次请求后线程退出；失败只记状态不弹错误——分类加载失败不应挡住媒体列表）
fn spawn_categories(server: String, token: Option<String>, tx: async_channel::Sender<UiMsg>) {
    std::thread::spawn(move || {
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| crate::i18n::trf("runtime_failed", &[&e.to_string()]))
            .and_then(|rt| {
                rt.block_on(async {
                    library::fetch_categories(&server, &token.unwrap_or_default())
                        .await
                        .map_err(|e| crate::i18n::trf("cat_fetch_failed", &[&e.to_string()]))
                })
            });
        match result {
            Ok(cats) => {
                let _ = tx.send_blocking(UiMsg::Categories(cats));
            }
            Err(e) => {
                let _ = tx.send_blocking(UiMsg::Status(e));
            }
        }
    });
}

/// 提交转码并轮询进度（POLL_LIMIT 次上限，线程必然退出）
fn spawn_transcode(
    server: String,
    token: Option<String>,
    media_id: String,
    tx: async_channel::Sender<UiMsg>,
    on_finish: impl FnOnce() + Send + 'static,
) {
    std::thread::spawn(move || {
        let t = token.unwrap_or_default();
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| crate::i18n::trf("runtime_failed", &[&e.to_string()]))
            .and_then(|rt| {
                rt.block_on(async {
                    let task_id = transcode::submit(&server, &t, &media_id).await.map_err(|e| {
                        crate::i18n::trf("transcode_submit_failed", &[&e.to_string()])
                    })?;
                    let _ = tx.send_blocking(UiMsg::Status(crate::i18n::trf("transcode_submitted", &[&task_id])));

                    for _ in 0..POLL_LIMIT {
                        let task = transcode::status(&server, &t, &task_id)
                            .await
                            .map_err(|e| crate::i18n::trf("transcode_poll_failed", &[&e.to_string()]))?;
                        match task.status.as_str() {
                            "done" => {
                                let _ = tx.send_blocking(UiMsg::Status(crate::i18n::trf("transcode_done", &[&task.output_key.unwrap_or_default()])));
                                return Ok(());
                            }
                            "failed" => {
                                return Err(crate::i18n::trf("transcode_failed", &[&task.error_msg.unwrap_or_else(|| crate::i18n::tr("unknown_reason"))]));
                            }
                            _ => {
                                let _ = tx.send_blocking(UiMsg::Status(crate::i18n::trf("transcoding_pct", &[&task.progress.to_string()])));
                            }
                        }
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                    Err(crate::i18n::tr("transcode_timeout"))
                })
            });
        let transcoded_ok = result.is_ok();
        if let Err(e) = result {
            let _ = tx.send_blocking(UiMsg::Failed(e));
        }
        on_finish();
        if transcoded_ok {
            // 兑现播放按钮 tooltip 承诺：转码完成后自动播放该条目（get_play_url 转码产物优先）
            spawn_play_by_id(server, Some(t), media_id, tx);
        }
    });
}

/// 按 media_id 取播放地址并经通道触发播放（播放按钮与转码完成自动播放共用；开播即上报续播记录）
fn spawn_play_by_id(server: String, token: Option<String>, media_id: String, tx: async_channel::Sender<UiMsg>) {
    std::thread::spawn(move || match fetch_play_url(&server, token.as_deref(), &media_id) {
        Ok((url, auth, start)) => {
            // 续播数据源：开播即上报播放记录（position=0；失败不影响播放）
            {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                if let Ok(rt) = rt {
                    let mut client = ApiClient::new(server.clone());
                    client.set_token(token.clone().unwrap_or_default());
                    let _ = rt.block_on(client.record_playback(&media_id, 0, None));
                }
            }
            let _ = tx.send_blocking(UiMsg::PlayUrl(url, auth, start, media_id.clone()));
        }
        Err(e) => {
            let _ = tx.send_blocking(UiMsg::Failed(e));
        }
    });
}

fn fetch_play_url(server: &str, token: Option<&str>, media_id: &str) -> Result<(String, Option<String>, Option<f64>), String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| crate::i18n::trf("runtime_failed", &[&e.to_string()]))?;
    runtime.block_on(async {
        let mut client = ApiClient::new(server.to_string());
        if let Some(t) = token {
            client.set_token(t.to_string());
        }
        let resume = client.get_resume_position(media_id).await.unwrap_or(None);
        client
            .get_play_url(media_id)
            .await
            .map(|p| {
                // SE-9 打磨：转码可用时优先 HLS 代理流（低码率省带宽），需带鉴权头
                if p.transcode_available {
                    (
                        format!("{}{}", server.trim_end_matches('/'), p.proxy_url),
                        token.map(|t| format!("Bearer {}", t)),
                        resume.filter(|(pos, dur)| *pos > 30 && dur.map_or(true, |d| *pos < d * 9 / 10)).map(|(pos, _)| pos as f64),
                    )
                } else {
                    (p.url, None, resume.filter(|(pos, dur)| *pos > 30 && dur.map_or(true, |d| *pos < d * 9 / 10)).map(|(pos, _)| pos as f64))
                }
            })
            .map_err(|e| crate::i18n::trf("play_url_failed", &[&e.to_string()]))
    })
}
