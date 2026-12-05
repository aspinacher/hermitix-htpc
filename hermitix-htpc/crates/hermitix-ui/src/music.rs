//! 音乐域页（2026-12-05 首批：曲库检索 + 收藏；播放后端未接线）。
//! 页面 music.tracks｜功能点 MUS-01/02｜契约锚点：盘点音乐领域 tracks GET
//! （q 检索、无 total → 空批/短批终止 D-TRACK-01）+ favorites POST/DELETE
//! （本地累积先行 + 在线 ack 尽力；D-MUS-01 读口 per-user 过滤）。
//!
//! 边界（诚实口径）：**播放按钮本批不接线**——域层 AudioOutput  trait 仅有测试
//!  FakeOutput，真播出后端（MUS-16 设备切换/互斥）未实现；按钮恒 disabled +
//!  态行明示「播放后端未接线」，禁假播放（不发起任何请求）。
//! 读写侧：检索=本地镜像优先（search_local），刷新=域 refresh_tracks_search
//! （服务端滚动翻页）；收藏=playlists::add_favorite/remove_favorite（本地
//! 事务 + outbox + 在线 ack）。
//!
//! 结构范式=学习页/图片页（Option<Ctx> 注入 + 双渠道门 music+lobby 缺一显式
//! 未启用）；纯函数族与 GTK 分层，单测不构造控件。

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;

use crate::pages::{page_header, section};

/// 曲目行投影（域 TrackRow 的 UI 镜像：标题/艺人/专辑/时长/收藏态）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackItem {
    pub id: String,
    pub title: String,
    pub artist_name: Option<String>,
    pub album_name: Option<String>,
    pub duration_seconds: Option<i64>,
    pub format: String,
    pub favorited: bool,
}

/// 艺人行投影（域 ArtistRow 的 UI 镜像；无封面字段 T-MUS-07）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtistItem {
    pub id: String,
    pub name: String,
}

/// 专辑行投影（域 AlbumRow 的 UI 镜像）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlbumItem {
    pub id: String,
    pub artist_id: String,
    pub name: String,
}

/// 音乐域请求（RT-11 同款两变体 + 收藏开关；域层执行归 app 桥）。
#[derive(Debug, Clone)]
pub enum MusicRequest {
    /// 检索（q 空=最近入库；镜像优先）。
    Search { q: String },
    /// 收藏清单（本地优先 + 离线兜底）。
    LoadFavorites,
    /// 收藏开关（桥按当前态定加/减）。
    ToggleFavorite { id: String },
    /// 浏览艺人清单（本地优先 + 离线兜底）。
    BrowseArtists,
    /// 浏览艺人下专辑（drill-down 一级）。
    BrowseAlbums { artist_id: String },
    /// 浏览专辑内曲目（drill-down 二级；曲目行复用曲库列表呈现）。
    BrowseAlbumTracks { album_id: String },
}

/// 音乐域事件（app 桥 → UI 回合）。
#[derive(Debug, Clone)]
pub enum MusicEvent {
    /// 曲目清单就绪（q=本次检索词，供空态文案区分）。
    TracksLoaded { q: String, items: Vec<TrackItem> },
    /// 收藏清单就绪（同上）。
    FavoritesLoaded { items: Vec<TrackItem> },
    /// 艺人清单就绪。
    ArtistsLoaded { items: Vec<ArtistItem> },
    /// 专辑清单就绪（drill 上下文由 UI 侧已选艺人承载）。
    AlbumsLoaded { items: Vec<AlbumItem> },
    /// 收藏开关结果（favorited=切换后新态）。
    FavoriteToggled { id: String, favorited: bool },
    /// 失败（request=人读请求名，message=服务端/本地原因）。
    Failed { request: String, message: String },
}

/// 请求执行器（app 注入）。
pub type MusicRequestFn = Rc<dyn Fn(MusicRequest, async_channel::Sender<MusicEvent>) + 'static>;

