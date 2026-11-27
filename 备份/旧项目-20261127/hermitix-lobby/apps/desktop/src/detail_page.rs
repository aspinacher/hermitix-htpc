//! 游戏详情页（E9-T03）：标题、来源、游玩记录、启动。
use gtk::prelude::*;
use libadwaita as adw;

use crate::db_actor::DbActor;


#[derive(Debug, Clone)]
pub struct GameDetail {
    pub game_id: Option<String>,
    pub item_id: String,
    pub title: String,
    pub source_kind: String,
    pub source_display: String,
    pub play_count: i64,
    pub last_played: String,
    pub is_favorite: bool,
    pub cover_path: Option<String>,
}

pub fn open_detail(
    parent: &adw::ApplicationWindow,
    db: &Option<DbActor>,
    detail: GameDetail,
    on_launch: impl Fn(&str) + 'static,
) {
    let win = adw::Window::builder()
        .title(&detail.title)
        .transient_for(parent)
        .modal(true)
        .default_width(480)
        .default_height(480)
        .build();

    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 12);
    box_.set_margin_top(24);
    box_.set_margin_bottom(24);
    box_.set_margin_start(24);
    box_.set_margin_end(24);

    // 封面占位（E8 后可加载真实封面）
    let cover = gtk::Picture::new();
    cover.set_size_request(200, 300);
    cover.set_halign(gtk::Align::Center);
    if let Some(cp) = &detail.cover_path {
        if std::path::Path::new(cp).exists() {
            cover.set_filename(Some(cp));
        }
    }
    cover.set_size_request(200, 200);
    cover.set_halign(gtk::Align::Center);
    let cover_label = gtk::Label::new(Some(&detail.title));
    cover_label.add_css_class("title-2");
    let cover_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    cover_box.append(&cover_label);

    // 信息
    let info = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let src = gtk::Label::new(Some(&format!("来源：{}", if detail.source_display.is_empty() { &detail.source_kind } else { &detail.source_display })));
    src.set_halign(gtk::Align::Start);
    info.append(&src);

    let plays = gtk::Label::new(Some(&format!("游玩次数：{}", detail.play_count)));
    plays.set_halign(gtk::Align::Start);
    info.append(&plays);

    if !detail.last_played.is_empty() {
        let last = gtk::Label::new(Some(&format!("最近游玩：{}", detail.last_played)));
        last.set_halign(gtk::Align::Start);
        info.append(&last);
    }

    box_.append(&cover_box);
    // 收藏切换（有 game_id 才可收藏）
    if let Some(gid) = &detail.game_id {
        let fav_btn = gtk::Button::new();
        let set_label = |b: &gtk::Button, fav: bool| {
            b.set_label(if fav { "★ 已收藏（点击取消）" } else { "☆ 加入收藏" });
        };
        set_label(&fav_btn, detail.is_favorite);
        fav_btn.set_halign(gtk::Align::Start);
        let db_f = db.clone();
        let gid_f = gid.clone();
        let is_fav = detail.is_favorite;
        fav_btn.connect_clicked(move |btn| {
            let added = db_f.as_ref().map(|d| d.toggle_favorite(&gid_f)).unwrap_or(false);
            set_label(btn, added);
            let _ = is_fav;
        });
        box_.insert_child_after(&fav_btn, Some(&info));
    }

    box_.append(&info);

    // 目录中心 C3a/P3：资料编辑 + 上传到服务端（仅对有 game_id 的条目）
    if let Some(gid) = &detail.game_id {
        let act_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        act_row.set_halign(gtk::Align::Start);
        let edit_btn = gtk::Button::with_label("编辑资料");
        let upload_btn = gtk::Button::with_label("上传到服务端");
        upload_btn.set_tooltip_text(Some("把本条目资料推送到服务端目录（本地写入 + 同步队列，引擎数秒内推送）"));
        act_row.append(&edit_btn);
        act_row.append(&upload_btn);
        // 重新匹配（T-E8-07）：调服务端管理员 match API（ScreenScraper 代理）
        let rematch_btn = gtk::Button::with_label("重新匹配");
        rematch_btn.set_tooltip_text(Some("用 ScreenScraper 重新抓取元数据（需服务端配置凭据；未配置返回 503 引导）"));
        act_row.append(&rematch_btn);
        {
            let db_r = db.clone();
            let gid_r = gid.clone();
            let btn_r = rematch_btn.clone();
            let win_r = win.clone();
            rematch_btn.connect_clicked(move |_| {
                btn_r.set_sensitive(false);
                let db_c = db_r.clone();
                let gid_c = gid_r.clone();
                let btn_c = btn_r.clone();
                let win_c = win_r.clone();
                crate::run_bg(
                    move || -> Result<String, String> {
                        let d = db_c.as_ref().ok_or_else(|| String::from("数据库不可用"))?;
                        let base = d.get_setting("server_url").ok_or_else(|| String::from("未配置服务端地址"))?;
                        let token = hermit_platform::default_secret_store()
                            .get_secret("hermitix-lobby", "access_token")
                            .ok()
                            .flatten()
                            .filter(|t| !t.is_empty())
                            .ok_or_else(|| String::from("未登录"))?;
                        let url = format!(
                            "{}/api/admin/scrape/match?romName={}.nes&systemId=7",
                            base.trim_end_matches('/'),
                            urlencoding::encode(&gid_c)
                        );
                        let client = reqwest::blocking::Client::new();
                        let resp = client
                            .get(&url)
                            .header("Authorization", format!("Bearer {token}"))
                            .timeout(std::time::Duration::from_secs(30))
                            .send()
                            .map_err(|e| e.to_string())?;
                        let status = resp.status().as_u16();
                        let body = resp.text().map_err(|e| e.to_string())?;
                        if status == 200 {
                            Ok(String::from("匹配成功：元数据已更新（详见服务端缓存）"))
                        } else if status == 503 {
                            Err(String::from("ScreenScraper 未配置：请管理员在服务端设置 ssuser/sspassword 或 env"))
                        } else if status == 502 {
                            Err(String::from("抓取失败：凭据无效或触发限流，稍后重试"))
                        } else if status == 404 {
                            Err(String::from("ScreenScraper 无此游戏结果"))
                        } else {
                            Err(format!("HTTP {status}: {body}"))
                        }
                    },
                    move |result| {
                        btn_c.set_sensitive(true);
                        let msg = match result {
                            Ok(m) => m,
                            Err(e) => e,
                        };
                        let dlg = adw::MessageDialog::builder()
                            .transient_for(&win_c)
                            .modal(true)
                            .heading("重新匹配")
                            .body(&msg)
                            .build();
                        dlg.present();
                    },
                );
            });
        }
        box_.insert_child_after(&act_row, Some(&info));

        {
            let db_e = db.clone();
            let gid_e = gid.clone();
            let win_e = win.clone();
            edit_btn.connect_clicked(move |_| {
                open_profile_editor(&win_e, &db_e, &gid_e);
            });
        }
        {
            let db_u = db.clone();
            let gid_u = gid.clone();
            let up_btn_c = upload_btn.clone();
            upload_btn.connect_clicked(move |_| {
                up_btn_c.set_sensitive(false);
                up_btn_c.set_label("上传中…");
                let db_f = db_u.clone();
                let btn_f = up_btn_c.clone();
                let gid_run = gid_u.clone();
                crate::run_bg(
                    move || db_f.as_ref().map(|d| d.upload_game(&gid_run)).unwrap_or(Err(String::from("数据库不可用"))),
                    move |result| {
                        btn_f.set_sensitive(true);
                        btn_f.set_label("上传到服务端");
                        match result {
                            Ok(()) => btn_f.set_label("✓ 已入同步队列"),
                            Err(e) => btn_f.set_tooltip_text(Some(&format!("上传失败：{e}"))),
                        }
                    },
                );
            });
        }
    }

    // 标签（T-E9-04）：现有点 chip + 编辑弹窗（仅对有 game_id 的条目；ROM 无 game_id 不可标）
    let tag_head = gtk::Label::new(Some("标签"));
    tag_head.add_css_class("heading");
    tag_head.set_halign(gtk::Align::Start);
    let tag_chips = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    tag_chips.set_halign(gtk::Align::Start);
    let tag_empty = gtk::Label::new(Some("暂无标签"));
    tag_empty.add_css_class("caption");
    tag_chips.append(&tag_empty);
    box_.append(&tag_head);
    box_.append(&tag_chips);
    if let Some(gid) = &detail.game_id {
        let gid_owned = gid.clone();
        let edit_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        edit_row.set_halign(gtk::Align::Start);
        let tag_edit_btn = gtk::Button::with_label("编辑标签");
        edit_row.append(&tag_edit_btn);
        box_.append(&edit_row);
        {
            let db_t = db.clone();
            let gid_t = gid_owned.clone();
            let chips_c = tag_chips.clone();
            let empty_c = tag_empty.clone();
            crate::run_bg(
                move || db_t.as_ref().map(|d| d.tags_for_game(&gid_t)).unwrap_or_default(),
                move |rows| {
                    while let Some(ch) = chips_c.first_child() {
                        chips_c.remove(&ch);
                    }
                    if rows.is_empty() {
                        chips_c.append(&empty_c);
                        return;
                    }
                    for r in rows {
                        let chip = gtk::Label::new(Some(&r.name));
                        chip.add_css_class("card");
                        chip.set_margin_end(4);
                        chips_c.append(&chip);
                    }
                },
            );
        }
        {
            let db_e = db.clone();
            let gid_e = gid_owned.clone();
            let win_e = win.clone();
            let chips_e = tag_chips.clone();
            let empty_e = tag_empty.clone();
            tag_edit_btn.connect_clicked(move |_| {
                open_tag_editor(&win_e, &db_e, &gid_e, chips_e.clone(), empty_e.clone());
            });
        }
    }
    // 会话历史（E9-T03：play_sessions item 维度倒序；后台查库 → 主线程渲染）
    let sess_head = gtk::Label::new(Some("游玩记录"));
    sess_head.add_css_class("heading");
    sess_head.set_halign(gtk::Align::Start);
    let sess_list = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let sess_empty = gtk::Label::new(Some("暂无游玩记录"));
    sess_empty.add_css_class("caption");
    sess_list.append(&sess_empty);
    let sess_scroll = gtk::ScrolledWindow::builder()
        .child(&sess_list)
        .min_content_height(120)
        .vexpand(true)
        .build();
    box_.append(&sess_head);
    box_.append(&sess_scroll);
    {
        let db_s = db.clone();
        let item_s = detail.item_id.clone();
        let list_c = sess_list.clone();
        let empty_c = sess_empty.clone();
        crate::run_bg(
            move || db_s.as_ref().map(|d| d.list_sessions(&item_s, 20)).unwrap_or_default(),
            move |rows| {
                while let Some(ch) = list_c.first_child() {
                    list_c.remove(&ch);
                }
                if rows.is_empty() {
                    list_c.append(&empty_c);
                    return;
                }
                let total: i64 = rows.iter().map(|r| r.duration_secs).sum();
                let sum = gtk::Label::new(Some(&format!("共 {} 次 · 总时长 {}", rows.len(), fmt_secs(total))));
                sum.add_css_class("caption");
                sum.set_halign(gtk::Align::Start);
                list_c.append(&sum);
                for r in &rows {
                    let l = gtk::Label::new(Some(&format!("{} · {}", r.started_at, fmt_secs(r.duration_secs))));
                    l.set_halign(gtk::Align::Start);
                    l.add_css_class("caption");
                    list_c.append(&l);
                }
            },
        );
    }

    // 启动按钮
    let launch_btn = gtk::Button::with_label("启动");
    launch_btn.add_css_class("suggested-action");
    launch_btn.set_halign(gtk::Align::Center);
    let item_id = detail.item_id.clone();
    launch_btn.connect_clicked(move |_| {
        on_launch(&item_id);
    });
    box_.append(&launch_btn);
    // 打开目录（D9）：ROM 所在文件夹（文件管理器；无 ROM 的 Steam 条目提示）
    {
        let open_btn = gtk::Button::with_label("打开目录");
        open_btn.set_halign(gtk::Align::Center);
        let db_o = db.clone();
        let item_o = detail.item_id.clone();
        let src_kind = detail.source_kind.clone();
        let win_o = win.clone();
        open_btn.connect_clicked(move |_| {
            let item = item_o.clone();
            let win_c = win_o.clone();
            let kind = src_kind.clone();
            let db_i = db_o.clone();
            crate::run_bg(
                move || db_i.as_ref().and_then(|d| d.get_rom_path(&item)),
                move |rom: Option<String>| {
                    let dir = rom.as_ref().and_then(|p| std::path::Path::new(p).parent().map(|x| x.to_path_buf()));
                    match dir {
                        Some(d) if d.exists() => {
                            #[cfg(target_os = "windows")]
                            { let _ = std::process::Command::new("explorer").arg(&d).spawn(); }
                            #[cfg(not(target_os = "windows"))]
                            { let uri = gtk::gio::File::for_path(&d).uri(); let _ = gtk::show_uri(None::<&gtk::Window>, &uri, 0); }
                        }
                        _ => {
                            let dlg = adw::MessageDialog::builder()
                                .transient_for(&win_c).modal(true)
                                .heading("无本地目录").body(if kind == "steam" { "Steam 条目由 Steam 客户端管理，可从 Steam 库定位安装目录" } else { "该条目暂无本地 ROM 文件" })
                                .build();
                            dlg.present();
                        }
                    }
                },
            );
        });
        box_.append(&open_btn);
    }

    win.set_child(Some(&box_));
    win.present();
}
/// 标签编辑弹窗（T-E9-04）：勾选关联 + 新建 + 删除；保存即 set_game_tags 并刷新详情页 chips。
/// 改名/着色为后续增强（本版先解决「能打标签、能管理集合」）。
fn open_tag_editor(
    parent: &adw::Window,
    db: &Option<DbActor>,
    game_id: &str,
    chips: gtk::Box,
    empty: gtk::Label,
) {
    let win = adw::Window::builder()
        .title("编辑标签")
        .transient_for(parent)
        .modal(true)
        .default_width(420)
        .default_height(480)
        .build();
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 8);
    box_.set_margin_top(16);
    box_.set_margin_bottom(16);
    box_.set_margin_start(16);
    box_.set_margin_end(16);

    let list = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .min_content_height(220)
        .build();

    let new_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let name_e = gtk::Entry::new();
    name_e.set_hexpand(true);
    name_e.set_placeholder_text(Some("新标签名称"));
    let color_e = gtk::Entry::new();
    color_e.set_width_chars(9);
    color_e.set_placeholder_text(Some("#rrggbb"));
    let add_btn = gtk::Button::with_label("新建");
    new_row.append(&name_e);
    new_row.append(&color_e);
    new_row.append(&add_btn);

    let save_btn = gtk::Button::with_label("保存");
    save_btn.add_css_class("suggested-action");
    let status = gtk::Label::new(Some(""));
    status.add_css_class("caption");
    status.set_halign(gtk::Align::Start);
    box_.append(&scroll);
    box_.append(&new_row);
    box_.append(&save_btn);
    box_.append(&status);
    win.set_child(Some(&box_));

    // (tag_id, CheckButton) 勾选态；删除行时同步剔除
    let checks: std::rc::Rc<std::cell::RefCell<Vec<(String, gtk::CheckButton)>>> =
        std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));

    // 初次加载：全量标签 + 当前游戏已关联
    {
        let db_a = db.clone();
        let gid = String::from(game_id);
        let list_c = list.clone();
        let checks_c = checks.clone();
        let db_render = db_a.clone();
        let win_row = win.clone();
        crate::run_bg(
            move || {
                let all = db_a.as_ref().map(|d| d.list_tags()).unwrap_or_default();
                let sel: Vec<String> = db_a
                    .as_ref()
                    .map(|d| d.tags_for_game(&gid))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|t| t.id)
                    .collect();
                (all, sel)
            },
            move |(all, sel)| {
                while let Some(ch) = list_c.first_child() {
                    list_c.remove(&ch);
                }
                checks_c.borrow_mut().clear();
                for t in all {
                    append_tag_row(&list_c, &checks_c, &win_row, &t.id, &t.name, sel.contains(&t.id), db_render.clone());
                }
            },
        );
    }

    // 新建标签：upsert → 直接追加一行（默认勾选）
    {
        let db_n = db.clone();
        let list_n = list.clone();
        let checks_n = checks.clone();
        let name_c = name_e.clone();
        let color_c = color_e.clone();
        let status_c = status.clone();
        let win_add = win.clone();
        add_btn.connect_clicked(move |_| {
            let name = name_c.text().trim().to_string();
            if name.is_empty() {
                status_c.set_text("标签名称不能为空");
                return;
            }
            let color = {
                let c = color_c.text().trim().to_string();
                if c.is_empty() { None } else { Some(c) }
            };
            let db_f = db_n.clone();
            let list_f = list_n.clone();
            let checks_f = checks_n.clone();
            let status_f = status_c.clone();
            let db_render = db_f.clone();
            let name_set = name_c.clone();
            let color_set = color_c.clone();
            let win_row2 = win_add.clone();
            crate::run_bg(
                move || {
                    let id = db_f.as_ref().map(|d| d.upsert_tag(&name, color.as_deref())).unwrap_or_default();
                    (id, name)
                },
                move |(id, name)| {
                    if id.is_empty() {
                        status_f.set_text("新建失败");
                        return;
                    }
                    append_tag_row(&list_f, &checks_f, &win_row2, &id, &name, true, db_render.clone());
                    status_f.set_text("");
                    name_set.set_text("");
                    color_set.set_text("");
                },
            );
        });
    }

    // 保存：收集勾选 → set_game_tags → 刷新详情页 chips → 关闭
    {
        let db_s = db.clone();
        let gid = String::from(game_id);
        let checks_s = checks.clone();
        let win_s = win.clone();
        let chips_s = chips.clone();
        let empty_s = empty.clone();
        let status_s = status.clone();
        save_btn.connect_clicked(move |_| {
            let ids: Vec<String> = checks_s
                .borrow()
                .iter()
                .filter(|(_, cb)| cb.is_active())
                .map(|(id, _)| id.clone())
                .collect();
            let db_f = db_s.clone();
            let gid_f = gid.clone();
            let chips_f = chips_s.clone();
            let empty_f = empty_s.clone();
            let win_f = win_s.clone();
            let status_f = status_s.clone();
            crate::run_bg(
                move || {
                    if let Some(d) = db_f.as_ref() {
                        d.set_game_tags(&gid_f, &ids);
                        d.tags_for_game(&gid_f)
                    } else {
                        Vec::new()
                    }
                },
                move |rows| {
                    while let Some(ch) = chips_f.first_child() {
                        chips_f.remove(&ch);
                    }
                    if rows.is_empty() {
                        chips_f.append(&empty_f);
                    } else {
                        for r in rows {
                            let chip = gtk::Label::new(Some(&r.name));
                            chip.add_css_class("card");
                            chip.set_margin_end(4);
                            chips_f.append(&chip);
                        }
                    }
                    status_f.set_text("已保存");
                    win_f.destroy();
                },
            );
        });
    }

    win.present();
}

