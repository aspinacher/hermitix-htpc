//! 管理员控制台页（B3）：用户表格 + 行内操作（切换角色 / 禁用启用 / 重置密码）。
//! 仅 role=admin 时构建入口；打开即 GET /api/admin/users 刷新（SPEC 第 4 节）。
use crate::db_actor::DbActor;
use gtk::prelude::*;
use libadwaita as adw;

/// 组装请求前提：服务端地址（db 设置）+ 访问令牌（keyring）。
fn admin_client(db: &Option<DbActor>) -> Result<(hermit_client::AuthClient, String), String> {
    let url = db
        .as_ref()
        .and_then(|d| d.get_setting("server_url"))
        .ok_or_else(|| String::from("未配置服务端地址"))?;
    let token = hermit_platform::default_secret_store()
        .get_secret("hermitix-lobby", "access_token")
        .ok()
        .flatten()
        .ok_or_else(|| String::from("未登录（无访问令牌）"))?;
    Ok((hermit_client::AuthClient::new(&url), token))
}

fn fetch_users(db: &Option<DbActor>) -> Result<Vec<hermit_client::admin::AdminUserRow>, String> {
    match admin_client(db) {
        Ok((client, token)) => hermit_client::admin::fetch_admin_users(&client, &token)
            .map_err(|e| e.to_string()),
        Err(e) => Err(e),
    }
}

/// 拉取用户列表并重绘表格（后台线程 → 主线程渲染）。
fn reload(
    table: &gtk::Grid,
    status: &gtk::Label,
    parent_win: &adw::ApplicationWindow,
    db: &Option<DbActor>,
    busy: &std::rc::Rc<std::cell::RefCell<bool>>,
) {
    status.set_text("加载中…");
    let db_f = db.clone();
    let table_c = table.clone();
    let status_c = status.clone();
    let win_c = parent_win.clone();
    let busy_r = busy.clone();
    let db_r = db.clone();
    crate::run_bg(
        move || fetch_users(&db_f),
        move |result| match result {
            Ok(users) => {
                status_c.set_text("");
                render(&table_c, &status_c, &win_c, &users, &db_r, &busy_r);
            }
            Err(e) => status_c.set_text(&format!("加载失败：{e}（需管理员登录）")),
        },
    );
}

