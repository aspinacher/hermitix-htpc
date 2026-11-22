//! hermitix-lobby 桌面客户端：登录、设置、搜索、扫描（E4/E5）、冲突中心（E3）。
#![windows_subsystem = "windows"] // release 无控制台黑窗（双窗口根因）
use gtk::prelude::*;
use libadwaita as adw;

mod admin_page;
mod db_actor;
mod register_page;
mod sources_dialog;
mod detail_page;
mod games_page;
mod log;
mod recent_page;
mod stats_page;
mod theme;

enum UiScanEvent {
    Progress(usize, usize),
    Done(Result<hermit_db::library::AppliedScan, String>),
}

fn main() -> adw::glib::ExitCode {
    log::init(); // 最早：GLib 写入器换文件落盘 + panic hook（GUI 下 stderr fd 无效）
    // 单实例锁（加固）：独占锁文件写入 PID；被占用时读持有者 PID 判断存活，
    // 存活 → 弹窗提示退出；已死（陈旧锁，如上次被强杀）→ 自动接管。
    {
        let lock_path = std::env::temp_dir().join("hermitix-lobby.lock");
        #[cfg(windows)]
        {
            use std::io::Write;
            use std::os::windows::fs::OpenOptionsExt;
            #[link(name = "kernel32")]
            extern "system" {
                fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
                fn MessageBoxW(hwnd: *mut std::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
            }
            fn pid_alive(pid: u32) -> bool {
                unsafe { !OpenProcess(0x1000, 0, pid).is_null() } // PROCESS_QUERY_LIMITED_INFORMATION
            }
            fn already_running_summon() {
                // B3 增强：唤起已运行实例主窗（恢复+前置）；失败回退提示框
                #[link(name = "user32")]                extern "system" {
                    fn FindWindowW(cls: *const u16, title: *const u16) -> *mut std::ffi::c_void;
                    fn ShowWindow(h: *mut std::ffi::c_void, cmd: i32) -> i32;
                    fn SetForegroundWindow(h: *mut std::ffi::c_void) -> i32;
                }
                unsafe {
                    let mut title: Vec<u16> = "Hermitix Lobby".encode_utf16().collect();
                    title.push(0); // NUL 终止
                    let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
                    if !hwnd.is_null() {
                        ShowWindow(hwnd, 9); // SW_RESTORE
                        SetForegroundWindow(hwnd);
                        return;
                    }
                }
                already_running_msg();
            }
            fn already_running_msg() {
                let msg: Vec<u16> = "hermitix-lobby 已在运行\0".encode_utf16().collect();
                let cap: Vec<u16> = "提示\0".encode_utf16().collect();
                unsafe { MessageBoxW(std::ptr::null_mut(), msg.as_ptr(), cap.as_ptr(), 0x40) };
            }
            let try_open = || {
                std::fs::OpenOptions::new()
                    .create(true).write(true).read(true)
                    .share_mode(0) // 独占
                    .open(&lock_path)
            };
            let mut lock = match try_open() {
                Ok(f) => f,
                Err(_) => {
                    let holder_alive = std::fs::read_to_string(&lock_path).ok()
                        .and_then(|s| s.trim().parse::<u32>().ok())
                        .map(pid_alive)
                        .unwrap_or(true);
                    if holder_alive {
                        already_running_summon();
                        return adw::glib::ExitCode::SUCCESS;
                    }
                    let _ = std::fs::remove_file(&lock_path);
                    match try_open() {
                        Ok(f) => f,
                        Err(_) => { already_running_summon(); return adw::glib::ExitCode::SUCCESS; }
                    }
                }
            };
            let _ = lock.write_all(std::process::id().to_string().as_bytes());
            std::mem::forget(lock);
        }
    }
    let app = adw::Application::builder()
        .application_id("com.bb_docs.Desktop")
        .build();
    app.connect_activate(build_ui);
    app.run()
}
/// 后台线程执行 f，结果经主循环轮询回传。
fn run_bg<T, F, G>(f: F, on_done: G)
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    G: FnOnce(T) + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel::<T>();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    let mut on_done = Some(on_done);
    glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
        match rx.try_recv() {
            Ok(v) => {
                if let Some(g) = on_done.take() {
                    g(v);
                }
                glib::ControlFlow::Break
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        }
    });
}

fn default_db_path() -> String {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| String::from("."));
    let dir = std::path::Path::new(&base).join("hermitix-lobby");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("hermit.db").to_string_lossy().to_string()
}

/// B6 主题应用（adw::StyleManager：跟随系统/浅色/深色）。
fn apply_theme(v: &str) {
    let sm = adw::StyleManager::default();
    sm.set_color_scheme(match v {
        "light" => adw::ColorScheme::ForceLight,
        "dark" => adw::ColorScheme::ForceDark,
        _ => adw::ColorScheme::Default,
    });
}

fn refresh_sources(label: &gtk::Label, db: &Option<db_actor::DbActor>) {
    let rows = db.as_ref().map(|d| d.list_sources()).unwrap_or_default();
    if rows.is_empty() {
        label.set_text("库来源：（无）");
    } else {
        let names: Vec<String> = rows.iter().map(|r| r.display_name.clone()).collect();
        label.set_text(&format!("库来源（{}）：{}", rows.len(), names.join("、")));
    }
}

fn open_search(window: &adw::ApplicationWindow) {
    let win = adw::Window::builder()
        .title("搜索游戏")
        .transient_for(window)
        .modal(true)
        .default_width(520)
        .default_height(400)
        .build();
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 8);
    box_.set_margin_top(12);
    box_.set_margin_bottom(12);
    box_.set_margin_start(12);
    box_.set_margin_end(12);
    let entry = gtk::SearchEntry::new();
    let empty = gtk::Label::new(Some("暂无结果 — 游戏库扫描（E5）后可用"));
    empty.set_valign(gtk::Align::Center);
    empty.set_vexpand(true);
    box_.append(&entry);
    box_.append(&empty);
    win.set_child(Some(&box_));
    win.present();
}

fn open_conflict_center(
    parent: &adw::ApplicationWindow,
    db: Option<db_actor::DbActor>,
    engine: hermit_sync::SyncEngine,
) {
    let win = adw::Window::builder()
        .title("冲突中心")
        .transient_for(parent)
        .modal(true)
        .default_width(640)
        .default_height(480)
        .build();
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 8);
    box_.set_margin_top(12);
    box_.set_margin_bottom(12);
    box_.set_margin_start(12);
    box_.set_margin_end(12);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let empty = gtk::Label::new(Some("没有待解决的冲突"));
    list.append(&empty);
    box_.append(&list);
    win.set_child(Some(&box_));

    let db_c = db.clone();
    let list_c = list.clone();
    let empty_c = empty.clone();
    let engine_c = engine.clone();
    run_bg(
        move || db.as_ref().map(|d| d.list_conflicts()).unwrap_or_default(),
        move |rows| {
            while let Some(child) = list_c.first_child() {
                list_c.remove(&child);
            }
            if rows.is_empty() {
                empty_c.set_visible(true);
                list_c.append(&empty);
                return;
            }
            empty_c.set_visible(false);
            for row in rows {
                let row_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
                row_box.add_css_class("card");
                row_box.set_margin_bottom(8);
                let label = gtk::Label::new(Some(&format!(
                    "{} · {}\n{}",
                    row.entity, row.entity_id, row.created_at
                )));
                label.set_halign(gtk::Align::Start);
                label.set_wrap(true);
                let btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                let keep_server = gtk::Button::with_label("采用服务端");
                let keep_local = gtk::Button::with_label("保留本地（强制覆盖）");
                btns.append(&keep_server);
                btns.append(&keep_local);
                row_box.append(&label);
                row_box.append(&btns);
                list_c.append(&row_box);

                let db_del = db_c.clone();
                let engine_del = engine_c.clone();
                let row_box_del = row_box.clone();
                keep_server.connect_clicked(move |_| {
                    let db_del = db_del.clone();
                    let engine_del = engine_del.clone();
                    let row_box_del = row_box_del.clone();
                    run_bg(
                        move || {
                            if let Some(d) = db_del.as_ref() {
                                d.delete_conflict(row.id);
                                d.resync();
                            }
                        },
                        move |_done| {
                            engine_del.trigger();
                            row_box_del.set_visible(false);
                        },
                    );
                });
                let db_keep = db_c.clone();
                let engine_keep = engine_c.clone();
                let row_keep = row.clone();
                let row_box_keep = row_box.clone();
                keep_local.connect_clicked(move |_| {
                    let db_keep = db_keep.clone();
                    let engine_keep = engine_keep.clone();
                    let payload_keep = row_keep.payload.clone();
                    let entity_keep = row_keep.entity.clone();
                    let entity_id_keep = row_keep.entity_id.clone();
                    let row_box_keep = row_box_keep.clone();
                    run_bg(
                        move || {
                            if let Some(d) = db_keep.as_ref() {
                                if let Some(payload) = &payload_keep {
                                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(payload) {
                                        let version = v.get("version").and_then(|x| x.as_i64()).unwrap_or(1);
                                        d.enqueue_change(&entity_keep, &entity_id_keep, "upsert", payload.clone(), version, &hermit_now(), true);
                                    } else {
                                        // B7：解析失败落盘（不静默降级）
                                        crate::log::line(&format!("[B7] 冲突 payload 解析失败（entity={} id={}），已跳过入队", entity_keep, entity_id_keep));
                                    }
                                }
                                d.delete_conflict(row.id);
                            }
                        },
                        move |_done| {
                            engine_keep.trigger();
                            row_box_keep.set_visible(false);
                        },
                    );
                });
            }
        },
    );
    win.present();
}

#[allow(clippy::too_many_arguments)]
fn open_profile_form(
    parent: &adw::ApplicationWindow,
    db: Option<db_actor::DbActor>,
    list: gtk::Box,
    status: gtk::Label,
    existing: Option<hermit_db::profiles::ProfileRow>,
) {
    let win = adw::Window::builder()
        .title(if existing.is_some() { "编辑档案" } else { "新建档案" })
        .transient_for(parent)
        .modal(true)
        .default_width(560)
        .default_height(520)
        .build();
    let form = gtk::Box::new(gtk::Orientation::Vertical, 8);
    form.set_margin_top(16);
    form.set_margin_bottom(16);
    form.set_margin_start(16);
    form.set_margin_end(16);

    let mk_label = |s: &str| {
        let l = gtk::Label::new(Some(s));
        l.set_halign(gtk::Align::Start);
        l.add_css_class("caption");
        l
    };

    let name_e = gtk::Entry::new();
    name_e.set_placeholder_text(Some("档案名称，如 RetroArch"));
    let system_e = gtk::Entry::new();
    system_e.set_placeholder_text(Some("系统，如 NES / 街机"));
    let exe_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let exe_e = gtk::Entry::new();
    exe_e.set_hexpand(true);
    exe_e.set_placeholder_text(Some("可执行文件路径"));
    let exe_browse = gtk::Button::with_label("浏览…");
    exe_row.append(&exe_e);
    exe_row.append(&exe_browse);
    let args_e = gtk::Entry::new();
    args_e.set_placeholder_text(Some("参数模板，如 {rom} 或 -L {core} {rom}"));
    let ext_e = gtk::Entry::new();
    ext_e.set_placeholder_text(Some("ROM 扩展名，如 nes;sfc;zip"));
    let save_btn = gtk::Button::with_label("保存");
    save_btn.add_css_class("suggested-action");
    let form_status = gtk::Label::new(Some(""));
    form_status.add_css_class("caption");
    form_status.set_halign(gtk::Align::Start);

    if let Some(p) = &existing {
        name_e.set_text(&p.name);
        system_e.set_text(&p.system_name);
        let exe_disp = p.executable_path.clone().unwrap_or_default();
        exe_e.set_text(&exe_disp);
        args_e.set_text(&p.args_template);
        ext_e.set_text(&p.rom_extensions);
    }

    form.append(&mk_label("名称"));
    form.append(&name_e);
    form.append(&mk_label("系统"));
    form.append(&system_e);
    form.append(&mk_label("可执行文件"));
    form.append(&exe_row);
    form.append(&mk_label("参数模板（白名单：{rom} {core} {config} {bios} {save}）"));
    form.append(&args_e);
    form.append(&mk_label("ROM 扩展名"));
    form.append(&ext_e);
    form.append(&save_btn);
    form.append(&form_status);
    win.set_child(Some(&form));

    // 浏览 exe
    {
        let exe_c = exe_e.clone();
        let parent_c = win.clone();
        exe_browse.connect_clicked(move |_| {
            let chooser = gtk::FileChooserNative::builder()
                .title("选择模拟器可执行文件")
                .action(gtk::FileChooserAction::Open)
                .modal(true)
                .transient_for(&parent_c)
                .build();
            let exe_c2 = exe_c.clone();
            chooser.connect_response(move |chooser, resp| {
                if resp == gtk::ResponseType::Accept {
                    if let Some(f) = chooser.file() {
                        if let Some(pp) = f.path() {
                            exe_c2.set_text(&pp.to_string_lossy());
                        }
                    }
                }
            });
            chooser.show();
        });
    }

    // 保存
    {
        let db_s = db.clone();
        let list_s = list.clone();
        let status_s = status.clone();
        let win_s = win.clone();
        let name_c = name_e.clone();
        let system_c = system_e.clone();
        let exe_c = exe_e.clone();
        let args_c = args_e.clone();
        let ext_c = ext_e.clone();
        let form_status_c = form_status.clone();
        let parent_owned = parent.clone();
        save_btn.connect_clicked(move |_| {
            let name_v = name_c.text().to_string();
            let system_v = system_c.text().to_string();
            let exe_v = exe_c.text().to_string();
            let args_v = args_c.text().to_string();
            let ext_v = ext_c.text().to_string();
            if name_v.is_empty() || exe_v.is_empty() {
                form_status_c.set_text("名称与可执行文件必填");
                return;
            }
            // 模板校验（安全启动前置检查）
            let mut v = std::collections::HashMap::new();
            v.insert(String::from("rom"), String::from("probe"));
            if let Err(e) = hermit_emulator::expand_args_template(&args_v, &v) {
                form_status_c.set_text(&format!("模板错误：{e}"));
                return;
            }
            if let Some(d) = db_s.as_ref() {
                match &existing {
                    Some(p) => d.update_profile(&p.id, &name_v, &system_v, &exe_v, &args_v, &ext_v),
                    None => {
                        d.add_profile(&name_v, &system_v, &exe_v, &args_v, &ext_v);
                    }
                }
            }
            status_s.set_text("档案已保存");
            refresh_emulators(&list_s, &status_s, &db_s, &parent_owned);
            win_s.destroy();
        });
    }
    win.present();
}