/// 弹窗内一行标签：勾选框 + 弹性占位 + 删除按钮。
fn append_tag_row(
    list: &gtk::Box,
    checks: &std::rc::Rc<std::cell::RefCell<Vec<(String, gtk::CheckButton)>>>,
    parent: &adw::Window,
    tag_id: &str,
    name: &str,
    active: bool,
    db: Option<DbActor>,
) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let cb = gtk::CheckButton::with_label(name);
    cb.set_active(active);
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    let del = gtk::Button::from_icon_name("user-trash-symbolic");
    del.set_tooltip_text(Some("删除标签"));
    del.add_css_class("flat");
    row.append(&cb);
    row.append(&spacer);
    let edit = gtk::Button::from_icon_name("document-edit-symbolic");
    edit.set_tooltip_text(Some("重命名 / 着色"));
    edit.add_css_class("flat");
    row.append(&edit);
    row.append(&del);
    list.append(&row);

    checks.borrow_mut().push((String::from(tag_id), cb.clone()));

    // 删除标签：后台软删 → 前台移除行并剔除勾选记录
    let row_c = row.clone();
    let tid = String::from(tag_id);
    let checks_c = checks.clone();
    let db_del = db.clone();
    del.connect_clicked(move |_| {
        let db_f = db_del.clone();
        let row_f = row_c.clone();
        let tid_f = tid.clone();
        let checks_f = checks_c.clone();
        let tid_render = tid_f.clone();
        crate::run_bg(
            move || {
                if let Some(d) = db_f.as_ref() {
                    d.delete_tag(&tid_f);
                }
            },
            move |_| {
                row_f.set_visible(false);
                checks_f.borrow_mut().retain(|(id, _)| id != &tid_render);
            },
        );
    });
    // 重命名/着色：小弹窗预填 → 保存 rename_tag → 更新行标签
    {
        let db_rn = db.clone();
        let tid_rn = String::from(tag_id);
        let name_rn = String::from(name);
        let cb_rn = cb.clone();
        let parent_rn = parent.clone();
        edit.connect_clicked(move |_| {
            open_rename_dialog(&parent_rn, &db_rn, &tid_rn, &name_rn, None, cb_rn.clone());
        });
    }
}
/// 秒数格式化为人类可读（45s / 12m30s / 2h05m）。
fn fmt_secs(secs: i64) -> String {
    if secs < 60 {
        return format!("{secs}s");
    }
    let m = secs / 60;
    if m < 60 {
        return format!("{}m{:02}s", m, secs % 60);
    }
    format!("{}h{:02}m", m / 60, m % 60)
}