/// 重绘用户表格（5 列：用户名/角色/状态/创建时间/操作）。
fn render(
    table: &gtk::Grid,
    status: &gtk::Label,
    parent_win: &adw::ApplicationWindow,
    users: &[hermit_client::admin::AdminUserRow],
    db: &Option<DbActor>,
    busy: &std::rc::Rc<std::cell::RefCell<bool>>,
) {
    while let Some(child) = table.first_child() {
        table.remove(&child);
    }
    let heads = ["用户名", "角色", "状态", "创建时间", "操作"];
    for (i, h) in heads.iter().enumerate() {
        let l = gtk::Label::new(Some(h));
        l.set_halign(gtk::Align::Start);
        l.add_css_class("heading");
        table.attach(&l, i as i32, 0, 1, 1);
    }
    for (r, u) in users.iter().enumerate() {
        let row = r as i32 + 1;
        let mk = |s: &str| {
            let l = gtk::Label::new(Some(s));
            l.set_halign(gtk::Align::Start);
            l.set_hexpand(true);
            l
        };
        let uname = mk(&u.username);
        let role_l = mk(&u.role);
        let state_l = mk(if u.disabled { "已禁用" } else { "正常" });
        let created = mk(&u.created_at);
        table.attach(&uname, 0, row, 1, 1);
        table.attach(&role_l, 1, row, 1, 1);
        table.attach(&state_l, 2, row, 1, 1);
        table.attach(&created, 3, row, 1, 1);
        let ops = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let role_btn =
            gtk::Button::with_label(if u.role == "admin" { "降为用户" } else { "升为管理员" });
        let dis_btn = gtk::Button::with_label(if u.disabled { "启用" } else { "禁用" });
        let reset_btn = gtk::Button::with_label("重置密码");
        ops.append(&role_btn);
        ops.append(&dis_btn);
        ops.append(&reset_btn);
        table.attach(&ops, 4, row, 1, 1);

        // 切换角色（自降级服务端 400 → 状态栏显示失败）
        {
            let busy_role = busy.clone();
            let role_btn_g = role_btn.clone();
            let db_c = db.clone();
            let status_c = status.clone();
            let table_c = table.clone();
            let win_c = parent_win.clone();
            let uid = u.id.clone();
            let new_role = if u.role == "admin" { "user" } else { "admin" };
            role_btn.connect_clicked(move |_| {
                // 页级提交互斥：提交期间忽略重复点击（服务端 400 兜底保留）
                if *busy_role.borrow() { return; }
                *busy_role.borrow_mut() = true;
                role_btn_g.set_sensitive(false);
                let db_c = db_c.clone();
                let status_c = status_c.clone();
                let table_c = table_c.clone();
                let win_c = win_c.clone();
                let uid = uid.clone();
                let new_role = new_role.to_string();
                status_c.set_text("提交中…");
                let db_f = db_c.clone();
                let busy_done = busy_role.clone();
                let role_btn_done = role_btn_g.clone();
                let db_r = db_c.clone();
                crate::run_bg(
                    move || match admin_client(&db_f) {
                        Ok((client, token)) => {
                            hermit_client::admin::set_role(&client, &token, &uid, &new_role)
                                .map(|_| ())
                                .map_err(|e| e.to_string())
                        }
                        Err(e) => Err(e),
                    },
                    move |result| match result {
                        Ok(()) => {
                            *busy_done.borrow_mut() = false; // 清位（ Ok 路径随后 reload 重绘按钮）
                            status_c.set_text("角色已更新");
                            reload(&table_c, &status_c, &win_c, &db_r, &busy_done);
                        }
                        Err(e) => {
                            *busy_done.borrow_mut() = false;
                            role_btn_done.set_sensitive(true); // 失败恢复可点
                            status_c.set_text(&format!("切换角色失败：{e}"));
                        }
                    },
                );
            });
        }
        // 禁用/启用（自禁用服务端 400）
        {
            let busy_dis = busy.clone();
            let dis_btn_g = dis_btn.clone();
            let db_c = db.clone();
            let status_c = status.clone();
            let table_c = table.clone();
            let win_c = parent_win.clone();
            let uid = u.id.clone();
            let disable = !u.disabled;
            dis_btn.connect_clicked(move |_| {
                if *busy_dis.borrow() { return; }
                *busy_dis.borrow_mut() = true;
                dis_btn_g.set_sensitive(false);
                let db_c = db_c.clone();
                let status_c = status_c.clone();
                let table_c = table_c.clone();
                let win_c = win_c.clone();
                let uid = uid.clone();
                status_c.set_text("提交中…");
                let busy_done = busy_dis.clone();
                let dis_btn_done = dis_btn_g.clone();
                let db_f = db_c.clone();
                let db_r = db_c.clone();
                crate::run_bg(
                    move || match admin_client(&db_f) {
                        Ok((client, token)) => {
                            hermit_client::admin::set_disabled(&client, &token, &uid, disable)
                                .map(|_| ())
                                .map_err(|e| e.to_string())
                        }
                        Err(e) => Err(e),
                    },
                    move |result| match result {
                        Ok(()) => {
                            *busy_done.borrow_mut() = false;
                            status_c.set_text(if disable { "已禁用（刷新令牌已吊销）" } else { "已启用" });
                            reload(&table_c, &status_c, &win_c, &db_r, &busy_done);
                        }
                        Err(e) => {
                            *busy_done.borrow_mut() = false;
                            dis_btn_done.set_sensitive(true);
                            status_c.set_text(&format!("操作失败：{e}"));
                        }
                    },
                );
            });
        }
        // 重置密码：成功后弹窗明文展示临时密码（仅此一次）
        {
            let busy_reset = busy.clone();
            let reset_btn_g = reset_btn.clone();
            let db_c = db.clone();
            let status_c = status.clone();
            let win_c = parent_win.clone();
            let uid = u.id.clone();
            let uname = u.username.clone();
            reset_btn.connect_clicked(move |_| {
                if *busy_reset.borrow() { return; }
                *busy_reset.borrow_mut() = true;
                reset_btn_g.set_sensitive(false);
                let db_c = db_c.clone();
                let status_c = status_c.clone();
                let win_c = win_c.clone();
                let uid = uid.clone();
                let uname = uname.clone();
                status_c.set_text("重置中…");
                let busy_done = busy_reset.clone();
                let reset_btn_done = reset_btn_g.clone();
                crate::run_bg(
                    move || match admin_client(&db_c) {
                        Ok((client, token)) => {
                            hermit_client::admin::reset_password(&client, &token, &uid)
                                .map_err(|e| e.to_string())
                        }
                        Err(e) => Err(e),
                    },
                    move |result| match result {
                        Ok(t) => {
                            *busy_done.borrow_mut() = false;
                            reset_btn_done.set_sensitive(true);
                            status_c.set_text("");
                            show_temp_password(&win_c, &uname, &t.temp_password);
                        }
                        Err(e) => {
                            *busy_done.borrow_mut() = false;
                            reset_btn_done.set_sensitive(true);
                            status_c.set_text(&format!("重置密码失败：{e}"));
                        }
                    },
                );
            });
        }
    }
}

