//! GTK4 桌面界面（VC-1 骨架）：登录 → 日期/照片列表（文本行）。
//!
//! 线程与内存模型（对齐 hermitix-media 实测模式）：
//! - 网络（reqwest/tokio）全部在工作线程执行，界面更新只经 async-channel 回主线程；
//! - 工作线程都是有限任务（登录、加载库），结束即退出；
//! - 主线程状态 Rc<RefCell<…>>，借用只在同步块内短暂持有。

use crate::api_client::{ApiClient, Photo};
use crate::auth;
use gtk4 as gtk;
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use gtk::{
    Application, ApplicationWindow, Box as GtkBox, Button, Entry, Label, ListBox, ListBoxRow,
    ScrolledWindow, Stack,
};

/// 工作线程 → GTK 主线程的消息（全部为可 Send 的纯数据）
enum UiMsg {
    Status(String),
    LoginFailed(String),
    LoggedIn { client: ApiClient },
    Library { dates: Vec<String>, photos: Vec<Photo> },
}

pub fn run() {
    let app = Application::builder()
        .application_id("com.bb_docs.hermitix.vision.desktop")
        .build();
    app.connect_activate(build_ui);
    app.run();
}

fn build_ui(app: &Application) {
    // ---------- EN 全局深色主题（与 media 客户端一致的视觉语言） ----------
    let css = gtk::CssProvider::new();
    let css_data: &str = r#"
        window { background: #0b1220; }
        .login-card { background: #131d33; border-radius: 16px; padding: 32px; }
        .app-title { font-size: 26px; font-weight: 700; color: #7dd3fc; letter-spacing: 2px; }
        .app-sub { font-size: 13px; color: #64748b; margin-bottom: 18px; }
        .field-label { font-size: 13px; color: #94a3b8; margin-top: 10px; }
        .primary-btn { background: #0ea5e9; color: #ffffff; padding: 10px 18px; border-radius: 8px; font-weight: 600; }
        .status-label { font-size: 13px; color: #fbbf24; }
        .list-title { font-size: 14px; font-weight: 600; color: #cbd5e1; margin-bottom: 6px; }
        .photo-row { padding: 6px 10px; }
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
    login_card.append(&server_entry);
    login_card.append(&user_label);
    login_card.append(&user_entry);
    login_card.append(&pass_label);
    login_card.append(&pass_entry);
    login_card.append(&login_btn);
    login_card.append(&login_status);

    // ---------- 图库页 ----------
    let library = GtkBox::new(gtk::Orientation::Horizontal, 12);
    library.set_margin_top(16);
    library.set_margin_bottom(16);
    library.set_margin_start(16);
    library.set_margin_end(16);
    library.set_vexpand(true);
    library.set_hexpand(true);

    let dates_title = Label::new(Some("日期"));
    dates_title.add_css_class("list-title");
    let dates_box = GtkBox::new(gtk::Orientation::Vertical, 0);
    dates_box.append(&dates_title);
    let dates_list = ListBox::new();
    let dates_scroll = ScrolledWindow::builder()
        .child(&dates_list)
        .width_request(220)
        .vexpand(true)
        .build();
    dates_box.append(&dates_scroll);

    let photos_title = Label::new(Some("照片"));
    photos_title.add_css_class("list-title");
    let photos_box = GtkBox::new(gtk::Orientation::Vertical, 0);
    photos_box.append(&photos_title);
    let photos_list = ListBox::new();
    let photos_scroll = ScrolledWindow::builder()
        .child(&photos_list)
        .hexpand(true)
        .vexpand(true)
        .build();
    photos_box.append(&photos_scroll);

    library.append(&dates_box);
    library.append(&photos_box);

    // ---------- Stack：登录 ↔ 图库 ----------
    let stack = Stack::new();
    stack.add_named(&login_card, Some("login"));
    stack.add_named(&library, Some("library"));

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Hermitix Vision")
        .default_width(1100)
        .default_height(720)
        .child(&stack)
        .build();
    window.present();

    // ---------- 消息循环 ----------
    let (tx, rx) = async_channel::unbounded::<UiMsg>();
    let stack_tx = stack.clone();
    let dates_list_tx = dates_list.clone();
    let photos_list_tx = photos_list.clone();
    let login_status_rx = login_status.clone();
    glib::spawn_future_local(async move {
        while let Ok(msg) = rx.recv().await {
            match msg {
                UiMsg::Status(s) => {
                    login_status_rx.set_text(&s);
                }
                UiMsg::LoginFailed(s) => {
                    login_status_rx.set_text(&s);
                }
                UiMsg::LoggedIn { client: _client } => {
                    // VC-1 骨架：登录后暂存于闭包外尚无消费方，VC-3 起接入转换/批注
                    stack_tx.set_visible_child_name("library");
                }
                UiMsg::Library { dates, photos } => {
                    dates_list_tx.remove_all();
                    for d in &dates {
                        let row = Label::new(Some(d));
                        row.set_xalign(0.0);
                        row.set_margin_start(8);
                        let lb = ListBoxRow::new();
                        lb.set_child(Some(&row));
                        dates_list_tx.append(&lb);
                    }
                    photos_list_tx.remove_all();
                    for p in &photos {
                        let name = p
                            .object_key
                            .rsplit('/')
                            .next()
                            .unwrap_or(&p.object_key)
                            .to_string();
                        let date = p
                            .taken_at
                            .clone()
                            .unwrap_or_else(|| "未标注时间".to_string());
                        let row = Label::new(Some(&format!("{}  ·  {}  ·  {}", name, date,
                            p.format.clone().unwrap_or_default())));
                        row.set_xalign(0.0);
                        row.add_css_class("photo-row");
                        let lb = ListBoxRow::new();
                        lb.set_child(Some(&row));
                        photos_list_tx.append(&lb);
                    }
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
            let _ = tx_login.try_send(UiMsg::LoginFailed("地址/账号/密码均不能为空".into()));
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
                        let dates = client.dates().await.unwrap_or_default();
                        let photos = client.timeline(100).await.unwrap_or_default();
                        let _ = tx_w.try_send(UiMsg::LoggedIn { client });
                        let _ = tx_w.try_send(UiMsg::Library { dates, photos });
                    }
                    Err(e) => {
                        let _ = tx_w.try_send(UiMsg::LoginFailed(format!("登录失败：{}", e)));
                    }
                }
            });
        });
    });
}
