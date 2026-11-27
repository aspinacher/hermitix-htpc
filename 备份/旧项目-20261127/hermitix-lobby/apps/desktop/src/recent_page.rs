//! 最近游玩首页（E9-T05）。
use gtk::prelude::*;

#[derive(Debug, Clone)]
pub struct RecentPage {
    pub container: gtk::Box,
    pub list: gtk::Box,
}

#[derive(Debug, Clone)]
pub struct RecentEntry {
    pub title: String,
    pub started_at: String,
    pub duration_secs: i64,
}

pub fn new() -> RecentPage {
    let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let header = gtk::HeaderBar::new();
    let title = gtk::Label::new(Some("最近游玩"));
    header.set_title_widget(Some(&title));

    let list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    list.set_margin_top(16);
    list.set_margin_bottom(16);
    list.set_margin_start(16);
    list.set_margin_end(16);
    let empty = gtk::Label::new(Some("还没有游玩记录 — 开始游戏后此处会显示"));
    empty.set_valign(gtk::Align::Center);
    empty.set_vexpand(true);
    list.append(&empty);

    container.append(&header);
    container.append(&list);

    RecentPage { container, list }
}

/// 刷新最近游玩列表。
pub fn refresh(page: &RecentPage, entries: &[RecentEntry]) {
    while let Some(child) = page.list.first_child() {
        page.list.remove(&child);
    }
    if entries.is_empty() {
        let empty = gtk::Label::new(Some("还没有游玩记录"));
        empty.set_valign(gtk::Align::Center);
        empty.set_vexpand(true);
        page.list.append(&empty);
        return;
    }
    for e in entries {
        let mins = e.duration_secs / 60;
        let row = gtk::Label::new(Some(&format!(
            "{}\n{} 分钟 · {}",
            e.title, mins, e.started_at
        )));
        row.set_halign(gtk::Align::Start);
        row.set_wrap(true);
        row.add_css_class("card");
        row.set_margin_bottom(8);
        page.list.append(&row);
    }
}