/// 重置密码结果弹窗：明文展示 tempPassword，提示仅此一次。
fn show_temp_password(parent: &adw::ApplicationWindow, username: &str, temp: &str) {
    let win = adw::Window::builder()
        .title("临时密码")
        .transient_for(parent)
        .modal(true)
        .default_width(440)
        .build();
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 12);
    box_.set_margin_top(20);
    box_.set_margin_bottom(20);
    box_.set_margin_start(20);
    box_.set_margin_end(20);
    let head = gtk::Label::new(Some(&format!("用户 {username} 的临时密码")));
    head.add_css_class("heading");
    let pw = gtk::Label::new(Some(temp));
    pw.add_css_class("monospace");
    pw.set_selectable(true);
    pw.set_halign(gtk::Align::Center);
    let hint = gtk::Label::new(Some(
        "仅此一次展示，请立即复制保存；下次登录请使用该临时密码。",
    ));
    hint.add_css_class("caption");
    hint.set_wrap(true);
    let ok = gtk::Button::with_label("我已保存");
    ok.add_css_class("suggested-action");
    box_.append(&head);
    box_.append(&pw);
    box_.append(&hint);
    box_.append(&ok);
    win.set_child(Some(&box_));
    {
        let win_c = win.clone();
        ok.connect_clicked(move |_| win_c.destroy());
    }
    win.present();
}

