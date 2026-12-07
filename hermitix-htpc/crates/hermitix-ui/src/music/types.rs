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

#[allow(unused_imports)]
use std::cell::RefCell;
#[allow(unused_imports)]
use std::rc::Rc;

#[allow(unused_imports)]
use gtk4::prelude::*;

#[allow(unused_imports)]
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
    pub(crate) track_titles: Rc<RefCell<Vec<(String, String)>>>,
    /// now-playing 标题（PlaybackState 解析；壳层迷你条轮询源）。
    pub(crate) now_playing_title: Rc<RefCell<Option<String>>>,
    /// 最近一次播放位置 ms（迷你条进度文字；行内歌词面板独立算）。
    pub(crate) last_position_ms: Rc<std::cell::Cell<i64>>,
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
