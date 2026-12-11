//! 域占位页面工厂（总览 + 五域：视频/图片/音乐/书籍/游戏 + 学习）。
//!
//! 布局改版：每页统一「页头（标题+说明+动作区）→ 分区卡片 → 反馈行」结构；
//! 总览提供五域快捷入口（走窗口级 win.navigate action，与侧栏同源）；
//! 各域给出可辨识的内容骨架（网格/列表/筛选条），而非裸文字占位。
//! 业务数据接线归各域 crate（M1+ 批次，经 §9.3 UiMsg 通道）。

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
/// 学习域 id（域 crate `hermitix-learn`；批次 RT-10 学习页 UI）。
pub const LEARN_ID: &str = "learn";

/// 系统页 id（B-2b 弹窗页内化：登录页与设置页入内容栈，壳层头部按钮经
/// win.navigate 切页；关于并入设置页小节，不再有独立模态窗）。
pub const LOGIN_ID: &str = "login";
pub const SETTINGS_ID: &str = "settings";

/// 页面注册表（纯数据，单一事实源）：导航分组与页面工厂共用，单测不构造 GTK 控件。
pub const PAGES: &[(&str, &str)] = &[
    (HOME_ID, "总览"),
    (VIDEO_ID, "视频"),
    (PHOTOS_ID, "图片"),
    (MUSIC_ID, "音乐"),
    (BOOKS_ID, "书籍"),
    (GAMES_ID, "游戏"),
    (LEARN_ID, "学习"),
    (LOGIN_ID, "登录"),
    (SETTINGS_ID, "设置"),
];

/// 占位内容页（前七项：总览 + 五域 + 学习）；登录/设置页由壳层持上下文构建（B-2b）。
///
/// 注：const 上下文不支持切片索引（E0658），故用 fn 暴露同一事实源切片。
fn domain_entries() -> &'static [(&'static str, &'static str)] {
    &PAGES[..7]
}

/// 侧栏**图标栏折叠态**的条目字形（㊿+15轮 · 调研库清单⑧「<960px 侧栏折叠为图标栏」）。
///
/// 口径：
/// - 中文标签取**首字**（总览→总、视频→视）；
/// - ASCII 标签取**首字母并大写**（Videos→V）；
/// - 空标签 → `?`（**禁空字形**，避免图标栏出现不可点空白）。
///
/// 为何用首字而非图标资源：项目**零图标资产**，引入图标字体/图片等于新增依赖与资源管线 →
/// **首字 + tooltip 全名** 是零依赖且可读的最简形态（tooltip 保留完整名）。
pub fn nav_item_glyph(label: &str) -> String {
    let trimmed = label.trim();
    let Some(first) = trimmed.chars().next() else {
        return "?".to_string();
    };
    if first.is_ascii_alphabetic() {
        return first.to_ascii_uppercase().to_string();
    }
    first.to_string()
}

/// 侧栏导航分区（2026-12-04 改版）：一级入口平铺无标签（总览/学习），
/// 二级分组带标签（媒体库五域）；系统页（登录/设置）不再混排导航区，
/// 由侧栏底部系统区呈现（`nav_system_entries`）。
/// 导航条目 id → 显示名（㊿+15轮 · 图标栏折叠态恢复/切换文案用）。
///
/// 口径：取 `nav_sections()` 与 `nav_system_entries()` 两张表的**显示名**；
/// 未命中 → 返回 id 本身（**禁空文案**，避免按钮无字）。
pub fn nav_label_for(id: &'static str) -> &'static str {
    for section in nav_sections() {
        for (item_id, label) in section.items {
            if *item_id == id {
                return label;
            }
        }
    }
    for (system_id, label) in nav_system_entries() {
        if *system_id == id {
            return label;
        }
    }
    // 未命中：返回 id 本身（**禁空文案**，按钮不留白）。
    id
}

pub struct NavSection {
    /// 分区标签（None=一级平铺区，不渲染组标签）。
    pub label: Option<&'static str>,
    /// 分区条目（id, 显示名）。
    pub items: &'static [(&'static str, &'static str)],
}

/// 导航分区（id, 显示名）——改版后 IA：总览 + 媒体库五域 + 学习；
/// 系统页见 `nav_system_entries`（侧栏底部系统区）。
pub fn nav_sections() -> Vec<NavSection> {
    vec![
        NavSection {
            label: None,
            items: &PAGES[0..1],
        },
        NavSection {
            label: Some("媒体库"),
            items: &PAGES[1..6],
        },
        NavSection {
            label: None,
            items: &PAGES[6..7],
        },
    ]
}

/// 侧栏底部系统区（登录/设置）：与导航项同动作（win.navigate）但低视觉权重
/// （hermitix-nav-foot），防账号/设置入口与内容导航混权。
pub fn nav_system_entries() -> &'static [(&'static str, &'static str)] {
    &PAGES[7..]
}