/// 构建管理员页并挂到 stack（页名 "admin"）；返回库页 header 的盾牌入口按钮。
/// 非 admin 角色返回 None（不建页、不显示入口）。
pub fn build(
    parent: &adw::ApplicationWindow,
    db: &Option<DbActor>,
    stack: &libadwaita::NavigationView,
) -> Option<gtk::Button> {
    let role = db
        .as_ref()
        .and_then(|d| d.get_setting("role"))
        .unwrap_or_default();
    if !hermit_client::admin::is_admin_role(&role) {
        return None;
    }

    // 页级提交互斥：任一操作提交期间屏蔽其余操作（防重复提交；服务端 400 兜底保留）
    let busy = std::rc::Rc::new(std::cell::RefCell::new(false));

let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let header = gtk::HeaderBar::new();
    let title = gtk::Label::new(Some("管理员控制台"));
    header.set_title_widget(Some(&title));
    let back_btn = gtk::Button::new();
    back_btn.set_icon_name("go-previous-symbolic");
    header.pack_start(&back_btn);
    let refresh_btn = gtk::Button::new();
    refresh_btn.set_icon_name("view-refresh-symbolic");
    header.pack_end(&refresh_btn);

    let status = gtk::Label::new(Some(""));
    status.add_css_class("caption");
    status.set_halign(gtk::Align::Start);
    status.set_margin_top(8);
    status.set_margin_start(16);
    status.set_margin_end(16);
    status.set_wrap(true);

    let table = gtk::Grid::new();
    table.set_margin_top(12);
    table.set_margin_bottom(12);
    table.set_margin_start(16);
    table.set_margin_end(16);
    table.set_row_spacing(6);
    table.set_column_spacing(10);

    let users_scroll = gtk::ScrolledWindow::builder()
        .child(&table)
        .vexpand(true)
        .hexpand(true)
        .build();
    let users_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    users_page.append(&users_scroll);

    // 目录中心 C3d：游戏目录区（列表/搜索/新建/编辑/批量导入）
    let cat_controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    cat_controls.set_margin_top(12);
    cat_controls.set_margin_start(16);
    cat_controls.set_margin_end(16);
    let cat_search = gtk::SearchEntry::new();
    cat_search.set_placeholder_text(Some("搜索标题…"));
    cat_search.set_hexpand(true);
    let cat_new_btn = gtk::Button::with_label("新建");
    let cat_import_btn = gtk::Button::with_label("批量导入");
    cat_controls.append(&cat_search);
    cat_controls.append(&cat_new_btn);
    cat_controls.append(&cat_import_btn);
    let cat_table = gtk::Grid::new();
    cat_table.set_margin_top(12);
    cat_table.set_margin_bottom(12);
    cat_table.set_margin_start(16);
    cat_table.set_margin_end(16);
    cat_table.set_row_spacing(6);
    cat_table.set_column_spacing(10);
    let cat_scroll = gtk::ScrolledWindow::builder()
        .child(&cat_table)
        .vexpand(true)
        .hexpand(true)
        .build();
    let cat_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    cat_page.append(&cat_controls);
    cat_page.append(&cat_scroll);

    let sub_stack = gtk::Stack::new();
    sub_stack.add_named(&users_page, Some("users"));
    sub_stack.add_named(&cat_page, Some("catalog"));
    let switcher = gtk::StackSwitcher::new();
    switcher.set_stack(Some(&sub_stack));
    switcher.set_halign(gtk::Align::Center);
    switcher.set_margin_top(6);

    box_.append(&header);
    box_.append(&switcher);
    box_.append(&status);
    box_.append(&sub_stack);
    let page_admin = adw::NavigationPage::new(&box_, "管理员控制台");
    stack.add(&page_admin);
    let page_admin_c = page_admin.clone();

    {
        let stack_b = stack.clone();
        back_btn.connect_clicked(move |_| {
            stack_b.pop_to_page(&page_admin_c);
        });
    }
    {
        let table_r = table.clone();
        let status_r = status.clone();
        let win_r = parent.clone();
        let db_r = db.clone();
        let busy_r = busy.clone();
        let sub_stack_r = sub_stack.clone();
        let cat_table_r = cat_table.clone();
        let cat_search_r = cat_search.clone();
        refresh_btn.connect_clicked(move |_| {
            if sub_stack_r.visible_child_name().map(|n| n == "catalog").unwrap_or(false) {
                reload_games(&cat_table_r, &status_r, &win_r, &db_r, &cat_search_r);
            } else {
                reload(&table_r, &status_r, &win_r, &db_r, &busy_r);
            }
        });
    }

    let shield = gtk::Button::new();
    shield.set_icon_name("security-high-symbolic");
    shield.set_tooltip_text(Some("管理员控制台"));
    {
        let stack_c = stack.clone();
        let table_c = table.clone();
        let status_c = status.clone();
        let win_c = parent.clone();
        let db_c = db.clone();
        let busy_c = busy.clone();
        let sub_stack_c = sub_stack.clone();
        let cat_table_c = cat_table.clone();
        let cat_search_c = cat_search.clone();
        shield.connect_clicked(move |_| {
            stack_c.push(&page_admin);
            sub_stack_c.set_visible_child_name("users");
            reload(&table_c, &status_c, &win_c, &db_c, &busy_c);
            reload_games(&cat_table_c, &status_c, &win_c, &db_c, &cat_search_c);
        });
    }
    // 目录区控件接线（C3d）
    {
        let cat_table_n = cat_table.clone();
        let status_n = status.clone();
        let win_n = parent.clone();
        let db_n = db.clone();
        let search_n = cat_search.clone();
        cat_new_btn.connect_clicked(move |_| {
            open_game_editor(&win_n, &db_n, &cat_table_n, &status_n, &search_n, None);
        });
    }
    {
        let cat_table_i = cat_table.clone();
        let status_i = status.clone();
        let win_i = parent.clone();
        let db_i = db.clone();
        let search_i = cat_search.clone();
        cat_import_btn.connect_clicked(move |_| {
            open_import_dialog(&win_i, &db_i, &cat_table_i, &status_i, &search_i);
        });
    }
    {
        let cat_table_s = cat_table.clone();
        let status_s = status.clone();
        let win_s = parent.clone();
        let db_s = db.clone();
        cat_search.connect_activate(move |entry| {
            reload_games(&cat_table_s, &status_s, &win_s, &db_s, entry);
        });
    }
    // 首次切入目录页即加载
    {
        let cat_table_v = cat_table.clone();
        let status_v = status.clone();
        let win_v = parent.clone();
        let db_v = db.clone();
        let search_v = cat_search.clone();
        sub_stack.connect_visible_child_notify(move |st| {
            if st.visible_child_name().map(|n| n == "catalog").unwrap_or(false) {
                reload_games(&cat_table_v, &status_v, &win_v, &db_v, &search_v);
            }
        });
    }

    Some(shield)
}