/// 音乐域上下文（app 组装层注入；None 字段显式未启用由页内反馈）。
#[derive(Clone)]
pub struct MusicPageContext {
    pub on_request: MusicRequestFn,
}

// ====== 纯函数（文案/时长/收藏态；单测覆盖） ======

/// 曲目行文案（标题 · 艺人 / 专辑；缺项不编造——艺人未知/无专辑明示）。
pub fn track_line(item: &TrackItem) -> String {
    let artist = item
        .artist_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("艺人未知");
    let album = item
        .album_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("无专辑");
    format!("{} · {} / {}", item.title, artist, album)
}

/// 时长文案（秒→ m:ss；None/负数=「时长未知」，T-MUS-08 扫描不写入恒缺省）。
pub fn duration_text(seconds: Option<i64>) -> String {
    match seconds {
        Some(total) if total >= 0 => {
            let minutes = total / 60;
            let secs = total % 60;
            format!("{minutes}:{secs:02}")
        }
        _ => "时长未知".to_string(),
    }
}

/// 收藏按钮标签（开关语义显式可读）。
pub fn favorite_label(favorited: bool) -> &'static str {
    if favorited {
        "★ 已收藏"
    } else {
        "☆ 收藏"
    }
}

/// 播放未接线态行（禁假播放的诚实边界；接线批摘除）。
pub fn play_disabled_hint() -> String {
    "播放后端未接线（域 AudioOutput 仅有测试替身；播出批接入）".to_string()
}

/// 艺人行文案（服务端极简实体：只有名字，T-MUS-07 无封面/描述）。
pub fn artist_line(item: &ArtistItem) -> String {
    item.name.clone()
}

/// 专辑行文案（专辑名；艺人名由 breadcrumb 承载，行内不重复）。
pub fn album_line(item: &AlbumItem) -> String {
    item.name.clone()
}

/// 面包屑行（drill 路径人读；None 段不编造）。
pub fn breadcrumb_text(view: MusicView, artist: Option<&str>, album: Option<&str>) -> String {
    let mut parts = vec!["音乐".to_string()];
    if view == MusicView::Artists || view == MusicView::Albums || view == MusicView::AlbumTracks {
        if let Some(name) = artist.filter(|s| !s.trim().is_empty()) {
            parts.push(name.to_string());
        }
    }
    if view == MusicView::AlbumTracks {
        if let Some(name) = album.filter(|s| !s.trim().is_empty()) {
            parts.push(name.to_string());
        }
    }
    parts.join(" / ")
}

/// 检索空态文案（q 空=曲库空；有 q=无命中）。
pub fn search_empty_text(q: &str) -> String {
    let trimmed = q.trim();
    if trimmed.is_empty() {
        "曲库为空（服务端未扫描或未登录；失败时会显式提示）".to_string()
    } else {
        format!("未找到与「{trimmed}」匹配的曲目")
    }
}

/// 页面视图（曲库检索/收藏/艺人/专辑/专辑曲目五态；drill 单向回退）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MusicView {
    /// 曲库检索（默认）。
    #[default]
    Tracks,
    /// 收藏清单。
    Favorites,
    /// 艺人清单。
    Artists,
    /// 艺人下专辑。
    Albums,
    /// 专辑内曲目。
    AlbumTracks,
}

// ====== 纯函数（文案/时长/收藏态；单测覆盖） ======