/// 各域占位页清单（id, 导航显示名, 页面根）——工厂按注册表分派，防漏页。
/// 登录/设置页不在其列：两者需 app 注入上下文（登录桥/主题/服务端），由
/// 壳层 build 时单独构建并入栈（B-2b 弹窗页内化）。
/// 批次 C-1：视频页可传入已构建的 `MediaPage`（分类管理 UI 闭环）；None=回落
/// 原占位骨架（渠道未启用媒体接线时保持可导航）。
/// 批次 RT-3：书籍页经 `open_reader` 唤起沉浸阅读器窗（壳层注入 present 闭包）；
/// None=书籍域阅读接线未启用（RT-4 翻转），入口给显式未启用反馈，禁假功能。
/// 批次 RT-11：学习页传入壳层构建的 `LearnPage`（学习域 UI 闭环 + app 桥接线
/// 后经 PageContexts.learn 注入生产执行器）——学习页恒入栈（与设置页同定位）。
pub fn domain_pages(
    media: Option<&crate::media::MediaPage>,
    open_reader: Option<std::rc::Rc<dyn Fn()>>,
    learn: &crate::learn::LearnPage,
    vision: Option<&crate::vision::VisionPage>,
    music: Option<&crate::music::MusicPage>,
) -> Vec<(&'static str, &'static str, Widget)> {
    domain_entries()
        .iter()
        .map(|(id, label)| {
            let page = match *id {
                HOME_ID => home_page(),
                VIDEO_ID => match media {
                    Some(media_page) => media_page.page.clone().upcast(),
                    None => video_page(),
                },
                MUSIC_ID => match music {
                    Some(music_page) => music_page.page.clone().upcast(),
                    None => music_page(),
                },
                PHOTOS_ID => match vision {
                    Some(vision_page) => vision_page.page.clone().upcast(),
                    None => photos_page(),
                },
                BOOKS_ID => books_page(open_reader.clone()),
                GAMES_ID => games_page(),
                LEARN_ID => learn.page.clone().upcast(),
                _ => unreachable!("页面注册表存在未实现的工厂：{id}"),
            };
            (*id, *label, page)
        })
        .collect()
}

/// 启动落位解析（Q1 余项 last_active_domain 恢复）：请求 id 命中域页注册表
/// （前七项：总览 + 五域 + 学习）才原样采用；未知名 / None 一律回落总览
/// （HOME_ID）——登录/设置系统页不记录、不恢复（壳层恢复只认内容域页）。
///
/// 词汇单一事实源 = 本注册表（PAGES 前七项）；core 配置层原样承接
/// [shell] last_active_domain 字符串，过滤在本壳层单点完成。
pub fn resolve_start_domain(requested: Option<&str>) -> &'static str {
    let requested = match requested {
        Some(id) if !id.trim().is_empty() => id.trim(),
        _ => return HOME_ID,
    };
    domain_entries()
        .iter()
        .find(|(id, _)| *id == requested)
        .map(|(id, _)| *id)
        .unwrap_or(HOME_ID)
}

/// 内容域页 id 列表（⑩轮 · 导航二分判据用；**与 `PAGES` 前七项同源**，
/// 禁另写一份域 id 表）。
pub fn domain_ids() -> Vec<&'static str> {
    domain_entries().iter().map(|(id, _)| *id).collect()
}

/// 域路由注册表装配点（⑩轮 · 05 §1.2「域自注册」）：
///
/// **单一装配点**——壳层构建时取本表注册域路由声明；各页**禁自报**（禁造第二份路由表）。
/// key = 域 id，value = 该域路由声明切片（core::router 单一事实源）。
pub fn domain_route_decls() -> Vec<(&'static str, &'static [hermitix_core::router::RouteDecl])> {
    vec![(
        hermitix_core::router::MEDIA_DOMAIN.0,
        hermitix_core::router::MEDIA_ROUTES,
    )]
}