// ===== 游戏目录区（目录中心 C3d / C1d API 对接）=====

fn fetch_games(db: &Option<DbActor>, q: &str) -> Result<Vec<hermit_client::admin::AdminGameRow>, String> {
    match admin_client(db) {
        Ok((client, token)) => hermit_client::admin::fetch_admin_games(&client, &token, q).map_err(|e| e.to_string()),
        Err(e) => Err(e),
    }
}

/// 拉取目录并重绘（后台线程 → 主线程渲染）。search 传当前搜索框。
fn reload_games(
    table: &gtk::Grid,
    status: &gtk::Label,
    parent_win: &adw::ApplicationWindow,
    db: &Option<DbActor>,
    search: &gtk::SearchEntry,
) {
    status.set_text("目录加载中…");
    let q = search.text().to_string();
    let db_f = db.clone();
    let table_c = table.clone();
    let status_c = status.clone();
    let win_c = parent_win.clone();
    let search_c = search.clone();
    let db_r = db_f.clone();
    crate::run_bg(
        move || fetch_games(&db_f, &q),
        move |result| match result {
            Ok(rows) => {
                status_c.set_text("");
                render_games(&table_c, &status_c, &win_c, &rows, &db_r, &search_c);
            }
            Err(e) => status_c.set_text(&format!("目录加载失败：{e}（需管理员登录）")),
        },
    );
}

/// 重绘目录表格（5 列：标题/评分/发售日/版本/操作）。
fn render_games(
    table: &gtk::Grid,
    status: &gtk::Label,
    parent_win: &adw::ApplicationWindow,
    rows: &[hermit_client::admin::AdminGameRow],
    db: &Option<DbActor>,
    search: &gtk::SearchEntry,
) {
    while let Some(child) = table.first_child() {
        table.remove(&child);
    }
    if rows.is_empty() {
        let empty = gtk::Label::new(Some("目录为空（或无匹配）— 点击「新建」或「批量导入」"));
        empty.add_css_class("caption");
        table.attach(&empty, 0, 0, 5, 1);
        return;
    }
    let heads = ["标题", "评分", "发售日", "版本", "操作"];
    for (i, h) in heads.iter().enumerate() {
        let l = gtk::Label::new(Some(h));
        l.set_halign(gtk::Align::Start);
        l.add_css_class("heading");
        table.attach(&l, i as i32, 0, 1, 1);
    }
    for (r, g) in rows.iter().enumerate() {
        let row = r as i32 + 1;
        let mk = |s: &str| {
            let l = gtk::Label::new(Some(s));
            l.set_halign(gtk::Align::Start);
            l.set_hexpand(true);
            l
        };
        let title = mk(&g.title);
        let rating = mk(&g.rating.map(|v| format!("{v}")).unwrap_or_default());
        let rd = mk(g.release_date.as_deref().unwrap_or(""));
        let ver = mk(&g.version.to_string());
        table.attach(&title, 0, row, 1, 1);
        table.attach(&rating, 1, row, 1, 1);
        table.attach(&rd, 2, row, 1, 1);
        table.attach(&ver, 3, row, 1, 1);
        let edit_btn = gtk::Button::with_label("编辑");
        table.attach(&edit_btn, 4, row, 1, 1);
        let db_e = db.clone();
        let g_e = g.clone();
        let win_e = parent_win.clone();
        let table_e = table.clone();
        let status_e = status.clone();
        let search_e = search.clone();
        edit_btn.connect_clicked(move |_| {
            open_game_editor(&win_e, &db_e, &table_e, &status_e, &search_e, Some(g_e.clone()));
        });
    }
}