/// 音乐域页（Clone 为指针级克隆，供壳层持有与冒烟驱动）。
#[derive(Clone)]
pub struct MusicPage {
    pub(crate) page: gtk4::Box,
    pub(crate) search_entry: gtk4::Entry,
    pub(crate) search_button: gtk4::Button,
    pub(crate) favorites_button: gtk4::Button,
    pub(crate) tracks_button: gtk4::Button,
    /// 艺人浏览按钮（drill 入口）。
    pub(crate) artists_button: gtk4::Button,
    pub(crate) track_list: gtk4::ListBox,
    pub(crate) count_label: gtk4::Label,
    pub(crate) hint: gtk4::Label,
    /// 行 id 表（行序与 ListBox 子序一致；收藏切换按 id 定位）。
    pub(crate) row_ids: Rc<RefCell<Vec<String>>>,
    /// 当前视图 + 行收藏态（开关切换后回写）+ drill 已选艺人/专辑名。
    pub(crate) view: Rc<std::cell::Cell<MusicView>>,
    pub(crate) favorited: Rc<RefCell<Vec<bool>>>,
    pub(crate) selected_artist: Rc<RefCell<Option<String>>>,
    pub(crate) selected_album: Rc<RefCell<Option<String>>>,
    /// drill 行项缓存（行序与 row_ids 对齐：activate_row 按 index 取 id/name）。
    pub(crate) artist_items: Rc<RefCell<Vec<ArtistItem>>>,
    pub(crate) album_items: Rc<RefCell<Vec<AlbumItem>>>,
    pub(crate) context: MusicPageContext,
    /// 面包屑行（drill 路径人读）。
    pub(crate) breadcrumb: gtk4::Label,
}

impl MusicPage {
    /// 构建（壳层在栈页装配时调用；接线在 build 内完成）。
    pub fn build(context: &MusicPageContext) -> Self {
        let (page, hint) = page_header("音乐", "曲库检索 · 收藏（播放后端未接线）", &[]);

        let (card, slot) = section("曲库");
        // 工具行：检索框 + 搜索/收藏/曲目三钮。
        let tools = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let search_entry = gtk4::Entry::new();
        search_entry.set_placeholder_text(Some("搜索曲目/艺人/专辑"));
        search_entry.set_hexpand(true);
        let search_button = gtk4::Button::with_label("搜索");
        search_button.add_css_class("hermitix-btn");
        let tracks_button = gtk4::Button::with_label("曲目");
        tracks_button.add_css_class("hermitix-btn-ghost");
        let favorites_button = gtk4::Button::with_label("收藏");
        favorites_button.add_css_class("hermitix-btn-ghost");
        let artists_button = gtk4::Button::with_label("艺人");
        artists_button.add_css_class("hermitix-btn-ghost");
        tools.append(&search_entry);
        tools.append(&search_button);
        tools.append(&tracks_button);
        tools.append(&favorites_button);
        tools.append(&artists_button);
        slot.append(&tools);
        // 面包屑（drill 路径；默认=音乐）。
        let breadcrumb = gtk4::Label::new(Some(&breadcrumb_text(MusicView::Tracks, None, None)));
        breadcrumb.set_halign(gtk4::Align::Start);
        breadcrumb.add_css_class("hermitix-caption");
        slot.append(&breadcrumb);

        // 播放未接线态行（恒显示；接线批摘除）。
        let play_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        play_row.add_css_class("hermitix-media-card");
        let play_hint = gtk4::Label::new(Some(&play_disabled_hint()));
        play_hint.set_halign(gtk4::Align::Start);
        play_hint.set_hexpand(true);
        play_hint.add_css_class("hermitix-caption");
        play_row.append(&play_hint);
        slot.append(&play_row);

        let count_label = gtk4::Label::new(Some(&search_empty_text("")));
        count_label.set_halign(gtk4::Align::Start);
        count_label.add_css_class("hermitix-caption");
        let track_list = gtk4::ListBox::new();
        track_list.add_css_class("hermitix-list");
        track_list.set_vexpand(true);
        slot.append(&count_label);
        slot.append(&track_list);
        page.append(&card);

        let handle = Self {
            page,
            search_entry: search_entry.clone(),
            search_button: search_button.clone(),
            favorites_button: favorites_button.clone(),
            tracks_button: tracks_button.clone(),
            artists_button: artists_button.clone(),
            breadcrumb: breadcrumb.clone(),
            track_list: track_list.clone(),
            count_label: count_label.clone(),
            hint: hint.clone(),
            row_ids: Rc::new(RefCell::new(Vec::new())),
            view: Rc::new(std::cell::Cell::new(MusicView::Tracks)),
            favorited: Rc::new(RefCell::new(Vec::new())),
            selected_artist: Rc::new(RefCell::new(None)),
            selected_album: Rc::new(RefCell::new(None)),
            artist_items: Rc::new(RefCell::new(Vec::new())),
            album_items: Rc::new(RefCell::new(Vec::new())),
            context: context.clone(),
        };
        handle.wire();
        handle
    }

