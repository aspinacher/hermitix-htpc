//! 域占位页面工厂（总览 + 五域：视频/图片/音乐/书籍/游戏）。
//!
//! 职责：仅结构与交互样本（常用控件 + 事件处理示范），零业务判断——
//! 业务数据接线归各域 crate（M1+ 批次，经 §9.3 UiMsg 通道）。每页 ≤400 行
//! 纪律在域真实化时拆分为 `ui/<x>_page.rs` 独立模块。

use gtk4::prelude::*;
use gtk4::{Align, Box, Button, Entry, Label, ListBox, Orientation, Widget};

/// 总览页 id（默认落位）。
pub const HOME_ID: &str = "home";

/// 五域 id 常量（与 crate 特性名对应：video→media/photos→vision/music/book/games→lobby）。
pub const VIDEO_ID: &str = "video";
pub const PHOTOS_ID: &str = "photos";
pub const MUSIC_ID: &str = "music";
pub const BOOKS_ID: &str = "books";
pub const GAMES_ID: &str = "games";

/// 页面注册表（纯数据，单一事实源）：导航分组与页面工厂共用，单测不构造 GTK 控件。
pub const PAGES: &[(&str, &str)] = &[
    (HOME_ID, "总览"),
    (VIDEO_ID, "视频"),
    (PHOTOS_ID, "图片"),
    (MUSIC_ID, "音乐"),
    (BOOKS_ID, "书籍"),
    (GAMES_ID, "游戏"),
];

/// 导航分组（id, 显示名）——融合后 IA：总览 + 媒体库五域。
pub fn nav_groups() -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    vec![("总览", vec![PAGES[0]]), ("媒体库", PAGES[1..].to_vec())]
}

/// 各域页面清单（id, 导航显示名, 页面根）——工厂按注册表分派，防漏页。
pub fn domain_pages() -> Vec<(&'static str, &'static str, Widget)> {
    PAGES
        .iter()
        .map(|(id, label)| {
            let page = match *id {
                HOME_ID => home_page(),
                VIDEO_ID => video_page(),
                PHOTOS_ID => photos_page(),
                MUSIC_ID => music_page(),
                BOOKS_ID => books_page(),
                GAMES_ID => games_page(),
                _ => unreachable!("页面注册表存在未实现的工厂：{id}"),
            };
            (*id, *label, page)
        })
        .collect()
}

/// 页面脚手架：纵向容器 + 页标题 + 副标题 + 反馈行（交互回执统一落反馈行）。
fn scaffold(title: &str, subtitle: &str) -> (Box, Label) {
    let page = Box::new(Orientation::Vertical, 12);
    page.add_css_class("hermitix-page");
    page.set_hexpand(true);
    page.set_vexpand(true);

    let title_label = Label::new(Some(title));
    title_label.set_halign(Align::Start);
    title_label.add_css_class("hermitix-page-title");
    page.append(&title_label);

    let subtitle_label = Label::new(Some(subtitle));
    subtitle_label.set_halign(Align::Start);
    subtitle_label.add_css_class("hermitix-caption");
    page.append(&subtitle_label);

    let hint = Label::new(Some(" "));
    hint.set_halign(Align::Start);
    hint.add_css_class("hermitix-body");
    page.append(&hint);
    (page, hint)
}

/// 卡片容器（surface + border + 12px 圆角；四布局媒体卡随 ADR-006 批次提升）。
fn card() -> Box {
    let card = Box::new(Orientation::Vertical, 8);
    card.add_css_class("hermitix-card");
    card
}

/// 总览：欢迎语 + 四域指标占位卡 + 服务器地址连接交互（网络接线随 net 批次）。
fn home_page() -> Widget {
    let (page, hint) = scaffold("总览", "融合五域媒体中心 · 桌面客户端");

    let metrics = Box::new(Orientation::Horizontal, 12);
    for (name, value) in [("图片", "—"), ("音乐", "—"), ("书籍", "—"), ("视频", "—")]
    {
        let c = card();
        let name_label = Label::new(Some(name));
        name_label.set_halign(Align::Start);
        name_label.add_css_class("hermitix-caption");
        let value_label = Label::new(Some(value));
        value_label.set_halign(Align::Start);
        value_label.add_css_class("hermitix-metric-value");
        c.append(&name_label);
        c.append(&value_label);
        c.set_hexpand(true);
        metrics.append(&c);
    }
    page.append(&metrics);

    let server_card = card();
    let server_title = Label::new(Some("服务器"));
    server_title.set_halign(Align::Start);
    server_title.add_css_class("hermitix-body");
    server_card.append(&server_title);

    let row = Box::new(Orientation::Horizontal, 8);
    let entry = Entry::new();
    entry.set_text("http://127.0.0.1:18080");
    entry.set_hexpand(true);
    entry.add_css_class("hermitix-entry");
    let connect_btn = Button::new();
    connect_btn.set_label("连接");
    connect_btn.add_css_class("hermitix-btn");
    let hint = hint.clone();
    let entry_for_click = entry.clone();
    connect_btn.connect_clicked(move |_| {
        let addr = entry_for_click.text().to_string();
        hint.set_text(&format!(
            "连接动作已受理：{addr}（网络接线随 hermitix-net 批次启用）"
        ));
    });
    row.append(&entry);
    row.append(&connect_btn);
    server_card.append(&row);
    page.append(&server_card);

    page.upcast()
}

