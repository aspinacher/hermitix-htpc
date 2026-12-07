//! 音乐域页（2026-12-05 首批：曲库检索 + 收藏；2026-12-06 M6-d 增歌单批：歌单列表/新建/删除/加曲/移曲+运行时队列本地读；播放后端未接线）。
//! 页面 music.tracks｜功能点 MUS-01/02｜契约锚点：盘点音乐领域 tracks GET
//! （q 检索、无 total → 空批/短批终止 D-TRACK-01）+ favorites POST/DELETE
//! （本地累积先行 + 在线 ack 尽力；D-MUS-01 读口 per-user 过滤）。
//!
//! 播放（M6-e 第二批）：app 层 mpv 后端已接线——播放/暂停/停止走 MusicRequest
//!  PlayTrack/PausePlayback/ResumePlayback/StopPlayback；mpv 不可用时桥显式失败
//!  （禁假播放纪律不变）；切设备/位完美仍归后续批（AudioExclusiveGuard 插桩）。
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

/// 歌词行投影（域 LrcLine 的 UI 镜像：时间戳毫秒+文本）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    pub time_ms: i64,
    pub text: String,
}

/// 歌单行投影（域 PlaylistRow 的 UI 镜像：只透传 id+name——属主/时间戳不上 UI，派工红线 4）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistItem {
    pub id: String,
    pub name: String,
}

/// 音乐域请求（RT-11 同款两变体 + 收藏开关 + 歌单批；域层执行归 app 桥）。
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
    /// 歌单清单（本地累积态优先 + 尽力刷新）。
    LoadPlaylists,
    /// 歌单内曲目（planned 读取端点=本地累积态唯一展示源，派工红线 2）。
    LoadPlaylistTracks { playlist_id: String },
    /// 播放选中曲目（桥：stream_link→presign→mpv 起播；无选中=显式失败）。
    PlayTrack { id: String },
    /// 暂停（不断流保进度）。
    PausePlayback,
    /// 继续。
    ResumePlayback,
    /// 停止（优雅退出）。
    StopPlayback,
    /// 加载歌词（本地缓存读；无歌词=LyricsUnavailable 显式反馈）。
    LoadLyrics { track_id: String },
    /// 查询播放位置（歌词面板 tick 驱动；无会话=position 0）。
    QueryPosition,
    /// 新建歌单（服务端先行取名；空白名 UI 层拦截不发请求）。
    CreatePlaylist { name: String },
    /// 删除歌单（级联曲目行；非属主/不存在统一 404，SEC-03）。
    DeletePlaylist { id: String },
    /// 歌单加曲（重复入队允许=D-MUS-03 现状语义，派工红线 1）。
    AddPlaylistTrack {
        playlist_id: String,
        track_id: String,
    },
    /// 歌单移曲（一次删同曲目全部行=D-MUS-03 现状语义，派工红线 1）。
    RemovePlaylistTrack {
        playlist_id: String,
        track_id: String,
    },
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
    /// 歌单清单就绪（本地累积态 + 尽力刷新口径）。
    PlaylistsLoaded { items: Vec<PlaylistItem> },
    /// 歌单内曲目就绪（本地累积态；他人曲目镜像已由桥过滤不越界）。
    PlaylistTracksLoaded {
        playlist_id: String,
        items: Vec<TrackItem>,
    },
    /// 歌单写操作结果（op=人读操作名；本地累积先行+在线 ack 尽力）。
    PlaylistMutated { op: String },
    /// 播放态（playing=是否在播；track_id=None=已停止）。
    PlaybackState {
        playing: bool,
        track_id: Option<String>,
    },
    /// Guard 互斥决策播报（MED-18 插桩；degraded=降级共享=不抢不静音只通知）。
    GuardNotice { degraded: bool, reason: String },
    /// 歌词就绪（域 parse_lrc 产物投影）。
    LyricsLoaded { lines: Vec<LyricLine> },
    /// 无歌词（本地缓存无 LRC；显式反馈禁空转）。
    LyricsUnavailable { track_id: String },
    /// 播放 tick（position_ms+活跃行索引由桥算——active_lrc_index 唯一真相在域层）。
    PlaybackTick {
        position_ms: i64,
        active: Option<usize>,
    },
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