/// 模板建档弹窗（C3c）：逐模板探测 exe_hints → 命中直接建档，未命中点建档时手选 exe。
fn open_template_dialog(
    parent: &adw::ApplicationWindow,
    db: &Option<db_actor::DbActor>,
    list: &gtk::Box,
    status: &gtk::Label,
    templates: Vec<hermit_client::emu_templates::EmulatorTemplateRow>,
) {
    let win = adw::Window::builder()
        .title("从模板新建档案")
        .transient_for(parent)
        .modal(true)
        .default_width(560)
        .default_height(520)
        .build();
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 8);
    box_.set_margin_top(16);
    box_.set_margin_bottom(16);
    box_.set_margin_start(16);
    box_.set_margin_end(16);
    let hint = gtk::Label::new(Some(
        "已按本机 OS/架构过滤；「探测」读取服务端下发的常见安装路径。未命中的模板点「建档」后手动选择可执行文件。",
    ));
    hint.set_wrap(true);
    hint.set_halign(gtk::Align::Start);
    hint.add_css_class("caption");
    box_.append(&hint);

    let list_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&list_box)
        .vexpand(true)
        .min_content_height(300)
        .build();
    box_.append(&scroll);
    if templates.is_empty() {
        let empty = gtk::Label::new(Some("服务端无本机平台模板（等待注册表扩充或服务端未同步）"));
        empty.add_css_class("caption");
        list_box.append(&empty);
    }
    win.set_child(Some(&box_));

    let existing = db.as_ref().map(|d| d.list_profiles()).unwrap_or_default();
    for t in &templates {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("card");
        let probed = hermit_client::emu_templates::probe_executable(&t.exe_hints);
        let dup = existing
            .iter()
            .any(|p| p.system_name == t.system && p.executable_path.as_deref().is_some_and(|e| probed.as_deref() == Some(e)));
        let probe_text = match (&probed, dup) {
            (_, true) => String::from("已建档（跳过）"),
            (Some(e), false) => format!("探测：{e}"),
            (None, false) => String::from("未找到安装路径（可手动选择）"),
        };
        let label = gtk::Label::new(Some(&format!(
            "{}（{} · {} · {}）\n{}",
            t.name, t.system, t.backend, t.launch_mode, probe_text
        )));
        label.set_halign(gtk::Align::Start);
        label.set_wrap(true);
        label.set_hexpand(true);
        let create_btn = gtk::Button::with_label(if dup { "已建档" } else { "建档" });
        create_btn.set_sensitive(!dup);
        row.append(&label);
        row.append(&create_btn);
        list_box.append(&row);

        let db_c = db.clone();
        let t_c = t.clone();
        let win_c = win.clone();
        let list_c = list.clone();
        let status_c = status.clone();
        create_btn.connect_clicked(move |_| {
            let do_create = {
                let db_c = db_c.clone();
                let t_c = t_c.clone();
                let win_c = win_c.clone();
                let status_c = status_c.clone();
                let list_c = list_c.clone();
                move |exe: &str| {
                    let name = format!("{} ({})", t_c.name, t_c.system);
                    let id = db_c
                        .as_ref()
                        .map(|d| d.add_profile_full(&name, &t_c.system, exe, &t_c.args_template, &t_c.rom_extensions, &t_c.launch_mode))
                        .unwrap_or_default();
                    if !id.is_empty() {
                        if let Some(p) = &win_c.transient_for() {
                            if let Some(w) = p.downcast_ref::<adw::ApplicationWindow>() {
                                refresh_emulators(&list_c, &status_c, &db_c, w);
                            }
                        }
                        status_c.set_text(&format!("已从模板建档：{name}"));
                        win_c.destroy();
                    }
                }
            };
            match &probed {
                Some(exe) => do_create(exe),
                None => {
                    let chooser = gtk::FileChooserNative::builder()
                        .title(&format!("选择 {} 可执行文件", t_c.name))
                        .action(gtk::FileChooserAction::Open)
                        .modal(true)
                        .transient_for(&win_c)
                        .build();
                    chooser.connect_response(move |chooser, resp| {
                        if resp == gtk::ResponseType::Accept {
                            if let Some(f) = chooser.file() {
                                if let Some(p) = f.path() {
                                    do_create(&p.to_string_lossy());
                                }
                            }
                        }
                    });
                    chooser.show();
                }
            }
        });
    }
    win.present();
}


/// 包库对话框（T-E7-04/06）：按本机平台拉 catalog，逐行安装（下载+sha256 校验 → 解压安装 → 记录）。
fn open_package_dialog(parent: &adw::ApplicationWindow, db: &Option<db_actor::DbActor>) {
    let win = adw::Window::builder()
        .title("包库")
        .transient_for(parent)
        .modal(true)
        .default_width(560)
        .default_height(520)
        .build();
    let box_ = gtk::Box::new(gtk::Orientation::Vertical, 8);
    box_.set_margin_top(16);
    box_.set_margin_bottom(16);
    box_.set_margin_start(16);
    box_.set_margin_end(16);
    let status = gtk::Label::new(Some("正在拉取包目录…"));
    status.set_halign(gtk::Align::Start);
    status.set_wrap(true);
    status.add_css_class("caption");
    let list = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .min_content_height(300)
        .build();
    box_.append(&status);
    box_.append(&scroll);
    win.set_child(Some(&box_));
    win.present();

    let db_f = db.clone();
    let db_r = db.clone();
    let _list_f = list.clone();
    let status_f = status.clone();
    let list_r = list.clone();
    let status_r = status.clone();
    crate::run_bg(
        move || -> Result<Vec<(hermit_sync::catalog::PackageInfo, hermit_sync::catalog::ReleaseInfo)>, String> {
            let d = db_f.as_ref().ok_or_else(|| String::from("数据库不可用"))?;
            let url = d.get_setting("server_url").ok_or_else(|| String::from("未配置服务端地址（设置页）"))?;
            let token = hermit_platform::default_secret_store()
                .get_secret("hermitix-lobby", "access_token")
                .ok()
                .flatten()
                .filter(|t| !t.is_empty())
                .ok_or_else(|| String::from("未登录（无访问令牌）"))?;
            let cat = hermit_sync::catalog::fetch_catalog(&url, &token)?;
            let mut out = Vec::new();
            for r in &cat.releases {
                if let Some(p) = cat.packages.iter().find(|p| p.id == r.package_id) {
                    out.push((p.clone(), r.clone()));
                }
            }
            Ok(out)
        },
        move |result| match result {
            Ok(rows) => {
                status_r.set_text(&format!("可用包 {} 个（已按本机平台过滤）", rows.len()));
                if rows.is_empty() {
                    let empty = gtk::Label::new(Some("包目录为空——用 hermitctl publish 发布第一个包"));
                    empty.add_css_class("caption");
                    list_r.append(&empty);
                    return;
                }
                let existing: Vec<String> = db_r
                    .as_ref()
                    .map(|d| d.list_installed_releases())
                    .unwrap_or_default();
                for (p, r) in rows {
                    let installed = existing.iter().any(|x| x == &r.id);
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                    row.add_css_class("card");
                    let label = gtk::Label::new(Some(&format!(
                        "{} v{}（{} · {} · {:.1} MB）\n{}",
                        p.name, r.version, r.channel, r.format, r.size as f64 / 1048576.0,
                        if installed { "已安装" } else { p.kind.as_str() }
                    )));
                    label.set_halign(gtk::Align::Start);
                    label.set_wrap(true);
                    label.set_hexpand(true);
                    let btn = gtk::Button::with_label(if installed { "重装" } else { "安装" });
                    row.append(&label);
                    row.append(&btn);
                    list_r.append(&row);
                    let db_c = db_r.clone();
                    let r_c = r.clone();
                    let p_c = p.clone();
                    let status_c = status_f.clone();
                    let btn_c = btn.clone();
                    btn.connect_clicked(move |_| {
                        let status_c2 = status_c.clone();
                        btn_c.set_sensitive(false);
                        status_c2.set_text(&format!("正在下载 {} v{} …", p_c.name, r_c.version));
                        let db_d = db_c.clone();
                        let btn_d = btn_c.clone();
                        let status_d = status_c.clone();
                        let r_d = r_c.clone();
                        let p_d = p_c.clone();
                        crate::run_bg(
                            move || -> Result<String, String> {
                                let d = db_d.as_ref().ok_or_else(|| String::from("数据库不可用"))?;
                                let url = d.get_setting("server_url").ok_or_else(|| String::from("未配置服务端地址"))?;
                                let token = hermit_platform::default_secret_store()
                                    .get_secret("hermitix-lobby", "access_token")
                                    .ok()
                                    .flatten()
                                    .filter(|t| !t.is_empty())
                                    .ok_or_else(|| String::from("未登录"))?;
                                let full = format!("{}/api/catalog/download/{}", url.trim_end_matches('/'), r_d.id);
                                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                                let res = hermit_sync::downloader::download_and_verify_auth(
                                    &full, &r_d.sha256, &cancel, |_, _| {}, Some(&token),
                                )?;
                                if res.cancelled { return Err(String::from("已取消")); }
                                if !res.sha256_valid { return Err(String::from("SHA-256 校验失败")); }
                                let managed = std::path::Path::new(&crate::default_db_path())
                                    .parent()
                                    .map(|pp| pp.join("packages"))
                                    .unwrap_or_else(|| std::path::PathBuf::from("packages"));
                                let ir = hermit_sync::installer::InstallRequest {
                                    package_id: p_d.id.clone(),
                                    version: r_d.version.clone(),
                                    release_id: r_d.id.clone(),
                                    archive_bytes: res.bytes,
                                    format: r_d.format.clone(),
                                    managed_dir: managed,
                                };
                                let out = hermit_sync::installer::install_package(&ir);
                                if !out.success {
                                    return Err(out.error.unwrap_or_else(|| String::from("安装失败")));
                                }
                                let dir_s = out.install_dir.to_string_lossy().to_string();
                                d.record_installation(&r_d.id, &p_d.id, &r_d.version, &dir_s);
                                Ok(dir_s)
                            },
                            move |result| match result {
                                Ok(dir) => {
                                    btn_d.set_label("✓ 已安装");
                                    status_d.set_text(&format!("安装完成：{dir}"));
                                }
                                Err(e) => {
                                    btn_d.set_sensitive(true);
                                    status_d.set_text(&format!("安装失败：{e}"));
                                }
                            },
                        );
                    });
                }
            }
            Err(e) => status_f.set_text(&format!("目录拉取失败：{e}")),
        },
    );
}

/// 单来源扫描执行器（T-N2 提取）：scan_directory -> apply_scan -> new games sync enqueue。
/// 全量扫描（chooser 流）与来源对话框重扫共用；事件经 ptx 回 UI 轮询。
fn run_source_scan(
    source_id: String,
    dir_scan: String,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ptx: std::sync::mpsc::Sender<UiScanEvent>,
) {
    let opts = hermit_scanner::ScanOptions::default();
                            let entries = hermit_scanner::scan_directory(
                                std::path::Path::new(&dir_scan),
                                &opts,
                                &cancel,
                                |p| {
                                    let _ = ptx.send(UiScanEvent::Progress(p.discovered, p.hashed));
                                },
                            );
                            let inputs: Vec<hermit_db::library::ScanFileInput> = entries
                                .iter()
                                .map(|e| {
                                    let stem = e
                                        .path
                                        .file_stem()
                                        .map(|s| s.to_string_lossy().to_string())
                                        .unwrap_or_default();
                                    let parsed = hermit_scanner::parse_rom_name(&stem);
                                    hermit_db::library::ScanFileInput {
                                        path: e.path.to_string_lossy().to_string(),
                                        size: e.size as i64,
                                        mtime: e.mtime,
                                        crc32: e.crc32.map(|c| c as i64),
                                        ext: e.ext.clone(),
                                        title: parsed.title,
                                        normalized_title: parsed.normalized_title,
                                    }
                                })
                                .collect();
                            let db_path = default_db_path();
                    let url = format!("sqlite://{}?mode=rwc", db_path.replace('\\', "/"));
                            let rt = tokio::runtime::Builder::new_current_thread()
                                .enable_all()
                                .build();
                            let result = match rt {
                                Ok(rt) => rt.block_on(async move {
                                    let pool = hermit_db::library::connect_wal(&url)
                                        .await
                                        .map_err(|e| e.to_string())?;
                                    let applied = hermit_db::library::apply_scan(&pool, &source_id, &inputs)
                                        .await
                                        .map_err(|e| e.to_string())?;
                                    for ni in &applied.new_items {
                                        let game_uuid = uuid::Uuid::new_v4().to_string();
                                        let payload = format!(
                                            "{{\"id\":\"{game_uuid}\",\"title\":\"{}\",\"normalizedTitle\":\"{}\",\"version\":1}}",
                                            ni.title.replace('"', ""),
                                            ni.normalized_title.replace('"', "")
                                        );
                                        hermit_sync::enqueue(
                                            &pool,
                                            "games",
                                            &game_uuid,
                                            "upsert",
                                            Some(&payload),
                                            1,
                                            &hermit_now(),
                                            false,
                                        )
                                        .await
                                        .map_err(|e| e.to_string())?;
                                    }
                                    Ok(applied)
                                }),
                                Err(e) => Err(format!("runtime: {e}")),
                            };
                            let _ = ptx.send(UiScanEvent::Done(result));
                        
}
fn hermit_now() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    format!("{now}")
}