/// 重命名/着色弹窗：预填当前名 → 保存 rename_tag → 成功后更新勾选行标签。
fn open_rename_dialog(
    parent: &adw::Window,
    db: &Option<DbActor>,
    tag_id: &str,
    name: &str,
    _color: Option<&str>,
    cb: gtk::CheckButton,
) {
    let win = adw::Window::builder()
        .title("重命名标签")
        .transient_for(parent)
        .modal(true)
        .default_width(380)
        .default_height(220)
        .build();
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 10);
    box_.set_margin_top(16);
    box_.set_margin_bottom(16);
    box_.set_margin_start(16);
    box_.set_margin_end(16);
    let name_e = gtk::Entry::new();
    name_e.set_text(name);
    name_e.set_hexpand(true);
    let color_e = gtk::Entry::new();
    color_e.set_width_chars(9);
    color_e.set_placeholder_text(Some("#rrggbb"));
    if let Some(c) = _color {
        color_e.set_text(c);
    }
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    row.append(&name_e);
    row.append(&color_e);
    let save_btn = gtk::Button::with_label("保存");
    save_btn.add_css_class("suggested-action");
    let status = gtk::Label::new(Some(""));
    status.add_css_class("caption");
    status.set_halign(gtk::Align::Start);
    box_.append(&row);
    box_.append(&save_btn);
    box_.append(&status);
    win.set_child(Some(&box_));
    {
        let db_s = db.clone();
        let tid = String::from(tag_id);
        let name_c = name_e.clone();
        let color_c = color_e.clone();
        let win_c = win.clone();
        let status_c = status.clone();
        let cb_c = cb.clone();
        save_btn.connect_clicked(move |_| {
            let new_name = name_c.text().trim().to_string();
            if new_name.is_empty() {
                status_c.set_text("名称不能为空");
                return;
            }
            let color = {
                let c = color_c.text().trim().to_string();
                if c.is_empty() { None } else { Some(c) }
            };
            let db_f = db_s.clone();
            let tid_f = tid.clone();
            let name_f = new_name.clone();
            let win_f = win_c.clone();
            let status_f = status_c.clone();
            let cb_f = cb_c.clone();
            status_f.set_text("保存中…");
            crate::run_bg(
                move || {
                    if let Some(d) = db_f.as_ref() {
                        d.rename_tag(&tid_f, &name_f, color.as_deref());
                    }
                    name_f
                },
                move |name_f| {
                    cb_f.set_label(Some(&name_f));
                    win_f.destroy();
                },
            );
        });
    }
    win.present();
}