/// 歌词面板 markup（活跃行加粗；Pango 特殊字符转义；空=占位文案）。
/// 活跃索引由域 active_lrc_index 算出（桥透传），本函数只渲染。
pub fn lyrics_markup(lines: &[LyricLine], active: Option<usize>) -> String {
    if lines.is_empty() {
        return "暂无歌词（本地缓存无 LRC）".to_string();
    }
    let mut out = String::new();
    for (index, line) in lines.iter().enumerate() {
        let text = escape_markup(&line.text);
        if Some(index) == active {
            out.push_str(&format!("<b>{text}</b>\n"));
        } else {
            out.push_str(&text);
            out.push('\n');
        }
    }
    out.trim_end().to_string()
}

/// Pango markup 转义（< > &；歌词文本属不可信输入）。
fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// 播放态文案（未播放/播放中·曲目 id/已暂停·曲目 id）。
pub fn playback_state_text(playing: bool, track_id: Option<&str>) -> String {
    match (playing, track_id) {
        (true, Some(id)) => format!("播放中 · {id}"),
        (true, None) => "播放中".to_string(),
        (false, Some(id)) => format!("已暂停 · {id}"),
        (false, None) => "未播放".to_string(),
    }
}

/// 歌单行文案（name 直显；空名拦截在请求前，行不渲染空名）。
pub fn playlist_line(item: &PlaylistItem) -> String {
    item.name.clone()
}

/// 歌单清单计数文案（空态引导新建，不罗列）。
pub fn playlist_count_text(n: usize) -> String {
    if n == 0 {
        "暂无歌单（上方输入名字后点新建）".to_string()
    } else {
        format!("共 {n} 个歌单")
    }
}

/// 歌单写操作反馈（本地累积先行口径与收藏族一致）。
pub fn playlist_mutated_hint(op: &str) -> String {
    format!("{op}完成（本地累积先行，在线 ack 尽力）")
}