/// 域内路由恢复判据（09 轮 · 05 §1.3「页栈只持久化 `last_route`，回域时重建栈并
/// 落到该路由」）：
///
/// - `requested` 命中该域路由声明 → 原样采用；
/// - 未命中 / None → 落该域**默认页**（注册表首项）；该域无声明 → None（**禁造默认页**）。
///
/// 词汇校验**只在壳层单点**（core 不复制路由表）；本函数是壳层装配的纯判据部分。
pub fn resolve_start_route(
    decls: &'static [hermitix_core::router::RouteDecl],
    requested: Option<&str>,
) -> Option<&'static str> {
    let requested = requested.map(str::trim).filter(|id| !id.is_empty());
    if let Some(id) = requested {
        if let Some(decl) = hermitix_core::router::resolve_route(decls, id) {
            return Some(decl.id.0);
        }
    }
    hermitix_core::router::default_route(decls).map(|decl| decl.id.0)
}

/// 统一页头：标题 + 说明 + 动作区（右侧）+ 反馈行。
/// 登录/设置页（B-2b）与域页共用同一页头结构，保证页族视觉一致。
pub(crate) fn page_header(title: &str, subtitle: &str, actions: &[(&str, bool)]) -> (Box, Label) {
    let page = Box::new(Orientation::Vertical, 16);
    page.add_css_class("hermitix-page");
    page.set_hexpand(true);
    page.set_vexpand(true);

    let head = Box::new(Orientation::Horizontal, 12);
    head.add_css_class("hermitix-page-header");
    let texts = Box::new(Orientation::Vertical, 4);
    let title_label = Label::new(Some(title));
    title_label.set_halign(Align::Start);
    title_label.add_css_class("hermitix-page-title");
    let subtitle_label = Label::new(Some(subtitle));
    subtitle_label.set_halign(Align::Start);
    subtitle_label.add_css_class("hermitix-caption");
    texts.append(&title_label);
    texts.append(&subtitle_label);
    texts.set_hexpand(true);
    head.append(&texts);

    for (label, primary) in actions {
        let btn = Button::with_label(label);
        btn.add_css_class(if *primary {
            "hermitix-btn"
        } else {
            "hermitix-btn-ghost"
        });
        head.append(&btn);
    }
    page.append(&head);

    let hint = Label::new(Some(" "));
    hint.set_halign(Align::Start);
    hint.add_css_class("hermitix-hint");
    page.append(&hint);
    (page, hint)
}

/// 分区卡：标题 + 内容槽（登录/设置页复用）。
pub(crate) fn section(title: &str) -> (Box, Box) {
    let card = Box::new(Orientation::Vertical, 12);
    card.add_css_class("hermitix-section");
    let title_label = Label::new(Some(title));
    title_label.set_halign(Align::Start);
    title_label.add_css_class("hermitix-section-title");
    card.append(&title_label);
    let slot = Box::new(Orientation::Vertical, 8);
    card.append(&slot);
    (card, slot)
}

/// 导航快捷按钮：与侧栏共用 win.navigate action。
fn navigate_button(id: &'static str, label: &str) -> Button {
    let btn = Button::builder()
        .label(label)
        .action_name("win.navigate")
        .action_target(&id.to_variant())
        .build();
    btn.add_css_class("hermitix-btn-ghost");
    btn
}