// 档案列表刷新（顶层，供 build_ui 与回调复用）
fn refresh_emulators(
    list: &gtk::Box,
    status: &gtk::Label,
    db: &Option<db_actor::DbActor>,
    parent: &adw::ApplicationWindow,
) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
    let rows = db.as_ref().map(|d| d.list_profiles()).unwrap_or_default();
    let card = db.as_ref().and_then(|d| d.get_setting("emu_layout")).map(|v| v != "list").unwrap_or(true);
    if rows.is_empty() {
        let hint = gtk::Label::new(Some("暂无模拟器档案 — 点击“新建档案”或使用自动发现（E6）"));
        hint.add_css_class("caption");
        list.append(&hint);
        return;
    }
    for p in rows {
        let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        if card {
            row_box.add_css_class("card");
            row_box.set_margin_bottom(8);
        } else {
            row_box.set_margin_bottom(2);
        }
        let exe_disp = p.executable_path.clone().unwrap_or_default();
        let label = if card {
            gtk::Label::new(Some(&format!(
                "{}（{}）\n{}",
                p.name, p.system_name, exe_disp
            )))
        } else {
            gtk::Label::new(Some(&format!(
                "{}（{}）· {}",
                p.name, p.system_name, exe_disp
            )))
        };
        label.set_halign(gtk::Align::Start);
        label.set_wrap(true);
        let btns = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let launch_btn = gtk::Button::with_label("启动…");
        let edit_btn = gtk::Button::with_label("编辑");
        let del_btn = gtk::Button::with_label("删除");
        btns.append(&launch_btn);
        btns.append(&edit_btn);
        btns.append(&del_btn);
        row_box.append(&label);
        row_box.append(&btns);
        list.append(&row_box);

        let db_del = db.clone();
        let list_del = list.clone();
        let status_del = status.clone();
        let parent_del = parent.clone();
        let p_id = p.id.clone();
        del_btn.connect_clicked(move |_| {
            if let Some(d) = db_del.as_ref() {
                d.delete_profile(&p_id);
            }
            status_del.set_text("已删除档案");
            refresh_emulators(&list_del, &status_del, &db_del, &parent_del);
        });

        let db_edit = db.clone();
        let list_edit = list.clone();
        let status_edit = status.clone();
        let p_edit = p.clone();
        let parent_edit = parent.clone();
        edit_btn.connect_clicked(move |_| {
            open_profile_form(&parent_edit, db_edit.clone(), list_edit.clone(), status_edit.clone(), Some(p_edit.clone()));
        });

        let db_launch = db.clone();
        let status_launch = status.clone();
        let p_launch = p.clone();
        let win_launch = parent.clone();
        launch_btn.connect_clicked(move |_| {
            let chooser = gtk::FileChooserNative::builder()
                .title("选择 ROM 文件")
                .action(gtk::FileChooserAction::Open)
                .modal(true)
                .transient_for(&win_launch)
                .build();
            let db_l = db_launch.clone();
            let status_l = status_launch.clone();
            let p_l = p_launch.clone();
            chooser.connect_response(move |chooser, resp| {
                if resp != gtk::ResponseType::Accept {
                    return;
                }
                let Some(file) = chooser.file() else { return };
                let Some(rom_path) = file.path() else { return };
                let rom_s = rom_path.to_string_lossy().to_string();
                let db_l2 = db_l.clone();
                let status_l2 = status_l.clone();
                let p_l2 = p_l.clone();
                run_bg(
                    move || {
                        let Some(d) = db_l2.as_ref() else {
                            return Err(String::from("db 不可用"));
                        };
                        let mut v = std::collections::HashMap::new();
                        v.insert(String::from("rom"), rom_s.clone());
                        // 通用 backend 框架：模板含 {core} 走 retroarch（自动解析核心），否则 standalone
                        let registry = hermit_emulator::backend::BackendRegistry::with_defaults();
                        let mode = if p_l2.args_template.contains("{core}") { "retroarch" } else { "standalone" };
                        let exe = p_l2.executable_path.clone().unwrap_or_default();
                        let req = hermit_emulator::backend::make_launch_request(
                            &registry, mode, &exe, &p_l2.args_template, &p_l2.system_name, &rom_s, &v,
                        )?;
                        let proc_ = hermit_emulator::launcher::launch(&req)?;
                        let session = d.start_session(&d.find_item_by_rom(&rom_s).unwrap_or_default());
                        let started = std::time::Instant::now();
                        let code = proc_.wait();
                        let secs = started.elapsed().as_secs() as i64;
                        d.end_session(&session, secs);
                        Ok((code, secs))
                    },
                    move |result| {
                        match result {
                            Ok((code, secs)) => {
                                status_l2.set_text(&format!("已退出：code={code:?}，时长 {secs} 秒"));
                            }
                            Err(e) => status_l2.set_text(&format!("启动失败：{e}")),
                        }
                    },
                );
            });
            chooser.show();
        });
    }
}
/// 以指定档案 + ROM 路径安全启动，并记录游玩会话（后台线程调用）。
fn launch_game_rom(
    db: &Option<db_actor::DbActor>,
    profile: &hermit_db::profiles::ProfileRow,
    item_id: &str,
    rom_s: &str,
) -> Result<(Option<i32>, i64), String> {
    let Some(d) = db.as_ref() else {
        return Err(String::from("db 不可用"));
    };
    let mut v = std::collections::HashMap::new();
    v.insert(String::from("rom"), rom_s.to_string());
    let registry = hermit_emulator::backend::BackendRegistry::with_defaults();
    let mode = if profile.args_template.contains("{core}") { "retroarch" } else { "standalone" };
    let exe = profile.executable_path.clone().unwrap_or_default();
    let req = hermit_emulator::backend::make_launch_request(
        &registry, mode, &exe, &profile.args_template, &profile.system_name, rom_s, &v,
    )?;
    let proc_ = hermit_emulator::launcher::launch(&req)?;
    let session = d.start_session(item_id);
    let started = std::time::Instant::now();
    let code = proc_.wait();
    let secs = started.elapsed().as_secs() as i64;
    d.end_session(&session, secs);
    Ok((code, secs))
}
/// 详情页启动流程：选档案 → 选 ROM → 安全启动 + 游玩会话（关联 item_id）。
/// 详情页启动流程：选档案 →（库内条目直接用已知 ROM 路径；否则选 ROM）→ 安全启动 + 会话。
fn launch_item(parent: &adw::ApplicationWindow, db: &Option<db_actor::DbActor>, item_id: &str, preset_rom: Option<String>) {
    let Some(d) = db.as_ref() else { return; };
    let profiles = d.list_profiles();
    if profiles.is_empty() {
        let dlg = gtk::MessageDialog::builder()
            .text("尚未配置模拟器档案")
            .secondary_text("请先到“模拟器”页新建档案或使用自动发现")
            .buttons(gtk::ButtonsType::Ok)
            .transient_for(parent)
            .modal(true)
            .build();
        dlg.connect_response(|dlg, _| dlg.destroy());
        dlg.show();
        return;
    }

    let win = adw::Window::builder()
        .title("选择模拟器")
        .transient_for(parent)
        .modal(true)
        .default_width(460)
        .default_height(320)
        .build();
    let list = gtk::ListBox::new();
    list.add_css_class("navigation-sidebar");
    let scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .build();
    win.set_child(Some(&scroll));

    for p in &profiles {
        let row = gtk::ListBoxRow::new();
        let row_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
        row_box.set_margin_top(8);
        row_box.set_margin_bottom(8);
        row_box.set_margin_start(12);
        row_box.set_margin_end(12);
        let name_l = gtk::Label::new(Some(&p.name));
        name_l.set_halign(gtk::Align::Start);
        let exe_disp = p.executable_path.clone().unwrap_or_default();
        let sys_l = gtk::Label::new(Some(&format!("{} · {}", p.system_name, exe_disp)));
        sys_l.set_halign(gtk::Align::Start);
        sys_l.add_css_class("caption");
        sys_l.set_ellipsize(gtk::pango::EllipsizeMode::End);
        row_box.append(&name_l);
        row_box.append(&sys_l);
        row.set_child(Some(&row_box));
        row.set_activatable(true);
        list.append(&row);
    }

    // 行激活（GTK4：信号在 ListBox 上）→ ROM 选择 → 启动
    let win_sel = win.clone();
    let db_sel = db.clone();
    let item_sel = String::from(item_id);
    let profiles_sel = profiles.clone();
    list.connect_row_activated(move |_, row| {
        let idx = row.index();
        let Some(p) = profiles_sel.get(idx as usize) else { return };
        win_sel.destroy();
        // 库内条目：已知 ROM 路径 → 跳过文件选择直接启动
        if let Some(rom_s) = preset_rom.clone() {
            let db_l = db_sel.clone();
            let p_l = p.clone();
            let item_l = item_sel.clone();
            let item_l3 = item_l.clone();
            run_bg(
                move || launch_game_rom(&db_l, &p_l, &item_l, &rom_s),
                move |result| {
                    match result {
                        Ok((code, secs)) => log::line(&format!("[launch] item {} code={:?} secs={}", item_l3, code, secs)),
                        Err(e) => log::line(&format!("[launch] item {} 失败: {}", item_l3, e)),
                    }
                },
            );
            return;
        }
        let chooser = gtk::FileChooserNative::builder()
            .title("选择 ROM 文件")
            .action(gtk::FileChooserAction::Open)
            .modal(true)
            .transient_for(&win_sel)
            .build();
        let db_l = db_sel.clone();
        let p_l = p.clone();
        let item_l = item_sel.clone();
        chooser.connect_response(move |chooser, resp| {
            if resp != gtk::ResponseType::Accept { return; }
            let Some(file) = chooser.file() else { return };
            let Some(rom) = file.path() else { return };
            let rom_s = rom.to_string_lossy().to_string();
            let db_l2 = db_l.clone();
            let p_l2 = p_l.clone();
            let item_l2 = item_l.clone();
            let item_l3 = item_l2.clone();
            run_bg(
                move || launch_game_rom(&db_l2, &p_l2, &item_l2, &rom_s),
                move |result| {
                    match result {
                        Ok((code, secs)) => log::line(&format!("[launch] item {} code={:?} secs={}", item_l3, code, secs)),
                        Err(e) => log::line(&format!("[launch] item {} 失败: {}", item_l3, e)),
                    }
                },
            );
        });
        chooser.show();
    });
    win.present();
}
/// Steam 深链构造（纯函数，可测）：appid 必须为非空数字，防止非法 external_id 误启。
fn steam_deep_link(external_id: &str) -> Option<String> {
    let id = external_id.trim();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(format!("steam://rungameid/{id}"))
}