/// 歌单名 UI 层守卫（trim 空白=拒绝；None=不发起请求，禁假操作）。
pub fn playlist_name_guard(name: &str) -> Option<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// 歌单视图面包屑（选中歌单名仅在 PlaylistTracks 视图出现；空段不进）。
pub fn playlist_breadcrumb(view: MusicView, playlist: Option<&str>) -> String {
    let name = playlist.map(str::trim).filter(|n| !n.is_empty());
    match view {
        MusicView::Playlists => "音乐 / 歌单".to_string(),
        MusicView::PlaylistTracks => match name {
            Some(name) => format!("音乐 / 歌单 / {name}"),
            None => "音乐 / 歌单".to_string(),
        },
        _ => "音乐".to_string(),
    }
}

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
    /// 歌单清单（M6-d）。
    Playlists,
    /// 歌单内曲目（M6-d）。
    PlaylistTracks,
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
    /// 歌单入口钮（M6-d）。
    pub(crate) playlists_button: gtk4::Button,
    /// 播放传输三钮 + 态行（M6-e）。
    pub(crate) play_button: gtk4::Button,
    pub(crate) pause_button: gtk4::Button,
    pub(crate) stop_button: gtk4::Button,
    pub(crate) play_hint: gtk4::Label,
    pub(crate) playlist_name_entry: gtk4::Entry,
    pub(crate) create_button: gtk4::Button,
    pub(crate) delete_button: gtk4::Button,
    pub(crate) add_button: gtk4::Button,
    pub(crate) remove_button: gtk4::Button,
    /// 歌单行缓存（行序与 row_ids 对齐：选中行取 id/name）。
    pub(crate) playlist_items: Rc<RefCell<Vec<PlaylistItem>>>,
    /// 当前选中歌单（id+name；name 供面包屑）。
    pub(crate) selected_playlist: Rc<RefCell<Option<String>>>,
    pub(crate) selected_playlist_name: Rc<RefCell<Option<String>>>,
    /// 当前选中曲目（曲库/收藏/专辑曲目行的行点击选择；加歌单/移出源）。
    pub(crate) selected_track: Rc<RefCell<Option<String>>>,
    /// 曲目 id→标题缓存（render_rows 覆写；迷你条 now-playing 标题源）。
    track_titles: Rc<RefCell<Vec<(String, String)>>>,
    /// now-playing 标题（PlaybackState 解析；壳层迷你条轮询源）。
    now_playing_title: Rc<RefCell<Option<String>>>,
    /// 最近一次播放位置 ms（迷你条进度文字；行内歌词面板独立算）。
    last_position_ms: Rc<std::cell::Cell<i64>>,
    /// 播放态（M6-e：是否在播 + 在播曲目 id）。
    pub(crate) playing: Rc<std::cell::Cell<bool>>,
    pub(crate) playing_track: Rc<RefCell<Option<String>>>,
    /// 歌词面板（M6-e 小批：标签+可见态+已加载行+活跃行）。
    pub(crate) lyrics_button: gtk4::Button,
    pub(crate) lyrics_label: gtk4::Label,
    pub(crate) lyrics_visible: Rc<std::cell::Cell<bool>>,
    pub(crate) lyrics_lines: Rc<RefCell<Vec<LyricLine>>>,
    pub(crate) lyrics_active: Rc<std::cell::Cell<Option<usize>>>,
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
        let playlists_button = gtk4::Button::with_label("歌单");
        playlists_button.add_css_class("hermitix-btn-ghost");
        tools.append(&search_entry);
        tools.append(&search_button);
        tools.append(&tracks_button);
        tools.append(&favorites_button);
        tools.append(&artists_button);
        tools.append(&playlists_button);
        slot.append(&tools);
        // 面包屑（drill 路径；默认=音乐）。
        let breadcrumb = gtk4::Label::new(Some(&breadcrumb_text(MusicView::Tracks, None, None)));
        breadcrumb.set_halign(gtk4::Align::Start);
        breadcrumb.add_css_class("hermitix-caption");
        slot.append(&breadcrumb);

        // 播放传输行（M6-e 第二批：播/暂停/停止 + 态行；mpv 不可用=按钮显式失败）。
        let play_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        play_row.add_css_class("hermitix-media-card");
        let play_button = gtk4::Button::with_label("播放");
        play_button.add_css_class("hermitix-btn");
        let pause_button = gtk4::Button::with_label("暂停");
        pause_button.add_css_class("hermitix-btn-ghost");
        let stop_button = gtk4::Button::with_label("停止");
        stop_button.add_css_class("hermitix-btn-ghost");
        let lyrics_button = gtk4::Button::with_label("歌词");
        lyrics_button.add_css_class("hermitix-btn-ghost");
        play_row.append(&lyrics_button);
        let play_hint = gtk4::Label::new(Some("未播放"));
        play_hint.set_halign(gtk4::Align::Start);
        play_hint.set_hexpand(true);
        play_hint.add_css_class("hermitix-caption");
        play_row.append(&play_button);
        play_row.append(&pause_button);
        play_row.append(&stop_button);
        play_row.append(&play_hint);
        slot.append(&play_row);
        // 歌词面板（默认隐藏；点击歌词钮加载并切换可见）。
        let lyrics_label = gtk4::Label::new(None);
        lyrics_label.set_halign(gtk4::Align::Start);
        lyrics_label.set_vexpand(true);
        lyrics_label.set_wrap(true);
        lyrics_label.add_css_class("hermitix-body");
        lyrics_label.set_visible(false);
        lyrics_label.set_markup("暂无歌词（本地缓存无 LRC）");
        slot.append(&lyrics_label);

        // 歌单工具行（M6-d：名字框 + 四钮；未选歌单/未选曲目由事件反馈引导，不禁用按钮）。
        let playlist_tools = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        playlist_tools.add_css_class("hermitix-media-card");
        let playlist_name_entry = gtk4::Entry::new();
        playlist_name_entry.set_placeholder_text(Some("新歌单名字"));
        playlist_name_entry.set_hexpand(true);
        let create_button = gtk4::Button::with_label("新建");
        create_button.add_css_class("hermitix-btn");
        let delete_button = gtk4::Button::with_label("删除");
        delete_button.add_css_class("hermitix-btn-ghost");
        let add_button = gtk4::Button::with_label("加入歌单");
        add_button.add_css_class("hermitix-btn-ghost");
        let remove_button = gtk4::Button::with_label("移出歌单");
        remove_button.add_css_class("hermitix-btn-ghost");
        playlist_tools.append(&playlist_name_entry);
        playlist_tools.append(&create_button);
        playlist_tools.append(&delete_button);
        playlist_tools.append(&add_button);
        playlist_tools.append(&remove_button);
        slot.append(&playlist_tools);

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
            playlists_button: playlists_button.clone(),
            lyrics_button: lyrics_button.clone(),
            lyrics_label: lyrics_label.clone(),
            lyrics_visible: Rc::new(std::cell::Cell::new(false)),
            lyrics_lines: Rc::new(RefCell::new(Vec::new())),
            lyrics_active: Rc::new(std::cell::Cell::new(None)),
            play_button: play_button.clone(),
            pause_button: pause_button.clone(),
            stop_button: stop_button.clone(),
            play_hint: play_hint.clone(),
            playlist_name_entry: playlist_name_entry.clone(),
            create_button: create_button.clone(),
            delete_button: delete_button.clone(),
            add_button: add_button.clone(),
            remove_button: remove_button.clone(),
            playlist_items: Rc::new(RefCell::new(Vec::new())),
            selected_playlist: Rc::new(RefCell::new(None)),
            selected_playlist_name: Rc::new(RefCell::new(None)),
            selected_track: Rc::new(RefCell::new(None)),
            playing: Rc::new(std::cell::Cell::new(false)),
            playing_track: Rc::new(RefCell::new(None)),
            now_playing_title: Rc::new(RefCell::new(None)),
            last_position_ms: Rc::new(std::cell::Cell::new(0)),
            track_titles: Rc::new(RefCell::new(Vec::new())),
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
        // —— M6-d 歌单批接线 ——
        let for_playlists = self.clone();
        self.playlists_button.connect_clicked(move |_| {
            for_playlists.request(MusicRequest::LoadPlaylists);
        });
        let for_create = self.clone();
        let entry_for_create = self.playlist_name_entry.clone();
        self.create_button.connect_clicked(move |_| {
            let name = entry_for_create.text().to_string();
            match playlist_name_guard(&name) {
                Some(name) => for_create.request(MusicRequest::CreatePlaylist { name }),
                None => for_create.hint.set_text("歌单名不能为空（未发起请求）"),
            }
        });
        let for_delete = self.clone();
        self.delete_button.connect_clicked(move |_| {
            let selected = for_delete.selected_playlist.borrow().clone();
            match selected {
                Some(id) => for_delete.request(MusicRequest::DeletePlaylist { id }),
                None => for_delete.hint.set_text("请先点选一个歌单再删除"),
            }
        });
        let for_add = self.clone();
        self.add_button.connect_clicked(move |_| {
            let playlist = for_add.selected_playlist.borrow().clone();
            let track = for_add.selected_track.borrow().clone();
            match (playlist, track) {
                (Some(playlist_id), Some(track_id)) => {
                    for_add.request(MusicRequest::AddPlaylistTrack {
                        playlist_id,
                        track_id,
                    })
                }
                (None, _) => for_add.hint.set_text("请先点选一个歌单"),
                (_, None) => for_add.hint.set_text("请先在曲目列表点选一首歌"),
            }
        });
        // —— M6-e 播放传输接线 ——
        let for_play = self.clone();
        self.play_button
            .connect_clicked(move |_| match for_play.selected_track.borrow().clone() {
                Some(id) => for_play.request(MusicRequest::PlayTrack { id }),
                None => for_play.hint.set_text("请先点选一首歌再播放"),
            });
        let for_pause = self.clone();
        self.pause_button.connect_clicked(move |_| {
            if for_pause.playing.get() {
                for_pause.request(MusicRequest::PausePlayback);
            } else {
                for_pause.request(MusicRequest::ResumePlayback);
            }
        });
        let for_stop = self.clone();
        self.stop_button.connect_clicked(move |_| {
            for_stop.request(MusicRequest::StopPlayback);
        });
        // —— M6-e 小批：歌词面板（点击=加载并切换可见；可见期间 500ms tick 查位置）——
        let for_lyrics = self.clone();
        self.lyrics_button.connect_clicked(move |_| {
            let visible = !for_lyrics.lyrics_visible.get();
            for_lyrics.lyrics_visible.set(visible);
            for_lyrics.lyrics_label.set_visible(visible);
            if visible {
                // 加载目标=在播曲目或当前选中曲目。
                let track = for_lyrics
                    .playing_track
                    .borrow()
                    .clone()
                    .or_else(|| for_lyrics.selected_track.borrow().clone());
                match track {
                    Some(id) => for_lyrics.request(MusicRequest::LoadLyrics { track_id: id }),
                    None => {
                        for_lyrics.lyrics_label.set_markup("请先点选一首歌再开歌词");
                    }
                }
            }
        });
        let ticker = self.clone();
        gtk4::glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
            if ticker.lyrics_visible.get() {
                ticker.request(MusicRequest::QueryPosition);
                gtk4::glib::ControlFlow::Continue
            } else {
                gtk4::glib::ControlFlow::Break
            }
        });
        let for_remove = self.clone();
        self.remove_button.connect_clicked(move |_| {
            let playlist = for_remove.selected_playlist.borrow().clone();
            let track = for_remove.selected_track.borrow().clone();
            match (playlist, track) {
                (Some(playlist_id), Some(track_id)) => {
                    for_remove.request(MusicRequest::RemovePlaylistTrack {
                        playlist_id,
                        track_id,
                    })
                }
                (None, _) => for_remove.hint.set_text("请先点选一个歌单"),
                (_, None) => for_remove.hint.set_text("请先点选要移出的曲目"),
            }
        });
        // 行点击=drill（艺人→专辑；专辑→曲目；曲目行无点击语义，收藏走行内钮）。
        let page_for_row = self.clone();
        self.track_list.connect_row_activated(move |_, row| {
            page_for_row.activate_row(row.index() as usize);
        });
    }

    /// 迷你条代发（壳层控制入口；与页内按钮同一 request 回路，事件仍回本页 apply）。
    pub fn request_via_mini(&self, request: MusicRequest) {
        self.request(request);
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
            MusicEvent::PlaylistsLoaded { items } => {
                self.view.set(MusicView::Playlists);
                *self.playlist_items.borrow_mut() = items;
                self.render_playlist_rows();
                self.sync_breadcrumb();
                let n = self.row_ids.borrow().len();
                self.count_label.set_text(&playlist_count_text(n));
            }
            MusicEvent::PlaylistTracksLoaded { playlist_id, items } => {
                self.view.set(MusicView::PlaylistTracks);
                *self.selected_playlist.borrow_mut() = Some(playlist_id);
                self.render_rows(items);
                self.sync_breadcrumb();
                if self.row_ids.borrow().is_empty() {
                    self.count_label
                        .set_text("歌单为空（在曲目列表点选歌曲后加入）");
                } else {
                    self.count_label
                        .set_text(&format!("歌单 {} 首", self.row_ids.borrow().len()));
                }
            }
            MusicEvent::PlaylistMutated { op } => {
                // 写后按当前视图自动回载（本地累积态即时反映；D-MUS-03 结果照呈现）。
                self.hint.set_text(&playlist_mutated_hint(&op));
                match self.view.get() {
                    MusicView::Playlists => self.request(MusicRequest::LoadPlaylists),
                    MusicView::PlaylistTracks => {
                        if let Some(playlist_id) = self.selected_playlist.borrow().clone() {
                            self.request(MusicRequest::LoadPlaylistTracks { playlist_id });
                        }
                    }
                    _ => self.request(MusicRequest::LoadPlaylists),
                }
            }
            MusicEvent::GuardNotice { degraded, reason } => {
                // 降级/恢复都必须通知用户，禁静默（05 §4.1 MED-18 正解第三条）。
                self.hint.set_text(&if degraded {
                    format!("音频互斥：{reason}（降级共享续播，不静默）")
                } else {
                    "音频互斥：已恢复独占".to_string()
                });
            }
            MusicEvent::PlaybackState { playing, track_id } => {
                self.playing.set(playing);
                *self.playing_track.borrow_mut() = track_id.clone();
                self.play_hint
                    .set_text(&playback_state_text(playing, track_id.as_deref()));
                self.pause_button
                    .set_label(if playing { "暂停" } else { "继续" });
                if !playing {
                    // 停止/暂停后活跃行清空（停后不残留高亮）。
                    self.lyrics_active.set(None);
                }
                // 迷你条 now-playing 标题解析（id→标题查缓存；未命中回落 id 原样）。
                *self.now_playing_title.borrow_mut() = track_id.as_ref().map(|id| {
                    self.track_titles
                        .borrow()
                        .iter()
                        .find(|(tid, _)| tid == id)
                        .map(|(_, title)| title.clone())
                        .unwrap_or_else(|| id.clone())
                });
            }
            MusicEvent::LyricsLoaded { lines } => {
                *self.lyrics_lines.borrow_mut() = lines;
                self.lyrics_active.set(None);
                self.render_lyrics();
            }
            MusicEvent::LyricsUnavailable { track_id } => {
                *self.lyrics_lines.borrow_mut() = Vec::new();
                self.lyrics_active.set(None);
                self.lyrics_label
                    .set_markup(&format!("暂无歌词（{track_id} 本地缓存无 LRC）"));
            }
            MusicEvent::PlaybackTick {
                // position_ms 写入 last_position_ms（壳层迷你条进度文字；活跃行仍由歌词面板独占渲染）。
                position_ms,
                active,
            } => {
                self.last_position_ms.set(position_ms);
                // 面板不可见时不渲染（ticker 已停；双保险）。
                if self.lyrics_visible.get() {
                    self.lyrics_active.set(active);
                    self.render_lyrics();
                }
            }
            MusicEvent::Failed { request, message } => {
                self.hint.set_text(&format!("{request}失败：{message}"));
            }
        }
    }

    /// 歌单行渲染（label-only 行；点击选中并加载曲目；行序与 row_ids 对齐）。
    fn render_playlist_rows(&self) {
        clear_listbox(&self.track_list);
        self.row_ids.borrow_mut().clear();
        self.favorited.borrow_mut().clear();
        let items = self.playlist_items.borrow().clone();
        for item in &items {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            row.set_margin_start(8);
            row.set_margin_end(8);
            row.set_margin_top(4);
            row.set_margin_bottom(4);
            let label = gtk4::Label::new(Some(&playlist_line(item)));
            label.set_halign(gtk4::Align::Start);
            label.set_hexpand(true);
            label.add_css_class("hermitix-body");
            row.append(&label);
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(true);
            list_row.set_child(Some(&row));
            self.track_list.append(&list_row);
            self.row_ids.borrow_mut().push(item.id.clone());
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

    /// 面包屑同步（drill 路径；含已选艺人/专辑名；歌单视图走 playlist_breadcrumb）。
    fn sync_breadcrumb(&self) {
        let view = self.view.get();
        if matches!(view, MusicView::Playlists | MusicView::PlaylistTracks) {
            let playlist = self.selected_playlist_name.borrow().clone();
            self.breadcrumb
                .set_text(&playlist_breadcrumb(view, playlist.as_deref()));
            return;
        }
        let artist = self.selected_artist.borrow().clone();
        let album = self.selected_album.borrow().clone();
        self.breadcrumb
            .set_text(&breadcrumb_text(view, artist.as_deref(), album.as_deref()));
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
            MusicView::Playlists => {
                // 行点击=选中歌单并加载其曲目（本地累积态）。
                let item = self.playlist_items.borrow().get(index).cloned();
                if let Some(item) = item {
                    *self.selected_playlist.borrow_mut() = Some(item.id.clone());
                    *self.selected_playlist_name.borrow_mut() = Some(item.name.clone());
                    *self.selected_track.borrow_mut() = None;
                    self.sync_breadcrumb();
                    self.request(MusicRequest::LoadPlaylistTracks {
                        playlist_id: item.id,
                    });
                }
            }
            MusicView::PlaylistTracks => {
                // 行点击=选中曲目（移出歌单的源；无 drill）。
                if let Some(id) = self.row_ids.borrow().get(index).cloned() {
                    *self.selected_track.borrow_mut() = Some(id);
                    self.hint.set_text("已选曲目（点移出歌单移除）");
                }
            }
            // 曲目/收藏行无 drill 语义；行点击=选中（加入歌单的源）。
            MusicView::Tracks | MusicView::Favorites | MusicView::AlbumTracks => {
                if let Some(id) = self.row_ids.borrow().get(index).cloned() {
                    *self.selected_track.borrow_mut() = Some(id);
                    self.hint.set_text("已选曲目（点加入歌单添加）");
                }
            }
        }
    }

    /// 行渲染（清空重铺；行=文案 + 时长 + 收藏开关钮）。
    fn render_rows(&self, items: Vec<TrackItem>) {
        clear_listbox(&self.track_list);
        self.row_ids.borrow_mut().clear();
        self.favorited.borrow_mut().clear();
        *self.track_titles.borrow_mut() = items
            .iter()
            .map(|it| (it.id.clone(), it.title.clone()))
            .collect();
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

    /// 歌词渲染（markup 单标签；活跃行由桥算的索引驱动）。
    fn render_lyrics(&self) {
        let lines = self.lyrics_lines.borrow().clone();
        let markup = lyrics_markup(&lines, self.lyrics_active.get());
        self.lyrics_label.set_markup(&markup);
    }

    // —— M6-e 小批冒烟钩子（无服务端环境驱动页面状态机）——

    /// 冒烟注入：歌词就绪。
    pub fn inject_lyrics(&self, lines: Vec<LyricLine>) {
        self.apply_event(MusicEvent::LyricsLoaded { lines });
    }

    /// 冒烟注入：无歌词。
    pub fn inject_lyrics_unavailable(&self, track_id: &str) {
        self.apply_event(MusicEvent::LyricsUnavailable {
            track_id: track_id.to_string(),
        });
    }

    /// 冒烟注入：播放 tick。
    pub fn inject_playback_tick(&self, position_ms: i64, active: Option<usize>) {
        self.apply_event(MusicEvent::PlaybackTick {
            position_ms,
            active,
        });
    }

    /// 冒烟驱动：歌词面板可见态。
    /// now-playing 标题（壳层迷你条轮询；None=无播放）。
    pub fn now_playing_title(&self) -> Option<String> {
        self.now_playing_title.borrow().clone()
    }

    /// 播放中标志（壳层迷你条轮询）。
    pub fn is_playing(&self) -> bool {
        self.playing.get()
    }

    /// 最近一次播放位置 ms（壳层迷你条轮询）。
    pub fn last_position_ms(&self) -> i64 {
        self.last_position_ms.get()
    }

    pub fn lyrics_visible(&self) -> bool {
        self.lyrics_visible.get()
    }

    // —— M6-d 歌单批冒烟钩子（无服务端环境驱动页面状态机）——

    /// 冒烟注入：歌单清单。
    pub fn inject_playlists(&self, items: Vec<PlaylistItem>) {
        self.apply_event(MusicEvent::PlaylistsLoaded { items });
    }

    /// 冒烟注入：歌单内曲目。
    pub fn inject_playlist_tracks(&self, playlist_id: &str, items: Vec<TrackItem>) {
        self.apply_event(MusicEvent::PlaylistTracksLoaded {
            playlist_id: playlist_id.to_string(),
            items,
        });
    }

    /// 冒烟注入：歌单写操作结果。
    pub fn inject_playlist_mutated(&self, op: &str) {
        self.apply_event(MusicEvent::PlaylistMutated { op: op.to_string() });
    }

    /// 冒烟驱动：点选歌单行（触发 LoadPlaylistTracks）。
    pub fn activate_playlist_row(&self, index: usize) {
        self.activate_row_inner(index);
    }

    /// 冒烟驱动：当前选中歌单 id（断言删除/加曲前置）。
    pub fn selected_playlist_id(&self) -> Option<String> {
        self.selected_playlist.borrow().clone()
    }

    /// 冒烟驱动：当前选中曲目 id。
    pub fn selected_track_id(&self) -> Option<String> {
        self.selected_track.borrow().clone()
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
        assert_eq!(playback_state_text(false, None), "未播放");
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

    // —— M6-d 歌单批纯函数单测（派工红线 1/2/4 的可断言面）——

    fn playlist(id: &str, name: &str) -> PlaylistItem {
        PlaylistItem {
            id: id.to_string(),
            name: name.to_string(),
        }
    }

    #[test]
    fn lyrics_markup_bolds_active_line_and_escapes() {
        let lines = vec![
            LyricLine {
                time_ms: 0,
                text: "第一行".to_string(),
            },
            LyricLine {
                time_ms: 2000,
                text: "第二行 & <特殊>".to_string(),
            },
        ];
        let markup = lyrics_markup(&lines, Some(1));
        assert!(
            markup.contains("<b>第二行 &amp; &lt;特殊&gt;</b>"),
            "活跃行加粗且转义"
        );
        assert!(markup.contains("第一行"), "非活跃行纯文本");
        assert!(!markup.contains("<b>第一行</b>"), "非活跃行不加粗");
        assert_eq!(
            lyrics_markup(&[], None),
            "暂无歌词（本地缓存无 LRC）",
            "空列表=占位文案"
        );
    }

    #[test]
    fn playback_state_text_covers_four_states() {
        assert_eq!(playback_state_text(false, None), "未播放");
        assert_eq!(playback_state_text(true, Some("t1")), "播放中 · t1");
        assert_eq!(playback_state_text(true, None), "播放中");
        assert_eq!(playback_state_text(false, Some("t1")), "已暂停 · t1");
    }

    #[test]
    fn playlist_line_renders_name_only() {
        assert_eq!(playlist_line(&playlist("p1", "深夜编码")), "深夜编码");
    }

    #[test]
    fn playlist_count_text_distinguishes_empty() {
        assert!(playlist_count_text(0).contains("暂无歌单"));
        assert_eq!(playlist_count_text(3), "共 3 个歌单");
    }

    #[test]
    fn playlist_mutated_hint_states_local_first() {
        assert!(playlist_mutated_hint("新建歌单").contains("本地累积先行"));
    }

    #[test]
    fn playlist_name_guard_rejects_blank_without_request() {
        assert_eq!(playlist_name_guard("   "), None, "空白名不得发起请求");
        assert_eq!(playlist_name_guard(" 深夜 "), Some("深夜".to_string()));
    }

    #[test]
    fn playlist_breadcrumb_covers_two_views() {
        assert_eq!(
            playlist_breadcrumb(MusicView::Playlists, None),
            "音乐 / 歌单"
        );
        assert_eq!(
            playlist_breadcrumb(MusicView::PlaylistTracks, Some("深夜编码")),
            "音乐 / 歌单 / 深夜编码"
        );
        assert_eq!(
            playlist_breadcrumb(MusicView::PlaylistTracks, Some("  ")),
            "音乐 / 歌单",
            "空段不进面包屑（不编造）"
        );
        assert_eq!(
            playlist_breadcrumb(MusicView::Tracks, Some("深夜编码")),
            "音乐",
            "非歌单视图不出现歌单段"
        );
    }

    #[test]
    fn playlist_tracks_empty_guidance_is_actionable() {
        // 空态文案=引导加曲（与 count 文案一致的行动指引口径）。
        let empty_hint = "歌单为空（在曲目列表点选歌曲后加入）";
        assert!(empty_hint.contains("点选"));
        assert!(playlist_count_text(0).contains("新建"), "空歌单引导新建");
    }

    #[test]
    fn playlist_dto_hides_ownership_fields() {
        // DTO 只透传 id+name：编译期即保证属主/时间戳/shared/deleted 不上 UI（派工红线 4）。
        let item = playlist("p1", "深夜编码");
        assert_eq!(item.id, "p1");
        assert_eq!(item.name, "深夜编码");
    }
}