/// 总览：欢迎卡 + 服务信息 + 五域快捷入口 + 最近条目。
fn home_page() -> Widget {
    let (page, _hint) = page_header("总览", "融合五域媒体中心 · 桌面客户端", &[("刷新", false)]);

    let hero = Box::new(Orientation::Vertical, 8);
    hero.add_css_class("hermitix-hero");
    let welcome = Label::new(Some("欢迎使用 Hermitix"));
    welcome.set_halign(Align::Start);
    welcome.add_css_class("hermitix-page-title");
    let detail = Label::new(Some("服务 127.0.0.1:18080 · 本地缓存就绪"));
    detail.set_halign(Align::Start);
    detail.add_css_class("hermitix-caption");
    hero.append(&welcome);
    hero.append(&detail);
    page.append(&hero);

    let (quick_card, quick_slot) = section("快捷入口");
    let grid = gtk4::FlowBox::new();
    grid.set_max_children_per_line(3);
    grid.set_min_children_per_line(2);
    grid.set_column_spacing(12);
    grid.set_row_spacing(12);
    for (id, label, desc) in [
        (PHOTOS_ID, "图片", "相册与幻灯片"),
        (MUSIC_ID, "音乐", "曲目与歌单"),
        (BOOKS_ID, "书籍", "书架与阅读"),
        (VIDEO_ID, "视频", "媒体库 · 外链"),
        (GAMES_ID, "游戏", "模拟器 · 外链"),
        (LEARN_ID, "学习", "卡组与记忆卡"),
    ] {
        let card = Box::new(Orientation::Vertical, 6);
        card.add_css_class("hermitix-quick-card");
        let name = Label::new(Some(label));
        name.set_halign(Align::Start);
        name.add_css_class("hermitix-body");
        let description = Label::new(Some(desc));
        description.set_halign(Align::Start);
        description.add_css_class("hermitix-caption");
        let btn = navigate_button(id, "进入");
        card.append(&name);
        card.append(&description);
        card.append(&btn);
        grid.append(&card);
    }
    quick_slot.append(&grid);
    page.append(&quick_card);

    let (recent_card, recent_slot) = section("最近条目（占位）");
    for text in ["尚无最近访问记录", "接入域数据后展示最近图片 / 曲目 / 书册"]
    {
        let label = Label::new(Some(text));
        label.set_halign(Align::Start);
        label.add_css_class("hermitix-caption");
        recent_slot.append(&label);
    }
    page.append(&recent_card);

    page.upcast()
}

/// 视频域：筛选条 + 媒体卡网格。
fn video_page() -> Widget {
    let (page, hint) = page_header(
        "视频",
        "媒体播放页 · 占位（接线归 hermitix-media）",
        &[("扫描媒体库", false)],
    );
    let (filters_card, filters_slot) = section("筛选");
    let filters = gtk4::Box::new(Orientation::Horizontal, 8);
    for label in ["全部", "电影", "剧集"] {
        let btn = Button::with_label(label);
        btn.add_css_class("hermitix-chip");
        let hint = hint.clone();
        let name = label.to_string();
        btn.connect_clicked(move |_| hint.set_text(&format!("筛选：{name}（媒体库接线随批次）")));
        filters.append(&btn);
    }
    filters_slot.append(&filters);
    page.append(&filters_card);

    let (grid_card, grid_slot) = section("媒体条目");
    let grid = gtk4::FlowBox::new();
    grid.set_max_children_per_line(3);
    grid.set_min_children_per_line(2);
    grid.set_column_spacing(12);
    grid.set_row_spacing(12);
    for title in ["影片一", "影片二", "剧集一"] {
        let card = Box::new(Orientation::Vertical, 8);
        card.add_css_class("hermitix-media-card");
        let label = Label::new(Some(title));
        label.add_css_class("hermitix-body");
        let hint = hint.clone();
        let name = title.to_string();
        let gesture = gtk4::GestureClick::new();
        gesture.connect_pressed(move |_, _, _, _| {
            hint.set_text(&format!("打开：{name}（播放器 Guard 见 02 §5.1）"));
        });
        card.add_controller(gesture);
        card.append(&label);
        grid.append(&card);
    }
    grid_slot.append(&grid);
    page.append(&grid_card);
    page.upcast()
}

/// 图片域：相册卡片网格 + 扫描动作。
fn photos_page() -> Widget {
    let (page, hint) = page_header(
        "图片",
        "相册网格 · 占位（接线归 hermitix-vision）",
        &[("扫描照片库", false)],
    );
    let (card, slot) = section("相册");
    let grid = gtk4::FlowBox::new();
    grid.set_max_children_per_line(3);
    grid.set_min_children_per_line(2);
    grid.set_column_spacing(12);
    grid.set_row_spacing(12);
    for i in 1..=3u32 {
        let album = Box::new(Orientation::Vertical, 8);
        album.add_css_class("hermitix-media-card");
        let label = Label::new(Some(&format!("相册 {i}")));
        label.add_css_class("hermitix-body");
        let hint = hint.clone();
        let gesture = gtk4::GestureClick::new();
        gesture.connect_pressed(move |_, _, _, _| {
            hint.set_text(&format!("已选择：相册 {i}（详情浮层随批次接入）"));
        });
        album.add_controller(gesture);
        album.append(&label);
        grid.append(&album);
    }
    slot.append(&grid);
    page.append(&card);
    page.upcast()
}