    /// 信号接线（搜索回车/按钮 + 模式切换）。
    fn wire(&self) {
        let for_search_button = self.clone();
        let entry_for_button = self.search_entry.clone();
        self.search_button.connect_clicked(move |_| {
            for_search_button.request(MusicRequest::Search {
                q: entry_for_button.text().to_string(),
            });
        });
        let for_search_enter = self.clone();
        self.search_entry.connect_activate(move |entry| {
            for_search_enter.request(MusicRequest::Search {
                q: entry.text().to_string(),
            });
        });
        let for_tracks = self.clone();
        self.tracks_button.connect_clicked(move |_| {
            for_tracks.request(MusicRequest::Search {
                q: for_tracks.search_entry.text().to_string(),
            });
        });
        let _ = for_tracks;
        let for_favorites = self.clone();
        self.favorites_button.connect_clicked(move |_| {
            for_favorites.request(MusicRequest::LoadFavorites);
        });
        let for_artists = self.clone();
        self.artists_button.connect_clicked(move |_| {
            for_artists.request(MusicRequest::BrowseArtists);
        });
        // 行点击=drill（艺人→专辑；专辑→曲目；曲目行无点击语义，收藏走行内钮）。
        let page_for_row = self.clone();
        self.track_list.connect_row_activated(move |_, row| {
            page_for_row.activate_row(row.index() as usize);
        });
    }

