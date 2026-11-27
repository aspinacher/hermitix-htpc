//! 库来源管理对话框（B5）：来源列表 + 删除；删除后回调刷新库视图与来源标签。
use crate::db_actor::DbActor;
use gtk::prelude::*;
use libadwaita as adw;

fn rebuild(
    list: &gtk::Box,
    db: &Option<DbActor>,
    on_changed: &std::rc::Rc<dyn Fn()>,
    on_rescan: &std::rc::Rc<dyn Fn(&str, &str)>,
    scan_running: &std::rc::Rc<std::cell::Cell<bool>>,
) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
    let rows = db.as_ref().map(|d| d.list_sources()).unwrap_or_default();
    let counts: std::collections::HashMap<String, i64> = db
        .as_ref()
        .map(|d| d.get_source_counts())
        .unwrap_or_default()
        .into_iter()
        .collect();
    if rows.is_empty() {
        let empty = gtk::Label::new(Some("暂无来源 — 在库页点击“扫描目录”添加"));
        empty.add_css_class("caption");
        list.append(&empty);
        return;
    }
    for s in rows {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.add_css_class("card");
        row.set_margin_bottom(4);
        // 路径（config JSON 的 path 字段）+ 上次扫描（来源管理三件套之一）
        let parsed: Option<serde_json::Value> = serde_json::from_str::<serde_json::Value>(&s.config)
            .ok();
        if parsed.is_none() && !s.config.is_empty() {
            // B7：解析失败落盘（不静默降级）
            crate::log::line(&format!("[B7] 来源 config 解析失败（id={} kind={}），路径显示为占位", s.id, s.kind));
        }
        let path = parsed
            .and_then(|v| v.get("path").and_then(|x| x.as_str()).map(String::from))
            .unwrap_or_default();
        let label = gtk::Label::new(Some(&format!(
            "{}（{}）\n路径：{}\n上次扫描：{}\n游戏数：{}",
            s.display_name, s.kind,
            if path.is_empty() { "—" } else { &path },
            s.last_scan_at.as_deref().unwrap_or("—"),
            counts.get(&s.id.to_string()).copied().unwrap_or(0)
        )));
        label.set_halign(gtk::Align::Start);
        label.set_hexpand(true);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let rescan = gtk::Button::with_label("重扫");
        rescan.set_sensitive(!scan_running.get());
        if scan_running.get() { rescan.set_label("重扫中…"); }
        let del = gtk::Button::with_label("删除");
        row.append(&label);
        row.append(&rescan);
        row.append(&del);
        list.append(&row);

        {
            let on_r = on_rescan.clone();
            let sid = s.id.to_string();
            let path = path.clone();
            rescan.connect_clicked(move |_| {
                on_r(&sid, &path);
            });
        }
        let db_d = db.clone();
        let list_c = list.clone();
        let on_d = on_changed.clone();
        let on_rescan_c = on_rescan.clone();
        let scan_running_c = scan_running.clone();
        del.connect_clicked(move |_| {
            if let Some(d) = db_d.as_ref() {
                d.delete_source(&s.id.to_string());
            }
            on_d();
            rebuild(&list_c, &db_d, &on_d, &on_rescan_c, &scan_running_c);
        });
    }
}

pub fn open(
    parent: &adw::ApplicationWindow,
    db: Option<DbActor>,
    on_changed: impl Fn() + 'static,
    on_rescan: impl Fn(&str, &str) + 'static,
) {
    let scan_running = std::rc::Rc::new(std::cell::Cell::new(false));
    let win = adw::Window::builder()
        .title("库来源管理")
        .transient_for(parent)
        .modal(true)
        .default_width(560)
        .default_height(420)
        .build();
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 8);
    outer.set_margin_top(12);
    outer.set_margin_bottom(12);
    outer.set_margin_start(12);
    outer.set_margin_end(12);
    let hint = gtk::Label::new(Some("已配置的库来源（删除后可重新扫描添加）："));
    hint.set_halign(gtk::Align::Start);
    outer.append(&hint);
    let list = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .build();
    outer.append(&scroll);
    win.set_child(Some(&outer));

    let db_c = db.clone();
    let on_c: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(on_changed);
    let on_rescan_rc: std::rc::Rc<dyn Fn(&str, &str)> = std::rc::Rc::new(on_rescan);
    rebuild(&list, &db_c, &on_c, &on_rescan_rc, &scan_running);
    win.present();
}