/// 音乐域：曲目列表 + 播放全部动作。
fn music_page() -> Widget {
    let (page, hint) = page_header(
        "音乐",
        "曲目列表 · 占位（接线归 hermitix-music）",
        &[("播放全部", true)],
    );
    let (card, slot) = section("曲目");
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
    slot.append(&list);
    page.append(&card);
    page.upcast()
}

/// 书籍域：书架列表（本地演示，不触库）+ 阅读器入口（RT-3）。
/// `open_reader` = 壳层注入的沉浸阅读器 present 闭包（None=未启用，显式反馈）。
fn books_page(open_reader: Option<std::rc::Rc<dyn Fn()>>) -> Widget {
    let (page, hint) = page_header(
        "书籍",
        "书架与阅读器 · 占位（阅读管线随 RT-4 接线）",
        &[("检索", false)],
    );
    let (card, slot) = section("书架");

    // 阅读器入口（RT-3）：沉浸全屏阅读窗由壳层持有；None 时给显式未启用
    // 反馈（同媒体页 Option 范式：无桥不假装可用）。
    let open_row = Box::new(Orientation::Horizontal, 8);
    let open_button = Button::with_label("打开阅读器");
    open_button.add_css_class("hermitix-btn");
    let hint_for_open = hint.clone();
    open_button.connect_clicked(move |_| match &open_reader {
        Some(open) => open(),
        None => hint_for_open.set_text("阅读器未启用：书籍域阅读接线随 RT-4 批次交付"),
    });
    open_row.append(&open_button);
    let open_caption = Label::new(Some("沉浸全屏 · 排版四旋钮 · 翻页三输入 · 跟读面板"));
    open_caption.add_css_class("hermitix-caption");
    open_caption.set_halign(Align::Start);
    open_row.append(&open_caption);
    slot.append(&open_row);

    let row = Box::new(Orientation::Horizontal, 8);
    let entry = Entry::new();
    entry.set_placeholder_text(Some("输入书名加入书架（本地演示）"));
    entry.set_hexpand(true);
    entry.add_css_class("hermitix-entry");
    let add_btn = Button::with_label("加入书架");
    add_btn.add_css_class("hermitix-btn");
    row.append(&entry);
    row.append(&add_btn);
    slot.append(&row);

    let list = ListBox::new();
    list.add_css_class("hermitix-list");
    slot.append(&list);
    page.append(&card);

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

/// 游戏域：模拟器模板列表 + 刷新动作。
fn games_page() -> Widget {
    let (page, hint) = page_header(
        "游戏",
        "模拟器模板 · 占位（接线归 hermitix-lobby）",
        &[("刷新模板", false)],
    );
    let (card, slot) = section("可用模板");
    let list = ListBox::new();
    list.add_css_class("hermitix-list");
    for name in ["模板一", "模板二", "模板三"] {
        let label = Label::new(Some(name));
        label.set_halign(Align::Start);
        list.append(&label);
    }
    let hint = hint.clone();
    list.connect_row_activated(move |_, row| {
        let name = row
            .child()
            .and_downcast::<Label>()
            .map(|l| l.text().to_string())
            .unwrap_or_default();
        hint.set_text(&format!(
            "已选择模板：{name}（接口 /api/emulators/templates）"
        ));
    });
    slot.append(&list);
    page.append(&card);
    page.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ㊿+15轮：导航 id → 显示名（未命中回退 id 本身，**禁空文案**）。
    #[test]
    fn nav_label_for_resolves_known_ids_and_falls_back_to_id() {
        assert_eq!(nav_label_for(HOME_ID), "总览");
        assert_eq!(nav_label_for(LOGIN_ID), "登录");
        assert_eq!(nav_label_for("nope"), "nope");
    }

    /// ㊿+15轮：图标栏折叠态字形（中文首字 / ASCII 首字母大写 / 空→?）。
    #[test]
    fn nav_item_glyph_takes_first_char_and_never_empty() {
        assert_eq!(nav_item_glyph("总览"), "总");
        assert_eq!(nav_item_glyph("视频"), "视");
        assert_eq!(nav_item_glyph("Videos"), "V");
        assert_eq!(nav_item_glyph("  学习  "), "学");
        assert_eq!(nav_item_glyph(""), "?");
        assert_eq!(nav_item_glyph("   "), "?");
    }

    #[test]
    fn nav_sections_cover_home_five_domains_and_learn() {
        let sections = nav_sections();
        let ids: Vec<&str> = sections
            .iter()
            .flat_map(|section| section.items.iter().map(|(id, _)| *id))
            .collect();
        assert_eq!(
            ids,
            vec![HOME_ID, VIDEO_ID, PHOTOS_ID, MUSIC_ID, BOOKS_ID, GAMES_ID, LEARN_ID],
            "改版后 IA：总览 + 媒体库五域 + 学习（系统页移底部系统区）"
        );
        // 一级区无标签（总览/学习），媒体库带标签——视觉层级分权。
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].label, None);
        assert_eq!(sections[1].label, Some("媒体库"));
        assert_eq!(sections[2].label, None);
        let system = nav_system_entries();
        assert_eq!(system.len(), 2, "底部系统区=登录/设置两入口");
        assert_eq!(system[0].0, LOGIN_ID);
        assert_eq!(system[1].0, SETTINGS_ID);
    }

    #[test]
    fn domain_pages_match_nav_registry() {
        // 纯数据对账（防漏页）：不构造 GTK 控件，测试可在无显示环境运行。
        let mut nav_ids: Vec<&str> = nav_sections()
            .iter()
            .flat_map(|section| section.items.iter().map(|(id, _)| *id))
            .collect();
        nav_ids.extend(nav_system_entries().iter().map(|(id, _)| *id));
        let page_ids: Vec<&str> = PAGES.iter().map(|(id, _)| *id).collect();
        assert_eq!(nav_ids, page_ids);
        // 登录/设置页由壳层持上下文构建，不在占位工厂清单内（B-2b）。
        assert_eq!(page_ids.len(), 9);
        assert_eq!(domain_entries().len(), 7);
        assert!(!domain_entries().iter().any(|(id, _)| *id == LOGIN_ID));
        assert!(!domain_entries().iter().any(|(id, _)| *id == SETTINGS_ID));
    }

    /// Q1 余项：启动落位解析——域页 id 原样恢复；未知名/空/系统页回落总览。
    /// 09 轮：域内路由恢复判据（正例=命中采用；反例=未知名/空/无声明 → 默认页或 None）。
    #[test]
    fn resolve_start_route_falls_back_to_domain_default() {
        let media = hermitix_core::router::MEDIA_ROUTES;
        // 正例①：命中 → 原样采用。
        assert_eq!(
            resolve_start_route(media, Some("media.player")),
            Some("media.player")
        );
        // 正例②：无记录 → 落域默认页（media.library）。
        assert_eq!(resolve_start_route(media, None), Some("media.library"));
        // 反例①：未知名 → 落默认页（**禁回落猜路由**）。
        assert_eq!(
            resolve_start_route(media, Some("media.nope")),
            Some("media.library")
        );
        // 反例②：空白串 → 落默认页。
        assert_eq!(
            resolve_start_route(media, Some("   ")),
            Some("media.library")
        );
        // 反例③：域无路由声明 → None（**禁造默认页**）。
        let empty: &[hermitix_core::router::RouteDecl] = &[];
        assert_eq!(resolve_start_route(empty, Some("media.player")), None);
    }

    #[test]
    fn resolve_start_domain_filters_unknown_and_system_pages() {
        for id in [
            VIDEO_ID, PHOTOS_ID, MUSIC_ID, BOOKS_ID, GAMES_ID, LEARN_ID, HOME_ID,
        ] {
            assert_eq!(resolve_start_domain(Some(id)), id, "域页 id 应原样恢复");
        }
        // 大小写不收编（页面 id 是精确 token，禁模糊匹配）。
        assert_eq!(resolve_start_domain(Some("Video")), HOME_ID);
        // 空白防御性收编：core 解析已 trim，本层再 trim 是二道防线（不改变语义）。
        assert_eq!(resolve_start_domain(Some(" video ")), VIDEO_ID);
        // 系统页（登录/设置）不记录不恢复。
        assert_eq!(resolve_start_domain(Some(LOGIN_ID)), HOME_ID);
        assert_eq!(resolve_start_domain(Some(SETTINGS_ID)), HOME_ID);
        // 未知名 / None / 空串一律回落总览（反「假恢复」）。
        assert_eq!(resolve_start_domain(Some("workspace")), HOME_ID);
        assert_eq!(resolve_start_domain(Some("")), HOME_ID);
        assert_eq!(resolve_start_domain(None), HOME_ID);
    }
}