/// 资料编辑弹窗（目录中心 C3a / P4）：标题/简介/发售日/封面URL/评分 → push_game_profile。
/// 保存 = 本地写入 + outbox 入队（版本 = 本地版本+1，服务端 LWW）；发售日非法由解析层置空。
fn open_profile_editor(
    parent: &adw::Window,
    db: &Option<DbActor>,
    game_id: &str,
) {
    let win = adw::Window::builder()
        .title("编辑资料")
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
    title_e.set_placeholder_text(Some("标题"));
    let summary_e = gtk::Entry::new();
    summary_e.set_placeholder_text(Some("简介"));
    let date_e = gtk::Entry::new();
    date_e.set_placeholder_text(Some("发售日 YYYY-MM-DD（非法将被置空）"));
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

    // 预填：后台读本地资料行
    {
        let db_p = db.clone();
        let gid = String::from(game_id);
        let title_c = title_e.clone();
        let summary_c = summary_e.clone();
        let date_c = date_e.clone();
        let cover_c = cover_e.clone();
        let rating_c = rating_e.clone();
        crate::run_bg(
            move || db_p.as_ref().and_then(|d| d.get_game_profile(&gid)),
            move |row| {
                let Some(p) = row else { return };
                title_c.set_text(&p.title);
                summary_c.set_text(p.summary.as_deref().unwrap_or(""));
                date_c.set_text(p.release_date.as_deref().unwrap_or(""));
                cover_c.set_text(p.cover_url.as_deref().unwrap_or(""));
                if let Some(r) = p.rating {
                    rating_c.set_text(&format!("{r}"));
                }
            },
        );
    }

    // 保存 → db.edit_game_profile（本地写入 + 入队）
    {
        let db_s = db.clone();
        let gid = String::from(game_id);
        let title_c = title_e.clone();
        let summary_c = summary_e.clone();
        let date_c = date_e.clone();
        let cover_c = cover_e.clone();
        let rating_c = rating_e.clone();
        let win_s = win.clone();
        let status_c = status.clone();
        save_btn.connect_clicked(move |_| {
            let title = title_c.text().trim().to_string();
            if title.is_empty() {
                status_c.set_text("标题不能为空");
                return;
            }
            let summary = { let v = summary_c.text().trim().to_string(); if v.is_empty() { None } else { Some(v) } };
            let release = { let v = date_c.text().trim().to_string(); if v.is_empty() { None } else { Some(v) } };
            let cover = { let v = cover_c.text().trim().to_string(); if v.is_empty() { None } else { Some(v) } };
            let rating = rating_c.text().trim().to_string();
            let rating = if rating.is_empty() { None } else { rating.parse::<f64>().ok() };
            let db_f = db_s.clone();
            let gid_f = gid.clone();
            let win_f = win_s.clone();
            let status_f = status_c.clone();
            status_c.set_text("保存中…");
            crate::run_bg(
                move || {
                    db_f
                        .as_ref()
                        .map(|d| d.edit_game_profile(&gid_f, &title, summary.as_deref(), release.as_deref(), cover.as_deref(), rating))
                        .unwrap_or(Err(String::from("数据库不可用")))
                },
                move |result| match result {
                    Ok(()) => {
                        status_f.set_text("已保存并入同步队列");
                        win_f.destroy();
                    }
                    Err(e) => status_f.set_text(&format!("保存失败：{e}")),
                },
            );
        });
    }
    win.present();
}