/// 新建/编辑目录条目弹窗（复用 P4 字段）。
fn open_game_editor(
    parent: &adw::ApplicationWindow,
    db: &Option<DbActor>,
    table: &gtk::Grid,
    page_status: &gtk::Label,
    search: &gtk::SearchEntry,
    existing: Option<hermit_client::admin::AdminGameRow>,
) {
    let win = adw::Window::builder()
        .title(if existing.is_some() { "编辑目录条目" } else { "新建目录条目" })
        .transient_for(parent)
        .modal(true)
        .default_width(460)
        .default_height(420)
        .build();
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 8);
    box_.set_margin_top(16);
    box_.set_margin_bottom(16);
    box_.set_margin_start(16);
    box_.set_margin_end(16);
    let mk_label = |s: &str| {
        let l = gtk::Label::new(Some(s));
        l.set_halign(gtk::Align::Start);
        l.add_css_class("caption");
        l
    };
    let title_e = gtk::Entry::new();
    title_e.set_placeholder_text(Some("标题（必填）"));
    let summary_e = gtk::Entry::new();
    summary_e.set_placeholder_text(Some("简介"));
    let date_e = gtk::Entry::new();
    date_e.set_placeholder_text(Some("发售日 YYYY-MM-DD（空/非法置空）"));
    let cover_e = gtk::Entry::new();
    cover_e.set_placeholder_text(Some("封面 URL"));
    let rating_e = gtk::Entry::new();
    rating_e.set_placeholder_text(Some("评分 0-10（可空）"));
    let save_btn = gtk::Button::with_label("保存");
    save_btn.add_css_class("suggested-action");
    let status = gtk::Label::new(Some(""));
    status.add_css_class("caption");
    status.set_halign(gtk::Align::Start);
    status.set_wrap(true);
    box_.append(&mk_label("标题"));
    box_.append(&title_e);
    box_.append(&mk_label("简介"));
    box_.append(&summary_e);
    box_.append(&mk_label("发售日"));
    box_.append(&date_e);
    box_.append(&mk_label("封面 URL"));
    box_.append(&cover_e);
    box_.append(&mk_label("评分"));
    box_.append(&rating_e);
    box_.append(&save_btn);
    box_.append(&status);
    win.set_child(Some(&box_));

    if let Some(g) = &existing {
        title_e.set_text(&g.title);
        summary_e.set_text(g.summary.as_deref().unwrap_or(""));
        date_e.set_text(g.release_date.as_deref().unwrap_or(""));
        cover_e.set_text(g.cover_url.as_deref().unwrap_or(""));
        if let Some(r) = g.rating {
            rating_e.set_text(&format!("{r}"));
        }
    }

    {
        let db_s = db.clone();
        let existing_s = existing.clone();
        let title_c = title_e.clone();
        let summary_c = summary_e.clone();
        let date_c = date_e.clone();
        let cover_c = cover_e.clone();
        let rating_c = rating_e.clone();
        let win_s = win.clone();
        let status_s = status.clone();
        let page_status_c = page_status.clone();
        let table_c = table.clone();
        let search_c = search.clone();
        let win_p = parent.clone();
        save_btn.connect_clicked(move |_| {
            let title = title_c.text().trim().to_string();
            if title.is_empty() {
                status_s.set_text("标题不能为空");
                return;
            }
            let body = hermit_client::admin::GameUpsert {
                title,
                summary: { let v = summary_c.text().trim().to_string(); if v.is_empty() { None } else { Some(v) } },
                release_date: { let v = date_c.text().trim().to_string(); if v.is_empty() { None } else { Some(v) } },
                cover_url: { let v = cover_c.text().trim().to_string(); if v.is_empty() { None } else { Some(v) } },
                rating: rating_c.text().trim().parse::<f64>().ok(),
            };
            let db_f = db_s.clone();
            let existing_f = existing_s.clone();
            let win_f = win_s.clone();
            let status_f = status_s.clone();
            let page_status_f = page_status_c.clone();
            let table_f = table_c.clone();
            let search_f = search_c.clone();
            status_s.set_text("提交中…");
            let win_p2 = win_p.clone();
            let db_r = db_f.clone();
            crate::run_bg(
                move || match admin_client(&db_f) {
                    Ok((client, token)) => {
                        let r = match &existing_f {
                            Some(g) => hermit_client::admin::update_game(&client, &token, &g.id, &body),
                            None => hermit_client::admin::create_game(&client, &token, &body),
                        };
                        r.map(|_| ()).map_err(|e| e.to_string())
                    }
                    Err(e) => Err(e),
                },
                move |result| match result {
                    Ok(()) => {
                        page_status_f.set_text("目录已更新（客户端将经同步拉取）");
                        win_f.destroy();
                        reload_games(&table_f, &page_status_f, &win_p2, &db_r, &search_f);
                    }
                    Err(e) => status_f.set_text(&format!("保存失败：{e}")),
                },
            );
        });
    }
    win.present();
}