/// 视频域占位。
fn video_page() -> Widget {
    let (page, hint) = scaffold("视频", "媒体播放页 · 占位（接线归 hermitix-media）");
    let btn = Button::new();
    btn.set_label("打开播放器（占位）");
    btn.add_css_class("hermitix-btn");
    let hint = hint.clone();
    btn.connect_clicked(move |_| {
        hint.set_text(
            "播放器三域 Guard（GpuExclusive/AudioExclusive/Fullscreen）随 02 §5.1 批次接入",
        );
    });
    page.append(&btn);
    page.upcast()
}

/// 图片域占位：三封面卡点击选择样本。
fn photos_page() -> Widget {
    let (page, hint) = scaffold("图片", "相册网格 · 占位（接线归 hermitix-vision）");
    let grid = gtk4::FlowBox::new();
    grid.set_max_children_per_line(3);
    grid.set_min_children_per_line(3);
    grid.set_column_spacing(12);
    grid.set_row_spacing(12);
    for i in 1..=3u32 {
        let c = card();
        c.set_size_request(160, 120);
        let label = Label::new(Some(&format!("相册 {i}")));
        label.add_css_class("hermitix-body");
        c.append(&label);
        let hint = hint.clone();
        let gesture = gtk4::GestureClick::new();
        gesture.connect_pressed(move |_, _, _, _| {
            hint.set_text(&format!("已选择：相册 {i}（详情浮层随批次接入）"));
        });
        c.add_controller(gesture);
        grid.append(&c);
    }
    page.append(&grid);
    page.upcast()
}

/// 音乐域占位：ListBox 行选择样本。
fn music_page() -> Widget {
    let (page, hint) = scaffold("音乐", "曲目列表 · 占位（接线归 hermitix-music）");
    let list = ListBox::new();
    list.add_css_class("hermitix-list");
    for title in ["曲目一", "曲目二", "曲目三"] {
        let row_label = Label::new(Some(title));
        row_label.set_halign(Align::Start);
        list.append(&row_label);
    }
    let hint = hint.clone();
    list.connect_row_activated(move |_, row| {
        let title = row
            .child()
            .and_downcast::<Label>()
            .map(|l| l.text().to_string())
            .unwrap_or_default();
        hint.set_text(&format!(
            "试播请求已受理：{title}（音频互斥裁决见 02 §5.1）"
        ));
    });
    page.append(&list);
    page.upcast()
}

/// 书籍域占位：Entry + List 增删交互样本（本地演示，不触库）。
fn books_page() -> Widget {
    let (page, hint) = scaffold("书籍", "书架与阅读器 · 占位（接线归 hermitix-book）");
    let row = Box::new(Orientation::Horizontal, 8);
    let entry = Entry::new();
    entry.set_placeholder_text(Some("输入书名加入书架（本地演示）"));
    entry.set_hexpand(true);
    entry.add_css_class("hermitix-entry");
    let add_btn = Button::new();
    add_btn.set_label("加入书架");
    add_btn.add_css_class("hermitix-btn");
    row.append(&entry);
    row.append(&add_btn);
    page.append(&row);

    let list = ListBox::new();
    list.add_css_class("hermitix-list");
    page.append(&list);

    let hint = hint.clone();
    add_btn.connect_clicked(move |_| {
        let title = entry.text().to_string();
        if title.trim().is_empty() {
            hint.set_text("书名为空，未加入");
            return;
        }
        let row_label = Label::new(Some(&title));
        row_label.set_halign(Align::Start);
        list.append(&row_label);
        entry.set_text("");
        hint.set_text(&format!(
            "已加入书架：{title}（进度读写前置可见性校验见 SEC-04）"
        ));
    });
    page.upcast()
}

/// 游戏域占位。
fn games_page() -> Widget {
    let (page, hint) = scaffold("游戏", "模拟器模板 · 占位（接线归 hermitix-lobby）");
    let btn = Button::new();
    btn.set_label("检索模板（占位）");
    btn.add_css_class("hermitix-btn-ghost");
    let hint = hint.clone();
    btn.connect_clicked(move |_| {
        hint.set_text("模板接口 /api/emulators/templates，经 lobby 域批次接线");
    });
    page.append(&btn);
    page.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_groups_cover_home_and_five_domains() {
        let groups = nav_groups();
        let ids: Vec<&str> = groups
            .iter()
            .flat_map(|(_, items)| items.iter().map(|(id, _)| *id))
            .collect();
        assert_eq!(
            ids,
            vec![HOME_ID, VIDEO_ID, PHOTOS_ID, MUSIC_ID, BOOKS_ID, GAMES_ID]
        );
    }

    #[test]
    fn domain_pages_match_nav_registry() {
        // 纯数据对账（防漏页）：不构造 GTK 控件，测试可在无显示环境运行。
        let nav_ids: Vec<&str> = nav_groups()
            .iter()
            .flat_map(|(_, items)| items.iter().map(|(id, _)| *id))
            .collect();
        let page_ids: Vec<&str> = PAGES.iter().map(|(id, _)| *id).collect();
        assert_eq!(nav_ids, page_ids);
        assert_eq!(page_ids.len(), 6);
    }
}