/// Steam 深链启动：steam://rungameid/{appid}（Windows cmd start / Linux xdg-open）。
fn launch_steam_item(external_id: &str) {
    let Some(uri) = steam_deep_link(external_id) else {
        log::line(&format!("[steam-launch] 非法 appid: {external_id}"));
        return;
    };
    #[cfg(windows)]
    let spawned = std::process::Command::new("cmd")
        .args(["/c", "start", &uri])
        .spawn();
    #[cfg(not(windows))]
    let spawned = std::process::Command::new("xdg-open")
        .arg(&uri)
        .spawn();
    if let Err(e) = spawned {
        log::line(&format!("[steam-launch] {} 失败: {}", uri, e));
    }
}
fn build_ui(app: &adw::Application) {
    // B5：应用皮肤（强制明暗 + 色板叠加），主题偏好从本地文件读取
    crate::theme::apply_theme(crate::theme::load_theme());
    let db = db_actor::DbActor::open(&default_db_path()).ok();
    let server_url_default = db
        .as_ref()
        .and_then(|d| d.get_setting("server_url"))
        .unwrap_or_else(|| String::from("http://localhost:8082"));
    let sync_engine = hermit_sync::SyncEngine::spawn(default_db_path(), server_url_default.clone());

    // B5 色板：登录页品牌视觉与 media 参考实现统一（作用域限定 brand-pane/form-pane 类，不破坏 adw 全局主题）
    {
        let css = gtk::CssProvider::new();
        css.load_from_data(
            ".brand-pane { background: #0e1a33; }            
.brand-title { font-size: 40px; font-weight: 800; color: #7dd3fc; letter-spacing: 4px; }            
.brand-tag { font-size: 17px; color: #c3cedd; margin-top: 14px; }            
.brand-feat { font-size: 15px; color: #e2e8f0; margin-top: 8px; }            
.form-pane { background: #0b1220; }            
.form-pane label { color: #e2e8f0; }            
.form-pane entry { background: #1a2740; color: #e8eaf0; border: 1px solid #26334d; border-radius: 8px; padding: 10px 12px; }            
.form-pane checkbutton label { color: #e2e8f0; }            
.form-pane button { border-radius: 8px; }",
        );
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().expect("无默认显示器"),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
    // T-N1 导航栈迁移：gtk::Stack → adw::NavigationView（推进/返回语义，探针已验证绑定可用）
    let stack = adw::NavigationView::new();

    // ---- 登录页 ----
    // B1 统一分栏（对齐 media/vision 参考实现）：左品牌区 + 右表单区
    let login_wrap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    login_wrap.set_hexpand(true);
    login_wrap.set_vexpand(true);

    let brand = gtk::Box::new(gtk::Orientation::Vertical, 8);
    brand.add_css_class("brand-pane");
    brand.set_hexpand(true);
    brand.set_vexpand(true);
    brand.set_valign(gtk::Align::Center);
    brand.set_margin_start(56);
    brand.set_margin_end(24);
    let brand_title = gtk::Label::new(Some("HERMITIX\nLOBBY"));
    brand_title.add_css_class("title-1");
    brand_title.set_justify(gtk::Justification::Left);
    brand_title.set_xalign(0.0);
    let brand_tag = gtk::Label::new(Some("家庭游戏大厅 · 局域网直连"));
    brand_tag.add_css_class("dimmed");
    brand_tag.set_halign(gtk::Align::Start);
    let brand_f1 = gtk::Label::new(Some("✓  游戏库 · 模拟器一键启动"));
    brand_f1.add_css_class("dimmed");
    brand_f1.set_halign(gtk::Align::Start);
    let brand_f2 = gtk::Label::new(Some("✓  存档云同步 · Steam 拉取"));
    brand_f2.add_css_class("dimmed");
    brand_f2.set_halign(gtk::Align::Start);
    let brand_f3 = gtk::Label::new(Some("✓  冲突中心 · 多端进度"));
    brand_f3.add_css_class("dimmed");
    brand_f3.set_halign(gtk::Align::Start);
    brand.append(&brand_title);
    brand.append(&brand_tag);
    brand.append(&brand_f1);
    brand.append(&brand_f2);
    brand.append(&brand_f3);

    let form_pane = gtk::Box::new(gtk::Orientation::Vertical, 0);
    form_pane.add_css_class("form-pane");
    form_pane.set_hexpand(true);
    form_pane.set_vexpand(true);
    form_pane.set_margin_start(24);
    form_pane.set_margin_end(56);

    let login_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    login_box.set_margin_top(48);
    login_box.set_margin_bottom(48);
    login_box.set_margin_start(24);
    login_box.set_margin_end(24);
    login_box.set_valign(gtk::Align::Center);
    login_box.set_halign(gtk::Align::Fill);
    form_pane.append(&login_box);
    login_wrap.append(&brand);
    login_wrap.append(&form_pane);
    let title = gtk::Label::new(Some("hermitix-lobby"));
    title.add_css_class("title-1");
    let username = gtk::Entry::new();
    username.set_placeholder_text(Some("用户名"));
    let password = gtk::PasswordEntry::new();
    password.set_placeholder_text(Some("密码"));
    password.set_show_peek_icon(true);
    let remember_btn = gtk::CheckButton::with_label("记住密码");
    remember_btn.set_halign(gtk::Align::Start);
    let button = gtk::Button::with_label("登录");
    button.add_css_class("suggested-action");
    let register_link = gtk::Button::with_label("注册账户");
    register_link.add_css_class("flat");
    let login_status = gtk::Label::new(Some(""));
    login_status.add_css_class("caption");
    let login_settings_btn = gtk::Button::with_label("服务器设置…");
    login_settings_btn.add_css_class("flat");

    login_box.append(&title);
    login_box.append(&username);
    login_box.append(&password);
    login_box.append(&remember_btn);
    login_box.append(&button);
    login_box.append(&register_link);
    login_box.append(&login_status);
    login_box.append(&login_settings_btn);

    // B2 记住凭据：启动预填 last_username / saved_password（keyring 后台读取）
    {
        let username_pre = username.clone();
        let password_pre = password.clone();
        let remember_pre = remember_btn.clone();
        if let Some(u) = db.as_ref().and_then(|d| d.get_setting("last_username")) {
            username_pre.set_text(&u);
        }
        run_bg(
            move || {
                hermit_platform::default_secret_store()
                    .get_secret("hermitix-lobby", "saved_password")
                    .ok()
                    .flatten()
            },
            move |pw| {
                if let Some(p) = pw {
                    password_pre.set_text(&p);
                    remember_pre.set_active(true);
                }
            },
        );
    }

    // B2 自动登录：记住密码勾选态持久化；启动时凭据齐备则自动触发登录（失败仅提示，不清凭据）
    {
        let remember_auto = remember_btn.clone();
        let button_auto = button.clone();
        let status_auto = login_status.clone();
        let username_auto = username.clone();
        let password_auto = password.clone();
        if let Some(enabled) = db.as_ref().and_then(|d| d.get_setting("remember_enabled")) {
            remember_auto.set_active(enabled == "1");
        }
        let db_tog = db.clone();
        remember_btn.connect_toggled(move |btn| {
            if let Some(db) = db_tog.as_ref() {
                let _ = db.set_setting("remember_enabled", if btn.is_active() { "1" } else { "0" });
            }
        });
        if remember_auto.is_active() {
            let btn_auto = button_auto.clone();
            let status_now = status_auto.clone();
            let user_entry = username_auto.clone();
            let pass_entry = password_auto.clone();
            glib::idle_add_local_once(move || {
                let user_ok = !user_entry.text().trim().is_empty();
                let pass_ok = !pass_entry.text().is_empty();
                if user_ok && pass_ok {
                    status_now.set_text("自动登录中…");
                    btn_auto.emit_clicked();
                }
            });
        }
    }


    // ---- 库页 ----
    let lib_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let lib_header = gtk::HeaderBar::new();
    let lib_title = gtk::Label::new(Some("游戏库"));
    lib_header.set_title_widget(Some(&lib_title));
    // ===== IA 重整（用户 2026-11-18：头部按钮平铺失控）=====
    // 头部只保留高频：搜索/排序/来源/标签/已关注 + 三个菜单（添加/主菜单/账号）。
    // 低频动作按钮重父级到 popover——widget 与全部既有 handler 闭包保持不变，仅换父容器。
    let settings_btn = gtk::Button::new();
    settings_btn.set_icon_name("settings-symbolic");
    let conflicts_btn = gtk::Button::with_label("冲突中心");
    let scan_btn = gtk::Button::with_label("扫描 ROM 目录");
    let steam_btn = gtk::Button::with_label("同步 Steam 库");
    let owned_btn = gtk::Button::with_label("拉取已购");
    owned_btn.set_tooltip_text(Some("拉取 Steam 已拥有游戏（需在设置页配置 Web API Key + SteamID64）"));
    let upload_btn = gtk::Button::with_label("上传到服务端");
    upload_btn.set_tooltip_text(Some("把库内条目批量上传到服务端目录（本地写入 + 同步队列，引擎数秒内推送）"));
    let sources_btn = gtk::Button::with_label("来源管理");
    let stats_btn = gtk::Button::with_label("统计");
    let home_btn = gtk::Button::with_label("首页");
    let emu_nav_btn = gtk::Button::with_label("模拟器");
    let pkg_btn = gtk::Button::with_label("包库");
    let emu_slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let page_emu = adw::NavigationPage::new(&emu_slot, "模拟器");
    // —— 添加菜单（高频：入库动作）——
    let add_pop = gtk::Popover::new();
    let add_col = gtk::Box::new(gtk::Orientation::Vertical, 4);
    add_col.set_margin_top(8);
    add_col.set_margin_bottom(8);
    add_col.set_margin_start(8);
    add_col.set_margin_end(8);
    add_col.append(&scan_btn);
    add_col.append(&steam_btn);
    add_col.append(&owned_btn);
    add_pop.set_child(Some(&add_col));
    let add_mb = gtk::MenuButton::new();
    add_mb.set_icon_name("list-add-symbolic");
    add_mb.set_tooltip_text(Some("添加游戏（扫描 / Steam / 已购）"));
    add_mb.set_popover(Some(&add_pop));
    lib_header.pack_start(&add_mb);
    // —— 主菜单（低频动作）——
    let main_pop = gtk::Popover::new();
    let main_col = gtk::Box::new(gtk::Orientation::Vertical, 4);
    main_col.set_margin_top(8);
    main_col.set_margin_bottom(8);
    main_col.set_margin_start(8);
    main_col.set_margin_end(8);
    let main_lbl = gtk::Label::new(Some("更多操作"));
    main_lbl.set_halign(gtk::Align::Start);
    main_lbl.add_css_class("caption");
    main_col.append(&main_lbl);
    main_col.append(&pkg_btn);
    main_col.append(&emu_nav_btn);
    main_col.append(&upload_btn);
    main_col.append(&sources_btn);
    main_col.append(&stats_btn);
    main_col.append(&home_btn);
    main_col.append(&conflicts_btn);
    main_pop.set_child(Some(&main_col));
    let main_mb = gtk::MenuButton::new();
    main_mb.set_icon_name("open-menu-symbolic");
    main_mb.set_tooltip_text(Some("更多操作"));
    main_mb.set_popover(Some(&main_pop));
    lib_header.pack_end(&main_mb);
    // —— 账号菜单（当前用户 + 切换用户/用户管理/设置；GNOME HIG 账号菜单模式）——
    let acct_pop = gtk::Popover::new();
    let acct_col = gtk::Box::new(gtk::Orientation::Vertical, 4);
    acct_col.set_margin_top(8);
    acct_col.set_margin_bottom(8);
    acct_col.set_margin_start(8);
    acct_col.set_margin_end(8);
    let acct_user = db
        .as_ref()
        .and_then(|d| d.get_setting("last_username"))
        .unwrap_or_else(|| String::from("未登录"));
    let acct_lbl = gtk::Label::new(Some(&format!("当前用户：{acct_user}")));
    acct_lbl.set_halign(gtk::Align::Start);
    acct_lbl.add_css_class("caption");
    acct_col.append(&acct_lbl);
    let switch_user_btn = gtk::Button::with_label("切换用户");
    let admin_entry_btn = gtk::Button::with_label("用户管理");
    admin_entry_btn.set_tooltip_text(Some("管理员控制台（仅管理员可见有效）"));
    acct_col.append(&switch_user_btn);
    acct_col.append(&admin_entry_btn);
    // B5：皮肤循环切换（暗色→亮色→海雾），持久化到本地 theme.txt
    let theme_btn = gtk::Button::with_label(&format!("皮肤：{}", crate::theme::load_theme().label()));
    theme_btn.set_tooltip_text(Some("循环切换皮肤（暗色/亮色/海雾），与 media 参考实现同色板"));
    {
        let theme_btn_ref = theme_btn.clone();
        theme_btn.connect_clicked(move |_| {
            let next = crate::theme::load_theme().next();
            crate::theme::apply_theme(next);
            crate::theme::save_theme(next);
            theme_btn_ref.set_label(&format!("皮肤：{}", next.label()));
        });
    }
    acct_col.append(&theme_btn);
    acct_col.append(&settings_btn);
    acct_pop.set_child(Some(&acct_col));
    let acct_mb = gtk::MenuButton::new();
    acct_mb.set_icon_name("avatar-default-symbolic");
    acct_mb.set_tooltip_text(Some(&format!("账号：{acct_user}")));
    acct_mb.set_popover(Some(&acct_pop));
    lib_header.pack_end(&acct_mb);
    // （以下为高频过滤/视图控件，维持原布局）
    let source_drop = gtk::DropDown::from_strings(&["全部来源", "ROM 目录", "Steam"]);
    // T3b 标签筛选（模型动态填充：全部标签 + 各标签名）
    let tag_list = gtk::StringList::new(&["全部标签"]);
    let tag_drop = gtk::DropDown::new(Some(tag_list.clone()), None::<gtk::Expression>);
    lib_header.pack_start(&tag_drop);
    lib_header.pack_start(&source_drop);
    // P2 关注订阅：favorites 即「已关注」信号（取关=移除订阅）
    let fav_toggle = gtk::ToggleButton::with_label("★ 已关注");
    lib_header.pack_start(&fav_toggle);
    // B4 搜索 + 排序
    let search_entry = gtk::SearchEntry::new();
    search_entry.set_placeholder_text(Some("搜索标题…"));
    search_entry.set_hexpand(true);
    lib_header.pack_start(&search_entry);
    let sort_drop = gtk::DropDown::from_strings(&["最近游玩", "标题 A-Z", "标题 Z-A", "游玩时长", "添加时间"]);
    lib_header.pack_start(&sort_drop);

    let lib_body = gtk::Box::new(gtk::Orientation::Vertical, 8);
    lib_body.set_margin_top(16);
    lib_body.set_margin_bottom(16);
    lib_body.set_margin_start(16);
    lib_body.set_margin_end(16);
    let scan_status = gtk::Label::new(Some("点击“扫描目录”添加 ROM 文件夹"));
    scan_status.set_halign(gtk::Align::Start);
    scan_status.set_wrap(true);
    let progress = gtk::ProgressBar::new();
    progress.set_visible(false);
    let cancel_btn = gtk::Button::with_label("取消扫描");
    cancel_btn.set_visible(false);
    cancel_btn.set_halign(gtk::Align::Start);
    let sources_label = gtk::Label::new(Some("库来源：（无）"));
    sources_label.set_halign(gtk::Align::Start);
    sources_label.add_css_class("caption");
    sources_label.set_wrap(true);
    let count_label = gtk::Label::new(Some("共 0 款"));
    count_label.set_halign(gtk::Align::Start);
    count_label.add_css_class("caption");
    lib_body.append(&scan_status);
    lib_body.append(&count_label);
    lib_body.append(&progress);
    lib_body.append(&cancel_btn);
    lib_body.append(&sources_label);

    // E9 游戏库状态（网格数据 + 筛选），供加载/筛选/扫描完成刷新共用
    let games_store = gio::ListStore::new::<gtk::StringObject>();
    let games_entries = std::rc::Rc::new(std::cell::RefCell::new(Vec::<games_page::GameEntry>::new()));
    let games_covers = std::rc::Rc::new(std::cell::RefCell::new(Vec::<Option<String>>::new()));
    let games_filters = std::rc::Rc::new(std::cell::RefCell::new((None::<String>, false, None::<String>)));
    let games_all = std::rc::Rc::new(std::cell::RefCell::new(Vec::<games_page::GameEntry>::new()));
    let games_search = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let games_sort = std::rc::Rc::new(std::cell::RefCell::new(0u32));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Hermitix Lobby")
        .default_width(1180)
        .default_height(740)
        .content(&stack)
        .build();
    window.present();

    let games_view: std::rc::Rc<games_page::GamesView>;
    // E9: 游戏库（GridView 虚拟滚动 + 筛选 + 点击→详情）+ B4/B5 视图
    {
        let selection = gtk::NoSelection::new(Some(games_store.clone()));
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let label = gtk::Label::new(None);
            label.set_wrap(true);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            label.set_margin_top(6);
            label.set_margin_bottom(6);
            label.set_margin_start(6);
            label.set_margin_end(6);
            label.add_css_class("card");
            let pic = gtk::Picture::new();
            pic.set_size_request(140, 210);
            pic.set_halign(gtk::Align::Center);
            let cell = gtk::Box::new(gtk::Orientation::Vertical, 2);
            cell.append(&pic);
            cell.append(&label);
            item.set_child(Some(&cell));
        });
        let covers_bind = games_covers.clone();
        factory.connect_bind(move |_, item| {
            let Some(obj) = item.item().and_downcast::<gtk::StringObject>() else { return };
            let Some(cell) = item.child().and_downcast::<gtk::Box>() else { return };
            let Some(pic) = cell.first_child().and_downcast::<gtk::Picture>() else { return };
            let Some(label) = pic.next_sibling().and_downcast::<gtk::Label>() else { return };
            label.set_text(obj.string().as_str());
            // 按位置查封面路径（无封面保持空白）
            let pos = item.position() as usize;
            let path = covers_bind.try_borrow().ok().and_then(|c| c.get(pos).cloned().flatten()); // try_borrow：任何重入降级为无封面而非 panic
            if let Some(p) = path {
                if std::path::Path::new(&p).exists() {
                    pic.set_filename(Some(p.as_str()));
                    pic.set_visible(true);
                    return;
                }
            }
            pic.set_visible(false);
        });
        let grid = gtk::GridView::builder()
            .model(&selection)
            .factory(&factory)
            .max_columns(4)
            .min_columns(2)
            .build();
        // 列表视图（D9 网格/列表切换）：同 selection 模型 + 单列文字工厂
        let list_factory = gtk::SignalListItemFactory::new();
        list_factory.connect_setup(move |_, obj| {
            let li = obj.downcast_ref::<gtk::ListItem>().unwrap();
            let lb = gtk::Label::new(None);
            lb.set_halign(gtk::Align::Start);
            lb.set_ellipsize(gtk::pango::EllipsizeMode::End);
            li.set_child(Some(&lb));
        });
        list_factory.connect_bind(move |_, obj| {
            let li = obj.downcast_ref::<gtk::ListItem>().unwrap();
            let lb = li.child().and_downcast::<gtk::Label>().unwrap();
            let Some(obj) = li.item().and_downcast::<gtk::StringObject>() else { return };
            lb.set_text(obj.string().as_str());
        });
        let list_view = gtk::ListView::builder()
            .model(&selection)
            .factory(&list_factory)
            .css_classes(["list-view"])
            .build();
        let scroll = gtk::ScrolledWindow::builder()
            .child(&grid)
            .vexpand(true)
            .build();
        let scroll_l = gtk::ScrolledWindow::builder()
            .child(&list_view)
            .vexpand(true)
            .build();
        // 网格/列表互斥可见（stack 容器）
        let view_stack = gtk::Stack::new();
        view_stack.add_named(&scroll, Some("grid"));
        view_stack.add_named(&scroll_l, Some("list"));
        lib_body.append(&view_stack);
        {
            let vs = view_stack.clone();
            let init_list = db.as_ref().and_then(|d| d.get_setting("lib_layout")).map(|v| v == "list").unwrap_or(false);
            view_stack.set_visible_child_name(if init_list { "list" } else { "grid" });
            let _ = &vs;
        }

        // B4 视图：搜索/排序/计数 + 空库引导（缓存式实时过滤）
        // D9 视图切换按钮（网格/列表，持久化 lib_layout）
        let layout_btn = gtk::ToggleButton::with_label("列表");
        {
            let init_list = db.as_ref().and_then(|d| d.get_setting("lib_layout")).map(|v| v == "list").unwrap_or(false);
            layout_btn.set_active(init_list);
            let vs2 = view_stack.clone();
            let db_l = db.clone();
            layout_btn.connect_toggled(move |b| {
                let list = b.is_active();
                vs2.set_visible_child_name(if list { "list" } else { "grid" });
                if let Some(d) = db_l.as_ref() {
                    d.set_setting("lib_layout", if list { "list" } else { "grid" });
                }
            });
        }
        lib_header.pack_start(&layout_btn);
        let empty_guide = gtk::Box::new(gtk::Orientation::Vertical, 12);
        empty_guide.set_valign(gtk::Align::Center);
        empty_guide.set_visible(false);
        let guide_title = gtk::Label::new(Some("游戏库还是空的"));
        guide_title.add_css_class("title-2");
        let guide_hint = gtk::Label::new(Some("扫描 ROM 文件夹，或点击“Steam”同步本机游戏，即可在这里看到你的游戏。"));
        guide_hint.set_wrap(true);
        let guide_scan_btn = gtk::Button::with_label("扫描 ROM 目录");
        guide_scan_btn.add_css_class("suggested-action");
        guide_scan_btn.set_halign(gtk::Align::Center);
        let guide_steam_btn = gtk::Button::with_label("同步 Steam 库");
        guide_steam_btn.set_halign(gtk::Align::Center);
        empty_guide.append(&guide_title);
        empty_guide.append(&guide_hint);
        empty_guide.append(&guide_scan_btn);
        empty_guide.append(&guide_steam_btn);
        lib_body.append(&empty_guide);
        {
            let scan_btn_g = scan_btn.clone();
            guide_scan_btn.connect_clicked(move |_| scan_btn_g.emit_clicked());
            let steam_btn_g = steam_btn.clone();
            guide_steam_btn.connect_clicked(move |_| steam_btn_g.emit_clicked());
        }

        // B4 视图：搜索/排序/计数 + 空库引导（缓存式实时过滤）
        games_view = std::rc::Rc::new(games_page::GamesView {
            store: games_store.clone(),
            all: games_all.clone(),
            entries: games_entries.clone(),
            covers: games_covers.clone(),
            count: count_label.clone(),
            search: games_search.clone(),
            sort: games_sort.clone(),
            filters: games_filters.clone(),
            guide: empty_guide.clone(),
            grid: grid.clone(),
            list: list_view.clone(),
            layout_list: std::cell::Cell::new(layout_btn.is_active()),
        });
        games_view.reload();

        // 来源筛选（下标映射：0=全部 1=ROM 目录 2=Steam）
        {
            let view_r = games_view.clone();
            source_drop.connect_selected_notify(move |drop| {
                let kind = match drop.selected() {
                    1 => Some(String::from("rom_directory")),
                    2 => Some(String::from("steam")),
                    _ => None,
                };
                let (_, fav, tag_keep) = view_r.filters.borrow().clone();
                *view_r.filters.borrow_mut() = (kind, fav, tag_keep);
                view_r.reload();
            });
        }

        // 收藏过滤
        {
            let view_r = games_view.clone();
            fav_toggle.connect_toggled(move |btn| {
                let fav = btn.is_active();
                let (kind, _, t) = view_r.filters.borrow().clone();
                *view_r.filters.borrow_mut() = (kind, fav, t);
                view_r.reload();
            });
        }


    // T3b 标签过滤（前端即时过滤 all；「全部标签」= 不限）
    {
        let view_t = games_view.clone();
        let tag_names = std::rc::Rc::new(std::cell::RefCell::new(vec![String::new()]));
        let names_c = tag_names.clone();
        tag_drop.connect_selected_notify(move |drop| {
            let idx = drop.selected() as usize;
            let name = names_c.borrow().get(idx).cloned().unwrap_or_default();
            let (src, fav, _) = view_t.filters.borrow().clone();
            *view_t.filters.borrow_mut() = (src, fav, if name.is_empty() { None } else { Some(name) });
            view_t.apply();
        });
        let db_tags = db.clone();
        let drop_c = tag_drop.clone();
        let names_f = tag_names.clone();
        crate::run_bg(
            move || db_tags.as_ref().map(|d| d.list_tags()).unwrap_or_default(),
            move |rows| {
                let items: Vec<String> = std::iter::once(String::from("全部标签"))
                    .chain(rows.into_iter().map(|t| t.name))
                    .collect();
                names_f.borrow_mut().clear();
                names_f.borrow_mut().extend(items.clone());
                let refs: Vec<&str> = items.iter().map(|s| s.as_str()).collect();
                let model = gtk::StringList::new(&refs);
                drop_c.set_model(Some(&model));
            },
        );
    }
        // B4 实时搜索 + 排序（作用于缓存数据，不重复查库）
        {
            let view_s = games_view.clone();
            search_entry.connect_search_changed(move |e| {
                *view_s.search.borrow_mut() = e.text().to_lowercase();
                view_s.apply();
            });
            let view_d = games_view.clone();
            sort_drop.connect_selected_notify(move |drop| {
                *view_d.sort.borrow_mut() = drop.selected();
                view_d.apply();
            });
        }

        // 点击卡片 → 详情页
        let entries_click = games_entries.clone();
        let win_click = window.clone();
        let db_click = db.clone();
        grid.connect_activate(move |_, pos| {
            let cell = entries_click.borrow();
            let idx = pos as usize;
            if idx >= cell.len() { return; }
            let e = &cell[idx];
            let win_l = win_click.clone();
            let db_l = db_click.clone();
            let sk = e.source_kind.clone();
            let ext = e.external_id.clone();
            let preset_rom = e.rom_path.clone();
            detail_page::open_detail(
                &win_click,
                &db_click,
                detail_page::GameDetail {
                    item_id: e.item_id.clone(),
                    game_id: e.game_id.clone(),
                    title: e.title.clone(),
                    source_kind: e.source_kind.clone(),
                    source_display: e.source_display.clone(),
                    play_count: e.play_count,
                    last_played: e.last_played.clone(),
                    is_favorite: e.is_favorite,
                    cover_path: e.cover_path.clone(),
                },
                move |_item| {
                    // Steam 条目走深链；ROM 条目走模拟器启动（库内路径免二次选择）
                    if sk == "steam" {
                        launch_steam_item(&ext);
                    } else {
                        launch_item(&win_l, &db_l, _item, preset_rom.clone());
                    }
                },
            );
        });
    }

    // 统计窗口入口
    {
        let win_stats = window.clone();
        let db_stats = db.clone();
        stats_btn.connect_clicked(move |_| {
            stats_page::open_stats(&win_stats, &db_stats);
        });
    }


    // F3 首页（E9-T05）：最近游玩列表
    let home_page = recent_page::new();
    let page_home = adw::NavigationPage::new(&home_page.container, "首页");
    stack.add(&page_home);
    // F3 首页：最近游玩（进入即刷新）
    {
        let stack_h = stack.clone();
        let db_h = db.clone();
        let page_h = home_page.clone();
        let page_home_c2 = page_home.clone();
        home_btn.connect_clicked(move |_| {
            stack_h.push(&page_home_c2);
            let db_b = db_h.clone();
            let page_r = page_h.clone();
            crate::run_bg(
                move || db_b.as_ref().map(|d| d.list_recent_sessions(20)).unwrap_or_default(),
                move |rows| recent_page::refresh(&page_r, &rows),
            );
        });
    }

    lib_box.append(&lib_header);
    lib_box.append(&lib_body);

    // ---- 设置页 ----
    let set_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let set_header = gtk::HeaderBar::new();
    let set_title = gtk::Label::new(Some("设置"));
    set_header.set_title_widget(Some(&set_title));
    let back_btn = gtk::Button::new();
    back_btn.set_icon_name("go-previous-symbolic");
    set_header.pack_start(&back_btn);
    let form = gtk::Box::new(gtk::Orientation::Vertical, 8);
    form.set_margin_top(24);
    form.set_margin_bottom(24);
    form.set_margin_start(24);
    form.set_margin_end(24);
    form.set_valign(gtk::Align::Start);
    let server_label = gtk::Label::new(Some("服务端地址"));
    server_label.add_css_class("caption");
    server_label.set_halign(gtk::Align::Start);
    let server_entry = gtk::Entry::new();
    server_entry.set_text(&server_url_default);
    server_entry.set_hexpand(true);
    let save_btn = gtk::Button::with_label("保存并测试连接");
    save_btn.add_css_class("suggested-action");
    let set_status = gtk::Label::new(Some(""));
    set_status.add_css_class("caption");
    set_status.set_halign(gtk::Align::Start);
    form.append(&server_label);
    form.append(&server_entry);
    form.append(&save_btn);
    // 版本自检（服务端 /api/meta/version vs 客户端 CARGO_PKG_VERSION）
    let ver_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let ver_btn = gtk::Button::with_label("检查服务端版本");
    let ver_status = gtk::Label::new(Some("未检查"));
    ver_status.add_css_class("caption");
    ver_status.set_valign(gtk::Align::Center);
    ver_row.append(&ver_btn);
    ver_row.append(&ver_status);
    form.append(&ver_row);
    // T-E10-04 客户端自动更新：包目录 kind=client 检查 + semver 比较 + 下载校验 + staging 原子替换 + 重启
    // 对标 Sparkle/Winsparkle（下载→staging→重启时替换）与 electron-updater（semver 比较后再下载）
    {
        let upd_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let upd_btn = gtk::Button::with_label("检查客户端更新");
        let upd_status = gtk::Label::new(Some("未检查"));
        upd_status.add_css_class("caption");
        upd_status.set_valign(gtk::Align::Center);
        upd_row.append(&upd_btn);
        upd_row.append(&upd_status);
        form.append(&upd_row);
        {
            let db_u = db.clone();
            let st_u = upd_status.clone();
            let btn_u = upd_btn.clone();
            let win_u = window.clone();
            upd_btn.connect_clicked(move |_| {
                btn_u.set_sensitive(false);
                st_u.set_text("检查中…");
                let db_c = db_u.clone();
                let st_c = st_u.clone();
                let btn_c = btn_u.clone();
                let win_c = win_u.clone();
                                    let db_d = db_c.clone();
                crate::run_bg(
                    move || -> Result<(String, String, String), String> {
                        let d = db_d.as_ref().ok_or_else(|| String::from("数据库不可用"))?;
                        let base = d.get_setting("server_url").ok_or_else(|| String::from("未配置服务端地址"))?;
                        let token = hermit_platform::default_secret_store().get_secret("hermitix-lobby", "access_token").ok().flatten().filter(|t| !t.is_empty()).ok_or_else(|| String::from("未登录"))?;
                        let cat = hermit_sync::catalog::fetch_catalog(base.trim_end_matches('/'), &token)?;
                        let rel = cat.releases.iter()
                            .find(|r| cat.packages.iter().any(|p| p.id == r.package_id && p.kind == "client"))
                            .ok_or_else(|| String::from("服务端未发布客户端包"))?;
                        Ok((rel.version.clone(), rel.sha256.clone(), format!("{}/api/catalog/download/{}", base.trim_end_matches('/'), rel.id)))
                    },
                    move |result| {
                        btn_c.set_sensitive(true);
                        match result {
                            Ok((ver, sha256, url)) => {
                                let mine = env!("CARGO_PKG_VERSION");
                                let newer = ver.split('.').zip(mine.split('.'))
                                    .map(|(a, b)| a.parse::<u64>().unwrap_or(0).cmp(&b.parse::<u64>().unwrap_or(0)))
                                    .find(|c| c.is_ne())
                                    .map(|c| c == std::cmp::Ordering::Greater)
                                    .unwrap_or(false);
                                if !newer {
                                    st_c.set_text(&format!("已是最新（服务端 v{ver}）"));
                                } else {
                                    st_c.set_text(&format!("发现新版本 v{ver}，开始下载…"));
                                    let st_d = st_c.clone();
                                    let win_d = win_c.clone();
                                    crate::run_bg(
                                        move || -> Result<std::path::PathBuf, String> {
                            let d = db_c.as_ref().ok_or_else(|| String::from("数据库不可用"))?;
                            let _base = d.get_setting("server_url").ok_or_else(|| String::from("未配置服务端地址"))?;
                            let token = hermit_platform::default_secret_store().get_secret("hermitix-lobby", "access_token").ok().flatten().filter(|t| !t.is_empty()).ok_or_else(|| String::from("未登录"))?;
                            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                            let res = hermit_sync::downloader::download_and_verify_auth(&url, &sha256, &cancel, |_, _| {}, Some(&token))?;
                            if !res.sha256_valid { return Err(String::from("SHA-256 校验失败")); }
                            let staging = std::path::Path::new(&crate::default_db_path()).parent().map(|p| p.join("update-staging")).unwrap_or_else(|| std::path::PathBuf::from("update-staging"));
                            std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
                            let zip_path = staging.join("update.zip");
                            std::fs::write(&zip_path, &res.bytes).map_err(|e| e.to_string())?;
                            let file = std::fs::File::open(&zip_path).map_err(|e| e.to_string())?;
                            let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
                            for i in 0..archive.len() {
                                let mut f = archive.by_index(i).map_err(|e| e.to_string())?;
                                if f.is_dir() { continue; }
                                let out = staging.join(f.name().replace("/", "\\"));
                                if let Some(pp) = out.parent() { std::fs::create_dir_all(pp).map_err(|e| e.to_string())?; }
                                let mut of = std::fs::File::create(&out).map_err(|e| e.to_string())?;
                                std::io::copy(&mut f, &mut of).map_err(|e| e.to_string())?;
                            }
                            Ok(staging)
                                        },
                                        move |result| {
                                            match result {
                                                Ok(staging) => {
                                                    use adw::prelude::*;
                                                    st_d.set_text("下载完成，重启后自动替换并升级");
                                                    // Sparkle 式：写 replace.cmd（等待本进程退出→robocopy 覆盖→重启），spawn 后退出应用
                                                    let exe = std::env::current_exe().unwrap_or_default();
                                                    let exe_dir = exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                                                    let script = exe_dir.join("update-replace.cmd");
                                                    let src = staging.to_string_lossy().replace("/", "\\");
                                                    let dst = exe_dir.to_string_lossy().replace("/", "\\");
                                                    let exe_name = exe.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                                                    let cmd = format!(r#"@echo off
timeout /t 2 /nobreak >nul
robocopy "{src}" "{dst}" /e /is /it >nul
start "" "{dst}\{exe_name}"
del "%~f0""#);
                                                    let _ = std::fs::write(&script, cmd);
                                                    let dlg = adw::MessageDialog::builder().transient_for(&win_d).modal(true)
                                                        .heading("升级已就绪").body("点击「立即升级」将退出应用并在 2 秒后自动替换与重启")
                                                        .build();
                                                    dlg.add_response("later", "稍后");
                                                    dlg.add_response("now", "立即升级");
                                                    dlg.set_response_appearance("now", adw::ResponseAppearance::Suggested);
                                                    dlg.connect_response(Some("now"), move |_, _| {
                                                        let _ = std::process::Command::new("cmd").args(["/C", &script.to_string_lossy()]).spawn();
                                                        std::process::exit(0);
                                                    });
                                                    dlg.present();
                                                }
                                                Err(e) => st_d.set_text(&format!("下载失败：{e}")),
                                            }
                                        },
                                    );
                                }
                            }
                            Err(e) => st_c.set_text(&format!("检查失败：{e}")),
                        }
                    },
                );
            });
        }
    }
    {
        let ver_status = ver_status.clone();
        let ver_url = server_entry.clone();
        ver_btn.connect_clicked(move |_| {
            let base = ver_url.text().trim().to_string();
            let st = ver_status.clone();
            st.set_text("检查中…");
            run_bg(
                move || {
                    let client = hermit_client::AuthClient::new(&base);
                    client.server_version()
                },
                move |result| match result {
                    Ok(v) => {
                        let mine = env!("CARGO_PKG_VERSION");
                        let srv = v.version.trim();
                        if srv == mine {
                            st.set_text(&format!("版本一致：服务端 v{srv}"));
                        } else {
                            st.set_text(&format!("版本不一致：服务端 v{srv} / 客户端 v{mine}（建议升级对齐）"));
                        }
                    }
                    Err(e) => st.set_text(&format!("版本检查失败：{e}")),
                },
            );
        });
    }
    // 自动发现服务端（UDP 优先 → TCP 扫描兜底）
    let discover_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let discover_btn = gtk::Button::with_label("自动发现服务端");
    let discovered_drop = gtk::DropDown::from_strings(&["（点击发现后显示）"]);
    discovered_drop.set_sensitive(false);
    discover_row.append(&discover_btn);
    discover_row.append(&discovered_drop);
    form.append(&discover_row);
    form.append(&set_status);
    // B6 主题切换（浅色/深色/跟随系统）
    let theme_label = gtk::Label::new(Some("主题"));
    theme_label.add_css_class("caption");
    theme_label.set_halign(gtk::Align::Start);
    let theme_drop = gtk::DropDown::from_strings(&["跟随系统", "浅色", "深色"]);
    {
        let cur = db.as_ref().and_then(|d| d.get_setting("theme")).unwrap_or_default();
        theme_drop.set_selected(match cur.as_str() { "light" => 1, "dark" => 2, _ => 0 });
        apply_theme(&cur);
    }
    {
        let db_t = db.clone();
        theme_drop.connect_selected_notify(move |drop| {
            let v = match drop.selected() { 1 => "light", 2 => "dark", _ => "system" };
            apply_theme(v);
            if let Some(d) = db_t.as_ref() {
                d.set_setting("theme", v);
            }
        });
    }
    form.append(&theme_label);
    form.append(&theme_drop);
    // D9 Steam 设置区块：安装路径覆盖 + 同步说明
    {
        let steam_label = gtk::Label::new(Some("Steam 安装路径（可选，覆盖自动检测）"));
        steam_label.add_css_class("caption");
        steam_label.set_halign(gtk::Align::Start);
        let steam_entry = gtk::Entry::new();
        steam_entry.set_placeholder_text(Some("如 C:\\Program Files (x86)\\Steam（留空=自动检测）"));
        steam_entry.set_hexpand(true);
        if let Some(d) = db.as_ref() {
            steam_entry.set_text(&d.get_setting("steam_install_dir").unwrap_or_default());
        }
        let db_s = db.clone();
        steam_entry.connect_changed(move |e| {
            if let Some(d) = db_s.as_ref() {
                d.set_setting("steam_install_dir", e.text().trim());
            }
        });
        let steam_hint = gtk::Label::new(Some("Web API Key + SteamID64 在「同步 Steam 库/拉取已购」首次使用时输入；代理需系统级（Steam 网络走系统代理）"));
        steam_hint.add_css_class("caption");
        steam_hint.set_halign(gtk::Align::Start);
        steam_hint.set_wrap(true);
        form.append(&steam_label);
        form.append(&steam_entry);
        form.append(&steam_hint);
    // D11 批量抓取（管理员）：启动/进度/取消（轮询 scrape/batch）
    {
        let batch_done = std::rc::Rc::new(std::cell::Cell::new(false));
        let row_b = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let start_btn = gtk::Button::with_label("批量抓取元数据");
        let cancel_btn = gtk::Button::with_label("取消");
        let prog = gtk::ProgressBar::new();
        prog.set_visible(false);
        let status_b = gtk::Label::new(None);
        status_b.set_halign(gtk::Align::Start);
        status_b.set_wrap(true);
        status_b.add_css_class("caption");
        row_b.append(&start_btn);
        row_b.append(&cancel_btn);
        form.append(&row_b);
        form.append(&prog);
        form.append(&status_b);
        cancel_btn.set_visible(false);
        let batch_done_s = batch_done.clone();
        let db_p = db.clone();
        let db_c = db.clone();
        {
            let db_b = db.clone();
            let prog_b = prog.clone();
            let status_b2 = status_b.clone();
            let start_b = start_btn.clone();
            let cancel_b = cancel_btn.clone();
            start_btn.connect_clicked(move |_| {
                start_b.set_sensitive(false);
                cancel_b.set_visible(true);
                prog_b.set_visible(true);
                let d0 = db_b.clone();
                crate::run_bg(
                    move || {
                        let d = d0.as_ref().ok_or_else(|| String::from("数据库不可用"))?;
                        let base = d.get_setting("server_url").ok_or_else(|| String::from("未配置服务端地址"))?;
                        let token = hermit_platform::default_secret_store().get_secret("hermitix-lobby", "access_token").ok().flatten().filter(|t| !t.is_empty()).ok_or_else(|| String::from("未登录"))?;
                        let client = reqwest::blocking::Client::new();
                        client.post(format!("{}/api/admin/scrape/batch", base.trim_end_matches('/')))
                            .header("Authorization", format!("Bearer {token}"))
                            .send().map_err(|e| e.to_string())?;
                        Ok::<String, String>(String::from("已启动"))
                    },
                    move |_| {},
                );
                let d_p = db_p.clone();
                let prog_p = prog_b.clone();
                let status_p = status_b2.clone();
                let start_p = start_b.clone();
                let cancel_p = cancel_b.clone();
                let done_flag = batch_done_s.clone();
                glib::timeout_add_local(std::time::Duration::from_millis(1500), move || {
                    let df = done_flag.clone();
                    let d1 = d_p.clone();
                    let prog1 = prog_p.clone();
                    let status1 = status_p.clone();
                    let start1 = start_p.clone();
                    let cancel1 = cancel_p.clone();
                    crate::run_bg(
                        move || {
                            let d = d1.as_ref()?;
                            let base = d.get_setting("server_url")?;
                            let token = hermit_platform::default_secret_store().get_secret("hermitix-lobby", "access_token").ok().flatten()?;
                            let client = reqwest::blocking::Client::new();
                            let resp = client.get(format!("{}/api/admin/scrape/batch", base.trim_end_matches('/')))
                                .header("Authorization", format!("Bearer {token}"))
                                .send().ok()?;
                            Some(resp.text().ok()?)
                        },
                        move |body: Option<String>| {
                            if let Some(b) = body {
                                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&b) {
                                    let running = v["running"].as_bool().unwrap_or(false);
                                    let total = v["total"].as_i64().unwrap_or(0);
                                    let done = v["done"].as_i64().unwrap_or(0);
                                    if total > 0 { prog1.set_fraction(done as f64 / total as f64); }
                                    status1.set_text(&format!("进度 {done}/{total}"));
                                    if !running {
                                        start1.set_sensitive(true);
                                        cancel1.set_visible(false);
                                        prog1.set_visible(false);
                                        status1.set_text(&format!("完成 {done}/{total}；失败清单见服务端"));
                                        df.set(true);
                                    } else {
                                        // B7：解析失败落盘（不静默降级）
                                        crate::log::line(&format!("[B7] 抓取状态响应解析失败（len={}），已跳过", b.len()));
                                    }
                                }
                            }
                        },
                    );
                    if done_flag.get() { return glib::ControlFlow::Break; }
                    glib::ControlFlow::Continue
                });
            });
            cancel_btn.connect_clicked(move |_| {
                let d1 = db_c.clone();
                crate::run_bg(
                    move || {
                        let d = d1.as_ref()?;
                        let base = d.get_setting("server_url")?;
                        let token = hermit_platform::default_secret_store().get_secret("hermitix-lobby", "access_token").ok().flatten()?;
                        let client = reqwest::blocking::Client::new();
                        client.post(format!("{}/api/admin/scrape/batch/cancel", base.trim_end_matches('/')))
                            .header("Authorization", format!("Bearer {token}"))
                            .send().ok()?;
                        Some(String::new())
                    },
                    move |_| {},
                );
            });
        }
    }
    }
    // P8 入口可达性：设置页加「模拟器」入口（用户实测库页按钮未找到）
    {
        let emu_entry_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let emu_entry_btn = gtk::Button::with_label("模拟器档案…");
        emu_entry_btn.set_tooltip_text(Some("模拟器配置、自动发现、从服务端模板建档"));
        emu_entry_row.append(&emu_entry_btn);
        form.append(&emu_entry_row);
        let stack_emu_entry = stack.clone();
        let page_emu_e = page_emu.clone();
        emu_entry_btn.connect_clicked(move |_| {
            stack_emu_entry.push(&page_emu_e);
        });
    }
    // B6 Steam 设置区（说明 + 入口说明）
    let steam_sec_label = gtk::Label::new(Some("Steam 游戏库"));
    steam_sec_label.add_css_class("heading");
    steam_sec_label.set_halign(gtk::Align::Start);
    let steam_sec_hint = gtk::Label::new(Some("无需任何配置：点击库页顶部“Steam”按钮自动扫描本机已安装的 Steam 游戏；封面自动缓存，启动经 Steam 深链（steam://rungameid/APPID）拉起本机 Steam 客户端。"));
    steam_sec_hint.set_wrap(true);
    steam_sec_hint.set_halign(gtk::Align::Start);
    form.append(&steam_sec_label);
    form.append(&steam_sec_hint);
    // S3a 已购游戏凭据（T-E8-05）：Web API Key → keyring；SteamID64 → settings
    let key_label = gtk::Label::new(Some("Steam Web API Key（steamcommunity.com/dev/apikey 申请）"));
    key_label.add_css_class("caption");
    key_label.set_halign(gtk::Align::Start);
    let key_entry = gtk::Entry::new();
    key_entry.set_visibility(false);
    key_entry.set_hexpand(true);
    key_entry.set_placeholder_text(Some("留空 = 不修改已保存的 Key"));
    let sid_label = gtk::Label::new(Some("SteamID64（个人资料页 URL 末段的数字）"));
    sid_label.add_css_class("caption");
    sid_label.set_halign(gtk::Align::Start);
    let sid_entry = gtk::Entry::new();
    sid_entry.set_hexpand(true);
    sid_entry.set_text(&db.as_ref().and_then(|d| d.get_setting("steam_id")).unwrap_or_default());
    let cred_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let cred_save = gtk::Button::with_label("保存凭据");
    let cred_test = gtk::Button::with_label("测试已购拉取");
    let cred_status = gtk::Label::new(Some(""));
    cred_status.add_css_class("caption");
    cred_status.set_halign(gtk::Align::Start);
    cred_status.set_wrap(true);
    cred_row.append(&cred_save);
    cred_row.append(&cred_test);
    form.append(&key_label);
    form.append(&key_entry);
    form.append(&sid_label);
    form.append(&sid_entry);
    form.append(&cred_row);
    form.append(&cred_status);
    {
        // 保存：Key 非空 → keyring；SteamID → settings
        let db_s = db.clone();
        let key_c = key_entry.clone();
        let sid_c = sid_entry.clone();
        let st_c = cred_status.clone();
        cred_save.connect_clicked(move |_| {
            let store = hermit_platform::default_secret_store();
            let key = key_c.text().trim().to_string();
            let mut msg = String::from("已保存");
            if !key.is_empty() {
                if store.set_secret("hermitix-lobby", "steam_api_key", &key).is_err() {
                    st_c.set_text("Key 保存失败（系统密钥库不可用）");
                    return;
                }
                msg.push_str(" API Key");
            }
            let sid = sid_c.text().trim().to_string();
            if let Some(d) = db_s.as_ref() {
                d.set_setting("steam_id", &sid);
            }
            if !sid.is_empty() {
                msg.push_str(" + SteamID");
            }
            st_c.set_text(&msg);
        });
    }
    {
        // 测试：已存凭据 → fetch_owned_games → 计数 + 总时长
        let db_t = db.clone();
        let key_c = key_entry.clone();
        let sid_c = sid_entry.clone();
        let st_c = cred_status.clone();
        cred_test.connect_clicked(move |_| {
            st_c.set_text("拉取中…");
            let store = hermit_platform::default_secret_store();
            let key = key_c.text().trim().to_string();
            let key = if key.is_empty() {
                store.get_secret("hermitix-lobby", "steam_api_key").ok().flatten().unwrap_or_default()
            } else { key };
            let sid = sid_c.text().trim().to_string();
            let sid = if sid.is_empty() {
                db_t.as_ref().and_then(|d| d.get_setting("steam_id")).unwrap_or_default()
            } else { sid };
            let st_c2 = st_c.clone();
            run_bg(
                move || hermit_steam::fetch_owned_games(&key, &sid).map_err(|e| e.to_string()),
                move |r| match r {
                    Ok(s) => {
                        let mins: i64 = s.games.iter().map(|g| g.playtime_forever_mins).sum();
                        st_c2.set_text(&format!("共 {} 款 · 总时长 {:.1} 小时", s.games.len(), mins as f64 / 60.0));
                    }
                    Err(e) => st_c2.set_text(&format!("拉取失败：{e}")),
                },
            );
        });
    }
    set_box.append(&set_header);
    set_box.append(&form);

    let page_login = adw::NavigationPage::new(&login_wrap, "hermitix-lobby");
    stack.add(&page_login);
    let page_library = adw::NavigationPage::new(&lib_box, "游戏库");
    stack.add(&page_library);
    let page_settings = adw::NavigationPage::new(&set_box, "设置");
    stack.add(&page_settings);
    // B1 注册页
    let register_box = register_page::build(&db, &stack, &username);
    let page_register = adw::NavigationPage::new(&register_box, "注册");
    stack.add(&page_register);
    // GObject 引用计数：闭包捕获统一走 .clone()，避免 move 冲突
    let page_login_c = page_login.clone();
    let page_library_c = page_library.clone();
    let _page_home_c = page_home.clone();
    let page_settings_c = page_settings.clone();
    let page_register_c = page_register.clone();
    let page_emu_c = page_emu.clone();
    // B3 管理员控制台页（role=admin 才显示盾牌入口）
    // 盾牌按钮重父级到账号菜单（IA 重整）；仅 admin 角色建页
    if let Some(shield) = admin_page::build(&window, &db, &stack) {
        shield.set_label("管理员控制台");
        admin_entry_btn.connect_clicked(move |_| shield.emit_clicked());
    }
    // 切换用户（账号菜单）：清 access_token → 登录页；登录成功后既有启动流程 set_token 换新上下文
    {
        let engine_su = sync_engine.clone();
        let stack_su = stack.clone();
        let page_login_su = page_login_c.clone();
        switch_user_btn.connect_clicked(move |_| {
            // 置空串 + 启动恢复处按空串视为未登录
            let _ = hermit_platform::default_secret_store()
                .set_secret("hermitix-lobby", "access_token", "");
            engine_su.clear_token();
            stack_su.pop_to_page(&page_login_su);
        });
    }
    // 包库（主菜单）：拉取 catalog → 逐行安装（下载校验 → installer → package_installations 落库）
    {
        let db_pk = db.clone();
        let win_pk = window.clone();
        pkg_btn.connect_clicked(move |_| {
            open_package_dialog(&win_pk, &db_pk);
        });
    }
    // 初始页显式 login（GTK Stack 默认显示首个 add 的子页；home 于 1086 行先被注册会抢占）

    // ---- 启动初始页：无 token → login；有 token → 自动进 library ----
    stack.push(&page_login_c);
    {
        let engine = sync_engine.clone();
        let stack_start = stack.clone();
        let page_library_pl = page_library_c.clone();
        let db_restore = db.clone();
        run_bg(
            move || {
                hermit_platform::default_secret_store()
                    .get_secret("hermitix-lobby", "access_token")
                    .ok()
                    .flatten()
                    .filter(|t| !t.is_empty())
            },
            move |token| {
                if let Some(t) = token {
                    engine.set_token(&t);
                    stack_start.push(&page_library_pl);
                }
                let _ = &db_restore;
            },
        );
    }

    // ---- 导航（设置页返回时回到来源页：登录页或库页）----
    let last_page = std::rc::Rc::new(std::cell::RefCell::new(String::from("login")));
    let stack_nav = stack.clone();
    let page_settings_n1 = page_settings_c.clone();
    let last_from_lib = last_page.clone();
    settings_btn.connect_clicked(move |_| {
        *last_from_lib.borrow_mut() = String::from("library");
        stack_nav.push(&page_settings_n1);
    });
    let stack_login_nav = stack.clone();
    let page_settings_n2 = page_settings_c.clone();
    let last_from_login = last_page.clone();
    login_settings_btn.connect_clicked(move |_| {
        *last_from_login.borrow_mut() = String::from("login");
        stack_login_nav.push(&page_settings_n2);
    });
    // B1 注册链接 → 注册页
    {
        let stack_reg = stack.clone();
        register_link.connect_clicked(move |_| {
            stack_reg.push(&page_register_c);
        });
    }
    let stack_back = stack.clone();
    let _last_for_back = last_page.clone();
    back_btn.connect_clicked(move |_| {
        stack_back.pop();
    });

    // ---- 设置：管理员控制（仅 admin 角色可见）----
    {
        let role = db.as_ref()
            .and_then(|d| d.get_setting("role"))
            .unwrap_or_default();
        if hermit_client::admin::is_admin_role(&role) {
            let admin_label = gtk::Label::new(Some("管理员控制"));
            admin_label.add_css_class("heading");
            admin_label.set_halign(gtk::Align::Start);
            let reg_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let reg_label = gtk::Label::new(Some("允许新用户注册"));
            reg_label.set_halign(gtk::Align::Start);
            reg_label.set_hexpand(true);
            let reg_switch = gtk::Switch::new();
            reg_row.append(&reg_label);
            reg_row.append(&reg_switch);
            let users_label = gtk::Label::new(Some(""));
            users_label.set_halign(gtk::Align::Start);
            users_label.set_wrap(true);
            users_label.add_css_class("caption");
            form.append(&admin_label);
            form.append(&reg_row);
            form.append(&users_label);

            // 初始拉取注册开关
            {
                let sw = reg_switch.clone();
                let st = users_label.clone();
                let db_c = db.clone();
                run_bg(
                    move || {
                        let url = db_c.as_ref()
                            .and_then(|d| d.get_setting("server_url"))
                            .unwrap_or_default();
                        let tok = hermit_platform::default_secret_store()
                            .get_secret("hermitix-lobby", "access_token").ok().flatten();
                        match (url.is_empty(), tok) {
                            (false, Some(tok)) => hermit_client::admin::fetch_admin_settings(
                                &hermit_client::AuthClient::new(&url), &tok),
                            _ => Err(hermit_core::HermitError::Unauthorized),
                        }
                    },
                    move |result| {
                        if let Ok(s) = result {
                            sw.set_active(s.registration_open);
                        } else {
                            st.set_text("管理员设置拉取失败（需管理员登录）");
                        }
                    },
                );
            }

            // 开关切变 → PUT
            {
                let sw_self = reg_switch.clone();
                let st = users_label.clone();
                let db_c = db.clone();
                reg_switch.connect_state_set(move |_, state| {
                    let sw = sw_self.clone();
                    let st = st.clone();
                    let db_c = db_c.clone();
                    run_bg(
                        move || {
                            let url = db_c.as_ref()
                                .and_then(|d| d.get_setting("server_url"))
                                .unwrap_or_default();
                            let tok = hermit_platform::default_secret_store()
                                .get_secret("hermitix-lobby", "access_token").ok().flatten();
                            match (url.is_empty(), tok) {
                                (false, Some(tok)) => hermit_client::admin::put_admin_settings(
                                    &hermit_client::AuthClient::new(&url), &tok, state),
                                _ => Err(hermit_core::HermitError::Unauthorized),
                            }
                        },
                        move |result| {
                            match result {
                                Ok(s) => { sw.set_active(s.registration_open); }
                                Err(e) => {
                                    st.set_text(&format!("保存失败：{e}"));
                                    sw.set_active(!state); // 回滚 UI
                                }
                            }
                        },
                    );
                    glib::Propagation::Proceed
                });
            }

        }
    }

    // ---- 设置：自动发现服务端逻辑 ----
    {
        let drop_c = discovered_drop.clone();
        let entry_c = server_entry.clone();
        let status_c = set_status.clone();
        let btn_c = discover_btn.clone();
        discover_btn.connect_clicked(move |_| {
            btn_c.set_sensitive(false);
            status_c.set_text("发现中（UDP 广播 → 必要时 TCP 扫描）…");
            // 每次点击克隆捕获，避免从 FnMut 外层闭包 move 出变量
            let btn_c = btn_c.clone();
            let status_c = status_c.clone();
            let drop_c = drop_c.clone();
            let entry_c = entry_c.clone();
            run_bg(
                move || {
                    // mDNS/DNS-SD 浏览 → 无果 TCP 子网扫描兜底 → 无果手动填地址
                    hermit_client::discovery::discover_auto(1200, 600)
                },
                move |servers| {
                    btn_c.set_sensitive(true);
                    if servers.is_empty() {
                        status_c.set_text("未发现服务端（可手动填写地址）");
                        return;
                    }
                    // 重建下拉选项
                    let model = gio::ListStore::new::<gtk::StringObject>();
                    for s in &servers {
                        model.append(&gtk::StringObject::new(&format!("{}（{}）", s.base_url, s.host)));
                    }
                    drop_c.set_model(Some(&model));
                    drop_c.set_selected(0);
                    drop_c.set_sensitive(true);
                    status_c.set_text(&format!("发现 {} 个服务端，选择后点保存", servers.len()));
                    // 选择变化 → 写回输入框
                    let entry_c2 = entry_c.clone();
                    drop_c.connect_selected_notify(move |drop| {
                        let item = drop.selected_item()
                            .and_downcast::<gtk::StringObject>()
                            .map(|o| o.string().to_string());
                        if let Some(text) = item {
                            // base_url（提取括号前部分）
                            if let Some(url) = text.split('（').next() {
                                entry_c2.set_text(url.trim());
                            }
                        }
                    });
                },
            );
        });
    }

    // ---- 设置：保存并测试连接 ----    // ---- 设置：保存并测试连接 ----
    {
        let db_save = db.clone();
        let entry_c = server_entry.clone();
        let status_c = set_status.clone();
        save_btn.connect_clicked(move |_| {
            let url = entry_c.text().trim().to_string();
            if url.is_empty() {
                status_c.set_text("地址不能为空");
                return;
            }
            status_c.set_text("测试中…");
            let db_c = db_save.clone();
            let status_c = status_c.clone();
            let entry_c = entry_c.clone();
            run_bg(
                move || {
                    if let Some(d) = db_c.as_ref() {
                        d.set_setting("server_url", &url);
                    }
                    hermit_client::AuthClient::new(&url).health()
                },
                move |ok| {
                    if ok {
                        status_c.set_text("已连接 ✓");
                    } else {
                        status_c.set_text(&format!("无法连接 {}", entry_c.text()));
                    }
                },
            );
        });
    }

    // ---- 登录 ----
    {
        let db_login = db.clone();
        let sync_engine_ui = sync_engine.clone();
        let page_login_sl = page_login_c.clone();
        let page_library_sl = page_library_c.clone();
        let username_c = username.clone();
        let pass_c = password.clone();
        let remember_c = remember_btn.clone();
        let status_l = login_status.clone();
        let button_c = button.clone();
        let stack_c2 = stack.clone();
        button.connect_clicked(move |_| {
            let sync_engine_ui = sync_engine_ui.clone();
            let username_v = username_c.text().trim().to_string();
            let pass_v = pass_c.text().to_string();
            if username_v.is_empty() || pass_v.is_empty() {
                status_l.set_text("请输入用户名和密码");
                return;
            }
            button_c.set_sensitive(false);
            status_l.set_text("登录中…");
            let base = db_login
                .as_ref()
                .and_then(|d| d.get_setting("server_url"))
                .unwrap_or_else(|| String::from("http://localhost:8082"));
            let db_role = db_login.clone();
            let status_c2 = login_status.clone();
            let stack_c2 = stack_c2.clone();
            let page_login_s2 = page_login_sl.clone();
            let page_library_s2 = page_library_sl.clone();
            let button_c2 = button_c.clone();
            let remember_s = remember_c.clone();
            let pass_s = pass_v.clone();
            let username_s = username_v.clone();
            run_bg(
                move || {
                    hermit_client::AuthClient::new(&base)
                        .login(&username_v, &pass_v, Some("desktop"))
                        .map_err(|e| e.to_string())
                },
                move |result| {
                    match result {
                        Ok(auth) => {
                            let store = hermit_platform::default_secret_store();
                            let _ = store.set_secret("hermitix-lobby", "access_token", &auth.token_pair.access_token);
                            let _ = store.set_secret("hermitix-lobby", "refresh_token", &auth.token_pair.refresh_token);
                            let _ = store.set_secret("hermitix-lobby", "device_id", &auth.token_pair.device_id);
                            // B2 记住凭据：last_username + 可选 keyring saved_password
                            let _ = db_role.map(|d| {
                                d.set_setting("role", &auth.user.role);
                                d.set_setting("last_username", &username_s);
                            });
                            if remember_s.is_active() {
                                let _ = store.set_secret("hermitix-lobby", "saved_password", &pass_s);
                            } else {
                                let _ = store.delete_secret("hermitix-lobby", "saved_password");
                            }
                            sync_engine_ui.set_token(&auth.token_pair.access_token);
                            status_c2.set_text("");
                            stack_c2.pop_to_page(&page_login_s2);
                            stack_c2.push(&page_library_s2);
                        }
                        Err(e) => {
                            status_c2.set_text(&format!("登录失败：{e}"));
                            button_c2.set_sensitive(true);
                        }
                    }
                },
            );
        });
    }

    // S3b 已购游戏（T-E8-05）：keyring+settings 凭据 → Web API → 统一库
    {
        let db_o = db.clone();
        let engine_o = sync_engine.clone();
        let status_o = scan_status.clone();
        let view_o = games_view.clone();
        let btn_o = owned_btn.clone();
        owned_btn.connect_clicked(move |_| {
            let store = hermit_platform::default_secret_store();
            let key = store.get_secret("hermitix-lobby", "steam_api_key").ok().flatten().unwrap_or_default();
            let sid = db_o.as_ref().and_then(|d| d.get_setting("steam_id")).unwrap_or_default();
            if key.is_empty() || sid.is_empty() {
                status_o.set_text("请先在设置页配置 Steam Web API Key 与 SteamID64（已购游戏）");
                return;
            }
            btn_o.set_sensitive(false);
            status_o.set_text("拉取已购游戏中…");
            let engine_b = engine_o.clone();
            let status_b = status_o.clone();
            let view_b = view_o.clone();
            let btn_b = btn_o.clone();
            run_bg(
                move || hermit_steam::fetch_owned_games(&key, &sid).map_err(|e| e.to_string()),
                move |r| match r {
                    Ok(s) => {
                        let pool_url = format!("sqlite://{}?mode=rwc", default_db_path().replace('\\', "/"));
                        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
                        let mut inserted = 0usize;
                        let enqueued = 0usize;
                        if let Ok(rt) = rt {
                            rt.block_on(async {
                                let Ok(pool) = hermit_db::library::connect_wal(&pool_url).await else { return };
                                for g in &s.games {
                                    let appid = g.appid.to_string();
                                    let title = g.name.replace('"', "");
                                    if hermit_db::games_ui::upsert_steam_game(&pool, &appid, &title).await.is_ok() {
                                        inserted += 1;
                                        let game_uuid = format!("steam-{appid}");
                                        let payload = format!("{{\"id\":\"{game_uuid}\",\"title\":\"{title}\",\"normalizedTitle\":\"{}\",\"version\":1}}", title.to_lowercase());
                                        if hermit_sync::enqueue(&pool, "games", &game_uuid, "upsert", Some(&payload), 1, &hermit_now(), false).await.is_ok() {
                                        }
                                    }
                                }
                            });
                        }
                        status_b.set_text(&format!("已购：{} 款入库，{} 款入同步队列", inserted, enqueued));
                        engine_b.trigger();
                        view_b.reload();
                        btn_b.set_sensitive(true);
                    }
                    Err(e) => {
                        status_b.set_text(&format!("已购拉取失败：{e}"));
                        btn_b.set_sensitive(true);
                    }
                },
            );
        });
    }

    // ---- Steam 库扫描（E8）----
    {
        let engine_st = sync_engine.clone();
        let view_st = games_view.clone();
        let status_st = scan_status.clone();
        let steam_btn_c = steam_btn.clone();
        steam_btn.connect_clicked(move |_| {
            let engine_s2 = engine_st.clone();
            let view_s2 = view_st.clone();
            let status_s2 = status_st.clone();
            let btn_s2 = steam_btn_c.clone();
            steam_btn_c.set_sensitive(false);
            status_st.set_text("扫描 Steam 库中…");
            run_bg(
                move || {
                    let apps = hermit_steam::scan_all_installed();
                    let pool_url = format!("sqlite://{}?mode=rwc", default_db_path().replace('\\', "/"));
                    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build();
                    let mut enqueued = 0usize;
                    let mut inserted = 0usize;
                    if let Ok(rt) = rt {
                        rt.block_on(async {
                            let Ok(pool) = hermit_db::library::connect_wal(&pool_url).await else {
                                return;
                            };
                            // 本机物化：Steam 游戏立即进入统一库视图
                            for app in &apps {
                                if hermit_db::games_ui::upsert_steam_game(&pool, &app.appid, &app.name).await.is_ok() {
                                    inserted += 1;
                                }
                            }
                            // 同步入队（game_id 由 appid 确定性派生，跨设备去重）
                            for app in &apps {
                                let game_uuid = format!("steam-{}", app.appid);
                                let payload = format!("{{\"id\":\"{game_uuid}\",\"title\":\"{}\",\"normalizedTitle\":\"{}\",\"version\":1}}",
                                app.name.replace('"', ""), app.name.to_lowercase().replace('"', ""));
                                if hermit_sync::enqueue(&pool, "games", &game_uuid, "upsert", Some(&payload), 1, &hermit_now(), false).await.is_ok() {
                                    enqueued += 1;
                                }
                            }
                        });
                    }
                    (apps.len(), inserted, enqueued)
                },
                move |result| {
                    let (n, ins, e) = result;
                    status_s2.set_text(&format!("Steam：发现 {} 款，本机入库 {} 款，{} 款已入同步队列", n, ins, e));
                    view_s2.reload();
                    engine_s2.trigger();
                    btn_s2.set_sensitive(true);
                },
            );
        });
    }

    // ---- 冲突中心 ----
    {
        let win_c = window.clone();
        let db_c = db.clone();
        let engine_c = sync_engine.clone();
        conflicts_btn.connect_clicked(move |_| {
            open_conflict_center(&win_c, db_c.clone(), engine_c.clone());
        });
    }

    // ---- P3 上传到服务端（批量）----
    {
        let db_up = db.clone();
        let engine_up = sync_engine.clone();
        let view_up = games_view.clone();
        let status_up = scan_status.clone();
        let btn_up = upload_btn.clone();
        upload_btn.connect_clicked(move |_| {
            if log::low_mem() {
                log::line("低内存：批量上传已暂缓（先降载，内存恢复后重试）");
                status_up.set_text("系统内存不足，批量上传已暂缓");
                return;
            }
            btn_up.set_sensitive(false);
            status_up.set_text("正在推送库内条目到服务端目录…");
            let db_f = db_up.clone();
            let engine_f = engine_up.clone();
            let view_f = view_up.clone();
            let status_f = status_up.clone();
            let btn_f = btn_up.clone();
            run_bg(
                move || db_f.as_ref().map(|d| d.upload_all_games()).unwrap_or(Err(String::from("数据库不可用"))),
                move |result| {
                    btn_f.set_sensitive(true);
                    match result {
                        Ok(n) => {
                            status_f.set_text(&format!("已推送 {n} 条到同步队列（引擎数秒内上传）"));
                            engine_f.trigger();
                            view_f.reload();
                        }
                        Err(e) => status_f.set_text(&format!("批量上传失败：{e}")),
                    }
                },
            );
        });
    }

    // ---- 模拟器页（E6）----
    let emu_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let emu_header = gtk::HeaderBar::new();
    let emu_title = gtk::Label::new(Some("模拟器"));
    emu_header.set_title_widget(Some(&emu_title));
    let emu_back_btn = gtk::Button::new();
    emu_back_btn.set_icon_name("go-previous-symbolic");
    emu_header.pack_start(&emu_back_btn);
    let emu_add_btn = gtk::Button::with_label("新建档案");
    let emu_discover_btn = gtk::Button::with_label("自动发现");
    emu_header.pack_end(&emu_discover_btn);
    emu_header.pack_end(&emu_add_btn);
    // P8/C3c：从服务端模板注册表一键建档（按本机 OS/arch 过滤）
    let emu_tpl_btn = gtk::Button::with_label("从模板新建");
    emu_header.pack_end(&emu_tpl_btn);
    let emu_layout_btn = gtk::ToggleButton::with_label("布局：卡片");
    emu_header.pack_end(&emu_layout_btn);
    let emu_list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    emu_list.set_margin_top(16);
    emu_list.set_margin_bottom(16);
    emu_list.set_margin_start(16);
    emu_list.set_margin_end(16);
    let emu_status = gtk::Label::new(Some(""));
    emu_status.set_halign(gtk::Align::Start);
    emu_status.set_wrap(true);
    emu_box.append(&emu_header);
    emu_box.append(&emu_status);
    emu_box.append(&emu_list);
    // libadwaita 1.5 绑定无 NavigationPage::set_child（1.6+）——用槽容器承载
    emu_slot.append(&emu_box);
    // NavigationPage.set_child 需要 Child 类型约束——emu_box 为 gtk::Box 满足；若编译报错改用 set_child 包装

    let stack_emu = stack.clone();
    emu_nav_btn.connect_clicked(move |_| {
        stack_emu.push(&page_emu_c);
    });
    let stack_emu_back = stack.clone();
    emu_back_btn.connect_clicked(move |_| {
        stack_emu_back.pop();
    });
    // B6 模拟器布局切换（列表/卡片，持久化 emu_layout）
    {
        let db_lay = db.clone();
        let list_lay = emu_list.clone();
        let status_lay = emu_status.clone();
        let win_lay = window.clone();
        let btn_lay = emu_layout_btn.clone();
        let cur = db_lay.as_ref().and_then(|d| d.get_setting("emu_layout")).unwrap_or_default();
        btn_lay.set_active(cur == "list");
        btn_lay.set_label(if cur == "list" { "布局：列表" } else { "布局：卡片" });
        emu_layout_btn.connect_toggled(move |btn| {
            let to_list = btn.is_active();
            let v = if to_list { "list" } else { "card" };
            btn.set_label(if to_list { "布局：列表" } else { "布局：卡片" });
            if let Some(d) = db_lay.as_ref() {
                d.set_setting("emu_layout", v);
            }
            refresh_emulators(&list_lay, &status_lay, &db_lay, &win_lay);
        });
    }


    // 模拟器列表初始刷新
    {
        let list_c = emu_list.clone();
        let status_c = emu_status.clone();
        let db_c = db.clone();
        let win_idle = window.clone();
        glib::idle_add_local_once(move || {
            refresh_emulators(&list_c, &status_c, &db_c, &win_idle);
        });
    }

    // 新建档案表单
    {
        let db_form = db.clone();
        let list_form = emu_list.clone();
        let status_form = emu_status.clone();
        let win_form = window.clone();
        emu_add_btn.connect_clicked(move |_| {
            open_profile_form(&win_form, db_form.clone(), list_form.clone(), status_form.clone(), None);
        });
    }

    // 从模板新建（C3c）：拉取 /api/emulators/templates（服务端按本机 os/arch 过滤）→ 弹窗逐模板建档
    {
        let db_tpl = db.clone();
        let list_tpl = emu_list.clone();
        let status_tpl = emu_status.clone();
        let win_tpl = window.clone();
        let btn_tpl = emu_tpl_btn.clone();
        emu_tpl_btn.connect_clicked(move |_| {
            btn_tpl.set_sensitive(false);
            status_tpl.set_text("正在拉取服务端模板注册表…");
            let db_f = db_tpl.clone();
            let db_r = db_tpl.clone();
            let list_f = list_tpl.clone();
            let status_f = status_tpl.clone();
            let win_f = win_tpl.clone();
            let btn_f = btn_tpl.clone();
            run_bg(
                move || -> Result<Vec<hermit_client::emu_templates::EmulatorTemplateRow>, String> {
                    let d = db_f.as_ref().ok_or_else(|| String::from("数据库不可用"))?;
                    let url = d.get_setting("server_url").ok_or_else(|| String::from("未配置服务端地址（设置页）"))?;
                    let token = hermit_platform::default_secret_store()
                        .get_secret("hermitix-lobby", "access_token")
                        .ok()
                        .flatten()
                        .ok_or_else(|| String::from("未登录（无访问令牌）"))?;
                    let client = hermit_client::AuthClient::new(&url);
                    hermit_client::emu_templates::fetch_templates(&client, &token).map_err(|e| e.to_string())
                },
                move |result| {
                    btn_f.set_sensitive(true);
                    match result {
                        Ok(rows) => {
                            status_f.set_text(&format!("服务端模板 {} 条（已按本机平台过滤）", rows.len()));
                            open_template_dialog(&win_f, &db_r, &list_f, &status_f, rows);
                        }
                        Err(e) => status_f.set_text(&format!("模板拉取失败：{e}")),
                    }
                },
            );
        });
    }


    // 自动发现（E6-T05）：本地 backend 扫描 + 服务端注册表模板合并
    {
        let db_disc = db.clone();
        let list_disc = emu_list.clone();
        let status_disc = emu_status.clone();
        let btn_disc = emu_discover_btn.clone();
        let win_disc = window.clone();
        emu_discover_btn.connect_clicked(move |_| {
            let db_d2 = db_disc.clone();
            let list_d2 = list_disc.clone();
            let status_d2 = status_disc.clone();
            let btn_d2 = btn_disc.clone();
            let win_d2 = win_disc.clone();
            btn_disc.set_sensitive(false);
            status_disc.set_text("正在扫描本机与服务端模拟器注册表…");
            let db_first = db_d2.clone();
            run_bg(
                move || {
                    // 本地 backend 聚合发现
                    let local = hermit_emulator::discover_all();
                    // 服务端模板 + exeHints 本机探测（无 token 时降级为仅本地）
                    let mut remote_applied: Vec<String> = Vec::new();
                    if let (Some(d), Ok(Some(tok))) = (db_first.as_ref(), hermit_platform::default_secret_store()
                        .get_secret("hermitix-lobby", "access_token"))
                    {
                        if let Some(url) = d.get_setting("server_url") {
                            let client = hermit_client::AuthClient::new(&url);
                            if let Ok(tpl) = hermit_client::emu_templates::fetch_templates(&client, &tok) {
                                for row in tpl {
                                    let Some(exe) = hermit_client::emu_templates::probe_executable(&row.exe_hints) else { continue };
                                    let existing = d.list_profiles();
                                    if existing.iter().any(|p| p.executable_path.as_deref() == Some(exe.as_str())
                                        && p.system_name == row.system) { continue; }
                                    let _ = d.add_profile(&format!("{} ({})", row.name, row.system), &row.system, &exe, &row.args_template, &row.rom_extensions);
                                    remote_applied.push(row.name);
                                }
                            }
                        }
                    }
                    (local.len(), remote_applied)
                },
                move |(local_n, remote_applied)| {
                    btn_d2.set_sensitive(true);
                    let mut created = 0usize;
                    // 本地发现的建档
                    if let Some(d) = db_d2.as_ref() {
                        let existing = d.list_profiles();
                        for f in &hermit_emulator::discover_all() {
                            if existing.iter().any(|p| p.executable_path.as_deref() == Some(f.executable_path.as_str())
                                && p.system_name == f.system) { continue; }
                            let _ = d.add_profile(&f.name, &f.system, &f.executable_path, &f.args_template, &f.rom_extensions.join(";"));
                            created += 1;
                        }
                    }
                    refresh_emulators(&list_d2, &status_d2, &db_d2, &win_d2);
                    status_d2.set_text(&format!("本机集成点 {}，服务端模板建档 {}，本地新建 {}", local_n, remote_applied.len(), created));
                },
            );
        });
    }
    // ---- 扫描（E5）----
    {
        let cancel_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancel_flag_scan = cancel_flag.clone();
        let db_scan = db.clone();
        let engine_scan = sync_engine.clone();
        let status_scan = scan_status.clone();
        let progress_scan = progress.clone();
        let cancel_btn_c = cancel_btn.clone();
        let sources_scan = sources_label.clone();
        let scan_btn_c = scan_btn.clone();
        let win_scan = window.clone();

        cancel_btn_c.connect_clicked(move |_| {
            cancel_flag.store(true, std::sync::atomic::Ordering::Relaxed);
        });

        let games_view_c0 = games_view.clone();
        scan_btn.connect_clicked(move |_| {
            // 一级克隆：点击闭包本地（供响应闭包捕获）
            let games_view_c = games_view_c0.clone();
            let chooser = gtk::FileChooserNative::builder()
                .title("选择 ROM 目录")
                .action(gtk::FileChooserAction::SelectFolder)
                .modal(true)
                .transient_for(&win_scan)
                .build();
            let db_cho = db_scan.clone();
            let engine_cho = engine_scan.clone();
            let status_cho = status_scan.clone();
            let progress_cho = progress_scan.clone();
            let cancel_btn_cho = cancel_btn_c.clone();
            let sources_cho = sources_scan.clone();
            let cancel_cho = cancel_flag_scan.clone();
            let scan_btn_cho = scan_btn_c.clone();
            chooser.connect_response(move |chooser, resp| {
                if resp != gtk::ResponseType::Accept {
                    return;
                }
                let Some(file) = chooser.file() else { return };
                let Some(dir) = file.path() else { return };
                let dir_s = dir.to_string_lossy().to_string();
                if log::low_mem() {
                    log::line("低内存：扫描已暂缓（先降载，内存恢复后重试）");
                    status_cho.set_text("系统内存不足，扫描已暂缓；请关闭其他程序后重试");
                    return;
                }
                // 为内层闭包准备独立克隆（响应闭包是 Fn，可多次触发）
                let dir_add = dir_s.clone();
                let db_add = db_cho.clone();
                let status_add = status_cho.clone();
                let progress_add = progress_cho.clone();
                let cancel_btn_add = cancel_btn_cho.clone();
                let sources_add = sources_cho.clone();
                let cancel_add = cancel_cho.clone();
                let scan_btn_add = scan_btn_cho.clone();
                let db_g = db_cho.clone();
                let engine_g = engine_cho.clone();
                let dir_g = dir_s.clone();
        let games_view_s = games_view_c.clone();
                run_bg(
                    move || {
                        db_add
                            .as_ref()
                            .map(|d| {
                                d.add_source(
                                    "rom_directory",
                                    &dir_add,
                                    &format!("{{\"path\":\"{dir_add}\"}}"),
                                )
                            })
                            .unwrap_or_default()
                    },
                    move |source_id| {
                        if source_id.is_empty() {
                            status_add.set_text("添加来源失败");
                            return;
                        }
                        status_add.set_text(&format!("扫描中：{dir_g}"));
                        progress_add.set_visible(true);
                        cancel_btn_add.set_visible(true);
                        scan_btn_add.set_sensitive(false);
                        let (ptx, prx) = std::sync::mpsc::channel::<UiScanEvent>();
                        let cancel = cancel_add.clone();
                        let _db_path = default_db_path();
                        let source_id = source_id.clone();
                        let dir_scan = dir_g.clone();
                        let db_scan2 = db_g.clone();
                        let engine_scan2 = engine_g.clone();
                        let sources_scan2 = sources_add.clone();
                        std::thread::spawn(move || {
                            run_source_scan(source_id.clone(), dir_scan.clone(), cancel.clone(), ptx);
                        });

                        let status_poll = status_add.clone();
                        let progress_poll = progress_add.clone();
                        glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
                            match prx.try_recv() {
                                Ok(UiScanEvent::Progress(discovered, hashed)) => {
                                    progress_poll.set_fraction((discovered as f64 / 10000.0).min(1.0));
                                    status_poll.set_text(&format!(
                                        "扫描中：发现 {discovered}，已哈希 {hashed}"
                                    ));
                                    glib::ControlFlow::Continue
                                }
                                Ok(UiScanEvent::Done(result)) => {
                                    match result {
                                        Ok(applied) => {
                                            status_poll.set_text(&format!(
                                                "完成：新增 {}，更新 {}，移除 {}，未变化 {}；新游戏 {} 已入同步队列",
                                                applied.added_roms,
                                                applied.updated_roms,
                                                applied.removed_roms,
                                                applied.unchanged,
                                                applied.new_items.len()
                                            ));
                                            engine_scan2.trigger();
                                        }
                                        Err(e) => status_poll.set_text(&format!("扫描失败：{e}")),
                                    }
                                    progress_poll.set_visible(false);
                                    cancel_btn_add.set_visible(false);
                                    scan_btn_add.set_sensitive(true);
                                    cancel_add.store(false, std::sync::atomic::Ordering::Relaxed);
                                    refresh_sources(&sources_scan2, &db_scan2);
                                    // 扫描完成 → 按当前筛选刷新游戏网格
                                    games_view_s.reload();
                                    glib::ControlFlow::Break
                                }
                                Err(_) => glib::ControlFlow::Continue,
                            }
                        });
                    }
                );
            });
            chooser.show();
        });
    }

    // ---- Ctrl+K 搜索 ----
    let kc = gtk::EventControllerKey::new();
    kc.set_propagation_phase(gtk::PropagationPhase::Capture);
    let win_c = window.clone();
    kc.connect_key_pressed(move |_ctrl, key, _code, m| {
        if key == gtk::gdk::Key::k && m.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
            open_search(&win_c);
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.add_controller(kc);

    // B5 来源管理对话框
    {
        let win_src = window.clone();
        let db_src = db.clone();
        let view_src = games_view.clone();
        let label_src = sources_label.clone();
        sources_btn.connect_clicked(move |_| {
            let view2 = view_src.clone();
            let label2 = label_src.clone();
            let db2 = db_src.clone();
            // 单来源重扫（T-N2）：复用 run_source_scan；完成后刷新来源列表与网格
            let engine_rescan = sync_engine.clone();
            sources_dialog::open(&win_src, db_src.clone(), move || {
                refresh_sources(&label2, &db2);
                view2.reload();
            }, move |source_id: &str, path: &str| {
                if log::low_mem() {
                    return;
                }
                let sid = String::from(source_id);
                let dir = String::from(path);
                let engine_r = engine_rescan.clone();
                crate::run_bg(
                    move || {
                        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                        let (ptx, prx) = std::sync::mpsc::channel::<UiScanEvent>();
                        run_source_scan(sid, dir, cancel, ptx);
                        let mut done: Option<Result<hermit_db::library::AppliedScan, String>> = None;
                        while let Ok(ev) = prx.recv() {
                            if let UiScanEvent::Done(r2) = ev {
                                done = Some(r2);
                                break;
                            }
                        }
                        done
                    },
                    move |result| {
                        if let Some(Ok(applied)) = &result {
                            let _ = applied;
                            engine_r.clone().trigger();
                        }
                    },
                );
            });
        });
    }

    // 来源初始刷新
    {
        let sources_scan = sources_label.clone();
        let db_scan = db.clone();
        let win_idle = window.clone();
        glib::idle_add_local_once(move || {
            refresh_sources(&sources_scan, &db_scan);
            let _ = &win_idle;
        });
    }
}

#[cfg(test)]
mod steam_deep_link_tests {
    use super::steam_deep_link;

    #[test]
    fn builds_uri_for_numeric_appid() {
        assert_eq!(steam_deep_link("620").as_deref(), Some("steam://rungameid/620"));
    }

    #[test]
    fn trims_whitespace() {
        assert_eq!(steam_deep_link("  220 ").as_deref(), Some("steam://rungameid/220"));
    }

    #[test]
    fn rejects_empty() {
        assert!(steam_deep_link("").is_none());
        assert!(steam_deep_link("   ").is_none());
    }

    #[test]
    fn rejects_non_numeric() {
        assert!(steam_deep_link("abc").is_none());
        assert!(steam_deep_link("62;0").is_none());
        assert!(steam_deep_link("-1").is_none());
    }
}