    /// 请求投递（闭包每次产新 sender；app 桥回合主循环）。
    fn request(&self, request: MusicRequest) {
        let (tx, rx) = async_channel::bounded::<MusicEvent>(1);
        (self.context.on_request)(request, tx);
        let page = self.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(event) = rx.recv().await {
                page.apply_event(event);
            }
        });
    }

    /// 事件回合（生产事件只从 MusicEvent 来；冒烟注入同入口）。
    pub fn apply_event(&self, event: MusicEvent) {
        match event {
            MusicEvent::TracksLoaded { q, items } => {
                // q 前缀 album:=专辑 drill 复用（面包屑保留艺人/专辑段）。
                let view = if q.starts_with("album:") {
                    MusicView::AlbumTracks
                } else {
                    MusicView::Tracks
                };
                self.view.set(view);
                self.sync_breadcrumb();
                self.render_rows(items);
                if self.row_ids.borrow().is_empty() {
                    self.count_label.set_text(&search_empty_text(&q));
                } else {
                    self.count_label
                        .set_text(&format!("共 {} 首", self.row_ids.borrow().len()));
                }
            }
            MusicEvent::FavoritesLoaded { items } => {
                self.view.set(MusicView::Favorites);
                self.render_rows(items);
                if self.row_ids.borrow().is_empty() {
                    self.count_label
                        .set_text("收藏为空（点曲目列表的 ☆ 收藏加入）");
                } else {
                    self.count_label
                        .set_text(&format!("收藏 {} 首", self.row_ids.borrow().len()));
                }
            }
            MusicEvent::ArtistsLoaded { items } => {
                self.view.set(MusicView::Artists);
                *self.artist_items.borrow_mut() = items.clone();
                self.render_browse_rows(items.iter().map(artist_line).collect());
                self.sync_breadcrumb();
                if self.row_ids.borrow().is_empty() {
                    self.count_label.set_text("暂无艺人（点刷新重试）");
                } else {
                    self.count_label
                        .set_text(&format!("共 {} 位艺人", self.row_ids.borrow().len()));
                }
            }
            MusicEvent::AlbumsLoaded { items } => {
                self.view.set(MusicView::Albums);
                *self.album_items.borrow_mut() = items.clone();
                self.render_browse_rows(items.iter().map(album_line).collect());
                self.sync_breadcrumb();
                if self.row_ids.borrow().is_empty() {
                    self.count_label
                        .set_text("该艺人下暂无专辑（服务端未扫描或离线旧镜像）");
                } else {
                    self.count_label
                        .set_text(&format!("共 {} 张专辑", self.row_ids.borrow().len()));
                }
            }
            MusicEvent::FavoriteToggled { id, favorited } => {
                let mut flags = self.favorited.borrow_mut();
                let ids = self.row_ids.borrow();
                if let Some(index) = ids.iter().position(|row| row == &id) {
                    if let Some(flag) = flags.get_mut(index) {
                        *flag = favorited;
                    }
                }
                drop(flags);
                drop(ids);
                self.hint.set_text(if favorited {
                    "已加入收藏（本地累积先行，在线 ack 尽力）"
                } else {
                    "已取消收藏（本地累积先行，在线 ack 尽力）"
                });
            }
            MusicEvent::Failed { request, message } => {
                self.hint.set_text(&format!("{request}失败：{message}"));
            }
        }
    }

    /// 浏览行渲染（艺人/专辑：label-only 行；点击 drill）。
    fn render_browse_rows(&self, lines: Vec<String>) {
        clear_listbox(&self.track_list);
        self.row_ids.borrow_mut().clear();
        self.favorited.borrow_mut().clear();
        for text in &lines {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            row.set_margin_start(8);
            row.set_margin_end(8);
            row.set_margin_top(4);
            row.set_margin_bottom(4);
            let label = gtk4::Label::new(Some(text));
            label.set_halign(gtk4::Align::Start);
            label.set_hexpand(true);
            label.add_css_class("hermitix-body");
            row.append(&label);
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(true);
            list_row.set_child(Some(&row));
            self.track_list.append(&list_row);
            self.row_ids.borrow_mut().push(text.clone());
        }
    }

    /// 面包屑同步（drill 路径；含已选艺人/专辑名）。
    fn sync_breadcrumb(&self) {
        let artist = self.selected_artist.borrow().clone();
        let album = self.selected_album.borrow().clone();
        self.breadcrumb.set_text(&breadcrumb_text(
            self.view.get(),
            artist.as_deref(),
            album.as_deref(),
        ));
    }

    /// 行点击 drill（艺人→专辑/专辑→曲目；请求前登记已选名供面包屑）。
    pub(crate) fn activate_row_inner(&self, index: usize) {
        match self.view.get() {
            MusicView::Artists => {
                let item = self.artist_items.borrow().get(index).cloned();
                if let Some(item) = item {
                    *self.selected_artist.borrow_mut() = Some(item.name.clone());
                    *self.selected_album.borrow_mut() = None;
                    self.sync_breadcrumb();
                    self.request(MusicRequest::BrowseAlbums { artist_id: item.id });
                }
            }
            MusicView::Albums => {
                let item = self.album_items.borrow().get(index).cloned();
                if let Some(item) = item {
                    *self.selected_album.borrow_mut() = Some(item.name.clone());
                    self.sync_breadcrumb();
                    self.request(MusicRequest::BrowseAlbumTracks { album_id: item.id });
                }
            }
            // 曲目/收藏行无 drill 语义（收藏走行内钮）。
            MusicView::Tracks | MusicView::Favorites | MusicView::AlbumTracks => {}
        }
    }

    /// 行渲染（清空重铺；行=文案 + 时长 + 收藏开关钮）。
    fn render_rows(&self, items: Vec<TrackItem>) {
        clear_listbox(&self.track_list);
        self.row_ids.borrow_mut().clear();
        self.favorited.borrow_mut().clear();
        for item in &items {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            row.set_margin_start(8);
            row.set_margin_end(8);
            row.set_margin_top(4);
            row.set_margin_bottom(4);
            let label = gtk4::Label::new(Some(&track_line(item)));
            label.set_halign(gtk4::Align::Start);
            label.set_hexpand(true);
            label.add_css_class("hermitix-body");
            let duration = gtk4::Label::new(Some(&duration_text(item.duration_seconds)));
            duration.add_css_class("hermitix-caption");
            let favorite = gtk4::Button::with_label(favorite_label(item.favorited));
            favorite.add_css_class("hermitix-btn-ghost");
            let page_for_fav = self.clone();
            let fav_id = item.id.clone();
            let fav_start = item.favorited;
            favorite.connect_clicked(move |button| {
                let _ = fav_start;
                page_for_fav.request(MusicRequest::ToggleFavorite { id: fav_id.clone() });
                button.set_label(favorite_label(!fav_start));
            });
            row.append(&label);
            row.append(&duration);
            row.append(&favorite);
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(false);
            list_row.set_child(Some(&row));
            self.track_list.append(&list_row);
            self.row_ids.borrow_mut().push(item.id.clone());
            self.favorited.borrow_mut().push(item.favorited);
        }
    }

    // —— 冒烟/测试钩子（无服务端环境驱动页面状态机）——

    /// 冒烟注入：曲目清单。
    pub fn inject_tracks(&self, q: &str, items: Vec<TrackItem>) {
        self.apply_event(MusicEvent::TracksLoaded {
            q: q.to_string(),
            items,
        });
    }

    /// 冒烟注入：收藏清单。
    pub fn inject_favorites(&self, items: Vec<TrackItem>) {
        self.apply_event(MusicEvent::FavoritesLoaded { items });
    }

    /// 冒烟注入：收藏开关结果。
    pub fn inject_favorite_toggled(&self, id: &str, favorited: bool) {
        self.apply_event(MusicEvent::FavoriteToggled {
            id: id.to_string(),
            favorited,
        });
    }

    /// 冒烟注入：失败回传。
    pub fn inject_failed(&self, request: &str, message: &str) {
        self.apply_event(MusicEvent::Failed {
            request: request.to_string(),
            message: message.to_string(),
        });
    }

    /// 冒烟驱动：点第 index 行收藏钮（经行内按钮信号）。
    pub fn activate_favorite_row(&self, index: usize) {
        let ids = self.row_ids.borrow();
        if let Some(id) = ids.get(index) {
            self.request(MusicRequest::ToggleFavorite { id: id.clone() });
        }
    }

    /// 冒烟驱动：搜索（q 直灌，不经 Entry）。
    pub fn activate_search(&self, q: &str) {
        self.request(MusicRequest::Search { q: q.to_string() });
    }

    pub fn row_count(&self) -> usize {
        count_listbox_children(&self.track_list)
    }

    pub fn count_text(&self) -> String {
        self.count_label.text().to_string()
    }

    pub fn feedback_text(&self) -> String {
        self.hint.text().to_string()
    }

    pub fn mode_is_favorites(&self) -> bool {
        self.view.get() == MusicView::Favorites
    }

    /// 当前视图（冒烟断言 drill 状态用）。
    pub fn current_view(&self) -> MusicView {
        self.view.get()
    }

    /// 面包屑文案（drill 路径人读）。
    pub fn breadcrumb(&self) -> String {
        self.breadcrumb.text().to_string()
    }

    /// 冒烟注入：艺人清单。
    pub fn inject_artists(&self, items: Vec<ArtistItem>) {
        self.apply_event(MusicEvent::ArtistsLoaded { items });
    }

    /// 冒烟注入：专辑清单。
    pub fn inject_albums(&self, items: Vec<AlbumItem>) {
        self.apply_event(MusicEvent::AlbumsLoaded { items });
    }

    /// 冒烟驱动：行点击（drill：艺人→专辑/专辑→曲目）。
    pub fn activate_row(&self, index: usize) {
        self.activate_row_inner(index);
    }

    pub fn search_text(&self) -> String {
        self.search_entry.text().to_string()
    }
}