/// 批量导入弹窗：多行文本（每行 标题,简介,发售日,封面URL）→ hermit-core 解析 → POST :batch。
fn open_import_dialog(
    parent: &adw::ApplicationWindow,
    db: &Option<DbActor>,
    table: &gtk::Grid,
    page_status: &gtk::Label,
    search: &gtk::SearchEntry,
) {
    let win = adw::Window::builder()
        .title("批量导入目录")
        .transient_for(parent)
        .modal(true)
        .default_width(560)
        .default_height(460)
        .build();
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 8);
    box_.set_margin_top(16);
    box_.set_margin_bottom(16);
    box_.set_margin_start(16);
    box_.set_margin_end(16);
    let hint = gtk::Label::new(Some("每行一条：标题,简介,发售日(YYYY-MM-DD),封面URL —— 支持双引号包裹；空行跳过；发售日非法自动置空。"));
    hint.set_wrap(true);
    hint.set_halign(gtk::Align::Start);
    hint.add_css_class("caption");
    let text = gtk::TextView::new();
    text.set_hexpand(true);
    text.set_vexpand(true);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&text)
        .vexpand(true)
        .min_content_height(220)
        .build();
    let preview = gtk::Label::new(Some("解析预览：0 条"));
    preview.add_css_class("caption");
    preview.set_halign(gtk::Align::Start);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let import_btn = gtk::Button::with_label("导入");
    import_btn.add_css_class("suggested-action");
    let status = gtk::Label::new(Some(""));
    status.add_css_class("caption");
    status.set_halign(gtk::Align::Start);
    status.set_wrap(true);
    row.append(&import_btn);
    row.append(&status);
    box_.append(&hint);
    box_.append(&scroll);
    box_.append(&preview);
    box_.append(&row);
    win.set_child(Some(&box_));

    // 实时解析预览
    {
        let buf = text.buffer();
        let preview_c = preview.clone();
        buf.connect_changed(move |b| {
            let text_v = b.text(&b.start_iter(), &b.end_iter(), false).to_string();
            let n = hermit_core::catalog::parse_catalog_lines(&text_v).len();
            preview_c.set_text(&format!("解析预览：{n} 条"));
        });
    }

    {
        let db_i = db.clone();
        let text_c = text.clone();
        let win_i = win.clone();
        let status_i = status.clone();
        let page_status_i = page_status.clone();
        let table_i = table.clone();
        let search_i = search.clone();
        let win_p = parent.clone();
        import_btn.connect_clicked(move |_| {
            let buf = text_c.buffer();
            let raw = buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string();
            let parsed = hermit_core::catalog::parse_catalog_lines(&raw);
            if parsed.is_empty() {
                status_i.set_text("无可导入行");
                return;
            }
            let rows: Vec<hermit_client::admin::GameUpsert> = parsed
                .into_iter()
                .map(|r| hermit_client::admin::GameUpsert {
                    title: r.title,
                    summary: if r.summary.is_empty() { None } else { Some(r.summary) },
                    release_date: if r.release_date.is_empty() { None } else { Some(r.release_date) },
                    cover_url: if r.cover_url.is_empty() { None } else { Some(r.cover_url) },
                    rating: None,
                })
                .collect();
            let db_f = db_i.clone();
            let win_f = win_i.clone();
            let status_f = status_i.clone();
            let page_status_f = page_status_i.clone();
            let table_f = table_i.clone();
            let search_f = search_i.clone();
            status_i.set_text("导入中…");
            let win_p2 = win_p.clone();
            let db_r = db_f.clone();
            crate::run_bg(
                move || match admin_client(&db_f) {
                    Ok((client, token)) => hermit_client::admin::import_games(&client, &token, &rows).map_err(|e| e.to_string()),
                    Err(e) => Err(e),
                },
                move |result| match result {
                    Ok(r) => {
                        page_status_f.set_text(&format!("导入完成：成功 {} 跳过 {}", r.imported, r.skipped));
                        status_f.set_text(&format!("成功 {} 跳过 {}", r.imported, r.skipped));
                        win_f.destroy();
                        reload_games(&table_f, &page_status_f, &win_p2, &db_r, &search_f);
                    }
                    Err(e) => status_f.set_text(&format!("导入失败：{e}")),
                },
            );
        });
    }
    win.present();
}