/// ListBox 清空（边遍历边摘除）。
fn clear_listbox(list: &gtk4::ListBox) {
    let mut child = list.first_child();
    while let Some(widget) = child {
        let next = widget.next_sibling();
        list.remove(&widget);
        child = next;
    }
}

/// ListBox 子件计数。
fn count_listbox_children(list: &gtk4::ListBox) -> usize {
    let mut count = 0usize;
    let mut child = list.first_child();
    while let Some(widget) = child {
        count += 1;
        child = widget.next_sibling();
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(
        id: &str,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
        dur: Option<i64>,
    ) -> TrackItem {
        TrackItem {
            id: id.to_string(),
            title: title.to_string(),
            artist_name: artist.map(str::to_string),
            album_name: album.map(str::to_string),
            duration_seconds: dur,
            format: "mp3".to_string(),
            favorited: false,
        }
    }

    #[test]
    fn track_line_falls_back_without_inventing() {
        assert_eq!(
            track_line(&track(
                "t1",
                "夜曲",
                Some("周杰伦"),
                Some("十一月的萧邦"),
                Some(200)
            )),
            "夜曲 · 周杰伦 / 十一月的萧邦"
        );
        assert_eq!(
            track_line(&track("t1", "夜曲", None, None, None)),
            "夜曲 · 艺人未知 / 无专辑"
        );
        assert_eq!(
            track_line(&track("t1", "夜曲", Some("   "), Some(""), None)),
            "夜曲 · 艺人未知 / 无专辑"
        );
    }

    #[test]
    fn duration_text_formats_and_guards() {
        assert_eq!(duration_text(Some(0)), "0:00");
        assert_eq!(duration_text(Some(65)), "1:05");
        assert_eq!(duration_text(Some(3599)), "59:59");
        assert_eq!(duration_text(None), "时长未知");
        assert_eq!(duration_text(Some(-1)), "时长未知", "负秒禁编负数时长");
    }

    #[test]
    fn favorite_label_and_play_hint_are_explicit() {
        assert_eq!(favorite_label(false), "☆ 收藏");
        assert_eq!(favorite_label(true), "★ 已收藏");
        assert!(play_disabled_hint().contains("未接线"), "播放边界必须显式");
    }

    #[test]
    fn artist_album_lines_and_breadcrumb() {
        let artist = ArtistItem {
            id: "a1".to_string(),
            name: "周杰伦".to_string(),
        };
        let album = AlbumItem {
            id: "al1".to_string(),
            artist_id: "a1".to_string(),
            name: "十一月的萧邦".to_string(),
        };
        assert_eq!(artist_line(&artist), "周杰伦");
        assert_eq!(album_line(&album), "十一月的萧邦");
        assert_eq!(breadcrumb_text(MusicView::Artists, None, None), "音乐");
        assert_eq!(
            breadcrumb_text(MusicView::Albums, Some("周杰伦"), None),
            "音乐 / 周杰伦"
        );
        assert_eq!(
            breadcrumb_text(MusicView::AlbumTracks, Some("周杰伦"), Some("十一月的萧邦")),
            "音乐 / 周杰伦 / 十一月的萧邦"
        );
        assert_eq!(
            breadcrumb_text(MusicView::AlbumTracks, Some(""), Some(" ")),
            "音乐",
            "空白段不进面包屑（不编造）"
        );
    }

    #[test]
    fn search_empty_text_distinguishes_blank_and_miss() {
        assert!(search_empty_text("").contains("曲库为空"));
        assert!(search_empty_text("摇滚").contains("未找到"));
        assert!(
            search_empty_text("  ").contains("曲库为空"),
            "纯空白按空检索"
        );
    }
}
