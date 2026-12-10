//! 视频域页（批次 C-1/C-2：分类管理 UI 闭环 + 批量删除/访问统计；设计基线
//! `docs/需求文档/领域细分/视频领域/分类管理模块.md` 即本仓 docs 契约盘点同域
//! 目录；下称「分类管理模块设计」）。
//!
//! 契约口径（与设计 §4 架构对齐）：
//! - **UI/域隔离**（D-C-03）：本模块不依赖 `hermitix-media`；`CategoryRow`/
//!   `MediaCardItem`/`AssignReport` 为域类型的**镜像**（同 LoginRequest 范式），
//!   转换归 app 组装层（`app/src/media.rs` MediaBridge）。
//! - **异步桥**（05 §9.3 同款通道）：用户动作 → `MediaRequest` 经 app 注入的
//!   `MediaRequestFn` 在 tokio 任务执行；结果以 `MediaEvent` 回合，本页经
//!   `glib::spawn_future_local` 消费 receiver，回主线程渲染。
//! - **交互全部页内化**（D-C-07，B-2b 无模态纪律）：新建/重命名=行内 entry；
//!   删除=两步按钮确认（label 翻「确认？」）；零对话框零模态。
//! - **检索=本地优先**（D-C-04）：Search 请求由 app 侧在已加载基线上内存过滤，
//!   本页只负责提交关键词与渲染回传条目，零 SQL 直连。
//!
//! 冒烟钩子（`inject_loaded`/`activate_*`）：供无服务端环境驱动页面状态机
//! （smoke=1 大断言链的视频页段），与登录页 `set_credentials` 同定位——测试
//! 注入面，不承担生产数据通路（生产事件只从 MediaEvent 来）。

#[allow(unused_imports)]
use std::cell::{Cell, RefCell};
#[allow(unused_imports)]
use std::collections::HashSet;
#[allow(unused_imports)]
use std::rc::Rc;

#[allow(unused_imports)]
use async_channel::Sender;
#[allow(unused_imports)]
use gtk4::prelude::*;
#[allow(unused_imports)]
use gtk4::{
    Align, Box as GtkBox, Button, CheckButton, DropDown, Entry, Expression, Label, ListBox,
    Orientation, StringList,
};

#[allow(unused_imports)]
use crate::pages::{page_header, section};

/// 分类树行（域 `CategoryNode` 镜像：depth 缩进、item_count 服务端子树计数）。
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryRow {
    pub id: String,
    pub name: String,
    pub depth: usize,
    /// 服务端子树条目计数（父含全部子孙）；None=本地视图无计数源。
    pub item_count: Option<i64>,
}

/// 媒体卡条目（域 DTO 镜像：标题+分类+ watched 徽标；批量勾选源）。
#[derive(Debug, Clone, PartialEq)]
pub struct MediaCardItem {
    pub id: String,
    pub title: String,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    pub watched: bool,
}

/// 批量归类报告（域 `BatchOpSummary` 镜像：串行执行 + 错误汇总口径）。
#[derive(Debug, Clone, PartialEq)]
pub struct AssignReport {
    pub total: usize,
    pub succeeded: usize,
    /// (media_id, 人读原因)，顺序=执行顺序。
    pub failures: Vec<(String, String)>,
}

/// 媒体请求（C-1 七变体 + C-2 `DeleteItems` 批量删除；共八变体）。
/// 全部为既有 verified 端点的客户端编排（D-C-04/05/06），零服务端变更。
#[derive(Debug, Clone, PartialEq)]
pub enum MediaRequest {
    /// 全量刷新：分类树 + 条目基线 + 播放统计（服务端分页拉全量 → 落缓存）。
    Refresh,
    /// 新建分类（parent_id=None=顶级）。
    CreateCategory {
        name: String,
        parent_id: Option<String>,
    },
    /// 重命名分类（只改 name；服务端无 parent 移动/sort 写入口）。
    RenameCategory { id: String, name: String },
    /// 删除分类（服务端先清 item 的 category_id 再删）。
    DeleteCategory { id: String },
    /// 分类筛选（None=全部；app 侧含子树语义）。
    FilterByCategory { category_id: Option<String> },
    /// 本地检索（app 侧在基线上内存过滤，零网络往返）。
    Search { keyword: String },
    /// 批量归类（category_id 恒 Some：服务端无法表达清空分类，P2 缺口）。
    Assign {
        media_ids: Vec<String>,
        category_id: Option<String>,
    },
    /// 批量删除（C-2：串行逐条 soft-delete；purge_object=false 仅登记删除，
    /// 真实对象保留——两步确认后由 app 侧编排）。
    DeleteItems { media_ids: Vec<String> },
    /// 播放指定条目（M7-播放入口批①：app 组装层调 hermitix_media::player::play_media
    /// 拉起 mpv；UI 零持有执行器，本请求只是「意图」）。
    Play { media_id: String },
    /// 停止播放（清会话；app 组装层走 mpv stdin quit 优雅退出）。
    StopPlayback,
    /// 推进倍速到下一档（FM-MED-28：0.5~2.0x；档位集合唯一真相在域层
    /// `player::speed_levels`，**UI 不持档位表**——UI 零依赖域 crate 的纪律）。
    /// app 层按域层档位表解析实际倍速并下发；越界由域层 validate_speed 拒绝。
    NextSpeed,
    /// 切换音轨（FM-MED-14：轨索引非负；越界由域层 validate_track_index 拒绝）。
    SetAudioTrack { aid: i64 },
    /// 手动跳过片头（FM-MED-25 有标记 seek；无标记=显式失败，禁假跳过）。
    SkipIntro,
    /// 相对跳转（⑧步：F4 §6.2 底部栏 -10s/+10s；位置未知=显式提示，禁空转）。
    SeekRelative { delta_secs: i64 },
    /// 查询播放位置（⑧步：进度条/时间显示的数据源；1s tick 驱动，
    /// 镜像音乐域 QueryPosition 范式——**请求驱动**，不新增常驻事件通道）。
    QueryPosition,
    /// 绝对跳转（⑫轮：F4「进度条 interactive seek」；目标秒由 UI 按点击比例算出，
    /// **禁越界**——越界判据在域层/纯函数）。
    SeekTo { secs: i64 },
    /// 加载媒体详情（⑭轮：`media.detail` 页；实体 + 元数据双源）。
    LoadDetail { media_id: String },
    /// ㊲轮（Q-P17d）：加载某媒体的**位置型书签**（本地表；详情页「书签」Tab）。
    LoadBookmarks { media_id: String },
    /// ㊲轮（Q-P17d）：删除位置型书签（按书签 id；**带条目 id** → 删后回该条目列表）。
    DeleteBookmark { media_id: String, id: i64 },
    /// ㊳轮（Q-P17d）：**播放器内添加书签**（位置 = UI 侧当前播放位置；**纯本地**写）。
    AddBookmark {
        media_id: String,
        position_secs: i64,
    },
    /// ㊷轮（Q-P17b）：加载某媒体的**版本列表**（服务端 `GET /api/media/{id}/versions`）。
    LoadVersions { media_id: String },
    /// ㊿+3轮（Q-P17c-B）：加载某媒体的**章节列表**（服务端 `GET /api/media/{id}/chapters`）。
    LoadChapters { media_id: String },
    /// ㊿+3轮（Q-P17c-B）：**从章节起播**（原型章节行「起播」动作；起播位置=章节起点）。
    PlayChapter { media_id: String, start_secs: i64 },
    /// ⑮轮：加载转码任务列表（`media.transcode` 页）。
    LoadTranscodeTasks,
    /// ⑮轮：加载转码档位（**只读**列表；口径=客户端只读，服务端下发）。
    LoadTranscodeProfiles,
    /// ⑮轮：提交转码任务（body=item_id+profile，契约盘点 MEDIA-38 订正口径）。
    SubmitTranscode { item_id: String, profile_id: String },
    /// ⑯轮（Q-P24）：**取消转码任务**（服务端 DELETE /api/transcode/{taskId}）。
    CancelTranscode { task_id: String },
    /// ⑮轮：加载观看历史（`media.history` 页；全量记录，limit 默认 50，禁 page/size）。
    LoadHistory,
    /// ⑰轮：加载下载队列（`media.downloads` 页；**全域唯一** engine 的快照）。
    LoadDownloads,
    /// ⑰轮：暂停下载任务。
    PauseDownload { id: String },
    /// ⑰轮：恢复下载任务。
    ResumeDownload { id: String },
    /// ⑰轮：取消下载任务。
    CancelDownload { id: String },
    /// ⑱轮（Q-P28）：续传（失败态专属；重试同 id 任务，**上层只传 id**）。
    RetryDownload { id: String },
    /// ⑲轮：**发起下载**（取 presign 直链 → 提交任务；标题随任务带）。
    StartDownload { media_id: String },
    /// ⑳轮（Q-P27）：**设置下载限速**（kbps；0=不限速）——运行时生效 + 配置持久化。
    SetDownloadLimit { kbps: u32 },
    /// ㊻轮（Q-P42）：**设置音量**（滑杆绝对值；0~100 百分比）。
    SetVolume { volume: u8 },
    /// ㉒轮（Q-P21）：音量**增**（F4 键位 ↑；步长 5%）。
    VolumeUp,
    /// ㉒轮（Q-P21）：音量**减**（F4 键位 ↓；步长 5%）。
    VolumeDown,
    /// ㉒轮（Q-P21）：翻转**静音**（F4 键位 M）。
    ToggleMute,
    /// ㉒轮（Q-P21）：切换**全屏**（F4 键位 F；mpv 窗口自有全屏）。
    ToggleFullscreen,
    /// ⑯轮（Q-P21-C）：切换字幕**可见性**（F4 键位 C「字幕开关/循环」）。
    ToggleSubtitle,
    /// ⑰轮（Q-P21-S）：**截图**（F4 键位 S；落本地缓存并回路径）。
    Screenshot,
    /// 暂停播放（F4 底部控制栏「播放暂停」；会话不断流、进度保留）。
    PausePlayback,
    /// 继续播放（从暂停恢复；不触发终报——位置未变，禁双写）。
    ResumePlayback,
}

/// 媒体事件（app 侧回合 GTK 主循环的终态；每请求恰好一个终态事件，
/// Assign/DeleteItems 例外：ItemsChanged + 报告双事件按序到达；树写操作携带
/// TreeChanged + ItemsChanged 双事件维持条目视图与树口径一致）。
#[derive(Debug, Clone, PartialEq)]
pub enum MediaEvent {
    /// 全量加载完成（初始 Refresh；C-2 起携带播放统计）。
    Loaded {
        categories: Vec<CategoryRow>,
        items: Vec<MediaCardItem>,
        stats: Vec<StatRow>,
    },
    /// 分类树变更（新建/重命名/删除后重取）。
    TreeChanged { categories: Vec<CategoryRow> },
    /// 条目视图变更（筛选/检索结果）。
    ItemsChanged { items: Vec<MediaCardItem> },
    /// 批量归类完成（携带更新后的条目视图）。
    AssignDone {
        report: AssignReport,
        items: Vec<MediaCardItem>,
    },
    /// 批量删除完成（C-2：soft-delete 登记；携带存活条目视图）。
    DeleteDone {
        report: AssignReport,
        items: Vec<MediaCardItem>,
    },
    /// 播放态（playing=是否在播；media_id=None=已停止）。
    /// 镜像音乐域 MusicEvent::PlaybackState（music/types.rs:137-141）。
    /// 位置字段（⑧步）：position_secs/duration_secs = 播放位置/总时长（秒）；
    /// None=位置未知（**禁 0 冒充未知**，mpv 未打出 AV: 进度行即未知）。
    PlaybackState {
        playing: bool,
        media_id: Option<String>,
        position_secs: Option<i64>,
        duration_secs: Option<i64>,
        /// ⑫轮（Q-P16）：已缓冲秒数（`cache-duration` property；None=未知/未读到，
        /// **禁 0 冒充未知**）。
        cache_secs: Option<i64>,
        /// ㉛轮（Q-P45）：**正在缓冲**态（mpv `paused-for-cache`；None=未知/未读到）。
        ///
        /// 与 `cache_secs`（**已缓冲秒数**）**语义不同**，两者并存：前者=「因等缓存而暂停」，
        /// 后者=「已缓冲多少秒」（用于进度条缓冲段比例）。
        buffering: Option<bool>,
    },
    /// 播放控制反馈（③步：倍速/音轨/跳过片头的执行结果出口）。
    PlaybackControl { label: String, message: String },
    /// 失败（request_label 供反馈行人读化）。
    Failed { request: String, message: String },
    /// ⑭轮：媒体详情加载完成（`media.detail` 页；实体 + 元数据双源）。
    ///
    /// 数据用 **UI 自持结构**（`MediaDetailData`）——hermitix-ui **零依赖 hermitix-media**，
    /// 由 **app 层**从域 DTO 转换（禁 UI 直接引用域类型）。
    DetailLoaded { data: MediaDetailData },
    /// ㊲轮（Q-P17d）：**位置型书签**列表（UI 自持结构；app 层从域行转换）。
    ///
    /// 纯本地数据（服务端无书签端点）→ 事件带 `media_id` 供详情页对齐当前条目。
    BookmarksLoaded {
        media_id: String,
        bookmarks: Vec<BookmarkData>,
    },
    /// ㊷轮（Q-P17b）：**版本列表**（UI 自持结构；app 层从域 DTO 转换）。
    ///
    /// 纯服务端数据（同 tmdb_id 的多文件版本；无 tmdb_id → 空列表）。
    VersionsLoaded {
        media_id: String,
        versions: Vec<MediaVersionData>,
    },
    /// ㊿+3轮（Q-P17c-B）：**章节列表**（UI 自持结构；app 层从域 DTO 转换）。
    ChaptersLoaded {
        media_id: String,
        chapters: Vec<ChapterData>,
    },
    /// ⑮轮：转码任务列表（UI 自持结构；app 层从域 DTO 转换）。
    TranscodeTasks { tasks: Vec<TranscodeTaskData> },
    /// ⑮轮：转码档位（**只读**列表）。
    TranscodeProfiles { profiles: Vec<TranscodeProfileData> },
    /// ⑮轮：观看历史行（UI 自持结构）。
    HistoryRows { rows: Vec<HistoryRowData> },
    /// ⑰轮：下载队列行（UI 自持结构；app 层从 net 快照转换）。
    ///
    /// ⑳轮（Q-P33）：`limit_kbps` = **当前实际生效**的限速（kbps；0=不限速）→ UI 回填滑杆
    /// （禁 UI 自持「上次设置值」，会与引擎实际值分裂）。
    DownloadRows {
        rows: Vec<DownloadRowData>,
        limit_kbps: u32,
    },
    /// ㉓轮（Q-P35）：**音频态**（音量 + 静音）——结构化事件（**禁解析 message 文本**取态）。
    ///
    /// 值来自域层**自持真值**（㉒轮「命令即事实」：成功才置态）→ UI 不猜、不解析文本。
    AudioState { volume: u8, muted: bool },
    /// ㉔轮（Q-P36）：**mpv 全屏态**（None = **未知**，禁猜/禁假状态）。
    ///
    /// 值来自域层**回读** mpv `fullscreen` property（回读是真相源 → 不自持）。
    FullscreenState { fullscreen: Option<bool> },
    /// ㉝轮（Q-P14 前半段）：**播放器可用性**（`mpv_available`=是否检测到 mpv 可执行）。
    ///
    /// 结构化事实（**禁**由 UI 解析错误文本反推）；`false` → 播放器页**常显**缺失提示。
    PlayerAvailability { mpv_available: bool },
    /// ⑯轮（Q-P43）：**播放标题**（顶部栏标题；None=未在播/查不到 → 显示「未在播放」）。
    ///
    /// 值来自 app 侧从媒体基线查得（**禁** UI 从 media_id 猜标题——那是编造）。
    PlaybackTitle { title: Option<String> },
    /// ⑯轮（Q-P21-C）：**字幕态**（可见性 + 轨统计；None=**未知**，禁猜）。
    ///
    /// 值来自域层**回读**（`sub-visibility` + `track-list`）→ UI 不猜、不解析文本。
    SubtitleState {
        visible: Option<bool>,
        current: Option<usize>,
        total: Option<usize>,
    },
}

/// 下载队列行（⑰轮 · UI 自持结构）。
///
/// 字段全 Option（未知即 None，禁 0 冒充）；**不含 url**（presign 签名禁入 UI）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DownloadRowData {
    /// 任务 id（动作回传用）。
    pub id: String,
    /// 状态原文（queued/running/paused/done/failed）。
    pub state: String,
    /// 已收字节。
    pub received: u64,
    /// 总字节（None=未知 → **不显示百分比**）。
    pub total: Option<u64>,
    /// 失败原因（None=无失败）。
    pub error: Option<String>,
    /// ⑱轮（Q-P29）：任务标题（None=未提供 → 回落「下载任务 N」序号，禁编造文件名）。
    pub title: Option<String>,
    /// ㊺轮（Q-P30 A1）：**落盘路径**（None=未提供 → 完成行只显示「已完成」，禁编造路径）。
    pub dest_path: Option<String>,
}

/// 转码任务行（⑮轮 · UI 自持结构；字段全 Option，未知即 None）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TranscodeTaskData {
    /// 任务 id。
    pub task_id: String,
    /// 源条目 id。
    pub item_id: Option<String>,
    /// 档位 id。
    pub profile: Option<String>,
    /// 状态原文（服务端给出，如 queued/running/done/failed）。
    pub status: String,
    /// 进度百分比（None=未知，**禁 0 冒充**）。
    pub progress: Option<i64>,
    /// 失败原因（None=无失败）。
    pub error_msg: Option<String>,
}

/// 转码档位（⑮轮 · UI 自持结构；**只读**展示）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TranscodeProfileData {
    /// 档位 id。
    pub id: String,
    /// 档位名。
    pub name: Option<String>,
    /// 档位类型。
    pub kind: Option<String>,
    /// 是否内置档位。
    pub builtin: bool,
}

/// 观看历史行（⑮轮 · UI 自持结构）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HistoryRowData {
    /// 条目 id。
    pub item_id: String,
    /// 播放位置（秒；None=未知）。
    pub position_secs: Option<i64>,
    /// 总时长（秒；None=未知）。
    pub duration_secs: Option<i64>,
    /// 最后播放时间（ISO-8601 原样）。
    pub last_played_at: Option<String>,
}

/// 位置型书签行（㊲轮 · UI 自持结构；app 层从域行转换）。
///
/// 字段全部 `Option`（**未知即 None**，禁空串冒充）；`title=None` → 展示「用户书签」。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BookmarkData {
    /// 书签 id（删除用）。
    pub id: i64,
    /// 所属条目 id。
    pub media_id: String,
    /// 播放位置（秒）。
    pub position_secs: i64,
    /// 标题（None=未命名）。
    pub title: Option<String>,
}

/// 章节行（㊿+3轮 · UI 自持结构；app 层从域 DTO 转换）。
///
/// 字段全部 `Option`（**未知即 None**，禁空串冒充）；`index` 对应原型「章节 N」。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChapterData {
    /// 章节序号（服务端 ffprobe 的 id；缺失 → 回落顺序号）。
    pub index: i64,
    /// 章节标题（None=未命名）。
    pub title: Option<String>,
    /// 起点（秒）。
    pub start_seconds: Option<f64>,
    /// 终点（秒）。
    pub end_seconds: Option<f64>,
}

/// 版本行（㊷轮 · UI 自持结构；app 层从域 DTO 转换）。
///
/// 字段全部 `Option`（**未知即 None**，禁空串冒充）；`is_current` 对应原型「当前」tag。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MediaVersionData {
    /// 版本对应的条目 id（点击切换 = 播放该条目）。
    pub item_id: String,
    /// 版本标题（None=未命名）。
    pub title: Option<String>,
    /// 文件体积（字节）。
    pub file_size: Option<i64>,
    /// 分辨率宽。
    pub width: Option<i64>,
    /// 分辨率高。
    pub height: Option<i64>,
    /// 视频编码。
    pub codec_video: Option<String>,
    /// 音频编码。
    pub codec_audio: Option<String>,
    /// 时长（秒）。
    pub duration: Option<i64>,
    /// 是否为当前条目。
    pub is_current: bool,
}

/// 媒体详情数据（⑭轮 · UI 自持结构；app 层从域 DTO 转换）。
///
/// 字段全部 `Option`（**未知即 None**，禁空串冒充）；渲染判据落 core 纯函数。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MediaDetailData {
    /// 条目 id。
    pub media_id: String,
    /// 条目标题（实体 title → 元数据 title_cn 兜底顺序由 app 决定）。
    pub title: Option<String>,
    /// 分级（1=普通/2=青少年/3=成人 → 展示文案由 core 判据给）。
    pub rating_level: Option<i64>,
    /// 分辨率宽（判画质 tag 用）。
    pub width: Option<i64>,
    /// 分辨率高（判画质 tag 用）。
    pub height: Option<i64>,
    /// 时长（秒；实体 duration）。
    pub duration_secs: Option<i64>,
    /// 简介（元数据 overview）。
    pub overview: Option<String>,
    /// 类型（元数据 genres）。
    pub genres: Option<String>,
    /// 导演（元数据 director）。
    pub director: Option<String>,
    /// 主演（元数据 cast_names）。
    pub cast_names: Option<String>,
    /// 上映日期（元数据 release_date）。
    pub release_date: Option<String>,
    /// 片长分钟（元数据 runtime）。
    pub runtime_minutes: Option<i64>,
}

/// 播放统计行（域 `PlayStatView` 镜像：history 客户端聚合，D-C-06）。
#[derive(Debug, Clone, PartialEq)]
pub struct StatRow {
    pub media_id: String,
    /// join 命中本地标题；未缓存回落 media_id（`cached=false`，UI 标注）。
    pub title: String,
    pub play_count: usize,
    /// 服务端 ISO-8601 原样透传（不解析重排）。
    pub last_played_at: Option<String>,
    /// 标题是否来自本地缓存（false=回落 media_id，未缓存标注）。
    pub cached: bool,
}

/// 请求执行器（app 注入）：须在**非 GTK 线程**完成（tokio 任务），结果经
/// `sender` 回传主循环；线程上下文不满足时允许同步直接回传失败。
pub type MediaRequestFn = Rc<dyn Fn(MediaRequest, Sender<MediaEvent>) + 'static>;

/// 导航触发回调（壳层注入；UI 只发意图，禁 UI 自持窗口句柄）。
///
/// ⑪轮：媒体库页点「播放」成功后需切到**域内路由页** `media.player`；
/// 导航是壳层职责（单一收口 `win.navigate`）→ UI 经本回调请求切页。
pub type NavigateFn = Rc<dyn Fn(&str) + 'static>;

/// 导航触发**共享槽**（app 建槽 → 壳层填回调）：
///
/// 媒体 context 由 **app 组装层**构造（壳层只接收），故壳层无法事后改已构造的
/// context 字段 → 用**共享槽**（`Rc<RefCell<Option<NavigateFn>>>`）由壳层回填。
/// 槽空 → 播放后**不自动切页**（禁假跳转）。
pub type NavigateSlot = Rc<RefCell<Option<NavigateFn>>>;

/// 媒体上下文（app 组装层注入；UI 不持有令牌与网络执行器）。
#[derive(Clone)]
pub struct MediaPageContext {
    /// 当前 Profile 配置的服务端地址（展示；None=未配置）。
    pub server_url: Option<String>,
    pub on_request: MediaRequestFn,
    /// 导航触发共享槽（⑪轮；壳层 build 时回填回调；槽空=不自动切页）。
    pub navigate_slot: NavigateSlot,
    /// ⑭轮：**共享事件通道**（同域多页共用）。
    ///
    /// 背景：app 层回包只发给**请求方**的 sender（请求-响应模型）→ 同域第二张页
    /// （如详情页）收不到别的页发起的请求的回包。→ 本槽让 app 回包**额外**广播到同域所有页，
    /// 各页自行忽略不关心的事件（媒体库页忽略 `DetailLoaded`，详情页忽略 `PlaybackState`）。
    pub events_sender: Sender<MediaEvent>,
    /// 共享事件通道的**接收端**（⑭轮；Receiver 可 clone → 同域多页各自订阅）。
    pub events_receiver: async_channel::Receiver<MediaEvent>,
}

/// 分类名客户端校验（纯函数）：去空白后不得为空（禁发必失败的空转请求，
/// 同 `CategoryCreateBody::validate` 的客户端先行口径）。
pub fn validate_category_name(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return Some("分类名称不能为空".to_string());
    }
    None
}

/// 请求行人读名（纯函数）：失败反馈「{label}失败：{message}」的 label 源。
pub fn request_label(request: &MediaRequest) -> String {
    match request {
        MediaRequest::Refresh => "刷新".to_string(),
        MediaRequest::LoadBookmarks { .. } => "加载书签".to_string(),
        MediaRequest::DeleteBookmark { .. } => "删除书签".to_string(),
        MediaRequest::AddBookmark { .. } => "添加书签".to_string(),
        MediaRequest::LoadVersions { .. } => "加载版本".to_string(),
        MediaRequest::LoadChapters { .. } => "加载章节".to_string(),
        MediaRequest::PlayChapter { .. } => "章节起播".to_string(),
        MediaRequest::CreateCategory { .. } => "新建分类".to_string(),
        MediaRequest::RenameCategory { .. } => "重命名分类".to_string(),
        MediaRequest::DeleteCategory { .. } => "删除分类".to_string(),
        MediaRequest::FilterByCategory { .. } => "分类筛选".to_string(),
        MediaRequest::Search { .. } => "本地检索".to_string(),
        MediaRequest::Assign { .. } => "批量归类".to_string(),
        MediaRequest::DeleteItems { .. } => "批量删除".to_string(),
        MediaRequest::Play { .. } => "播放".to_string(),
        MediaRequest::StopPlayback => "停止".to_string(),
        MediaRequest::NextSpeed => "设置倍速".to_string(),
        MediaRequest::SetAudioTrack { .. } => "切换音轨".to_string(),
        MediaRequest::SkipIntro => "跳过片头".to_string(),
        MediaRequest::SeekRelative { .. } => "跳转".to_string(),
        MediaRequest::QueryPosition => "查询播放位置".to_string(),
        MediaRequest::SeekTo { .. } => "跳转".to_string(),
        MediaRequest::LoadDetail { .. } => "加载详情".to_string(),
        MediaRequest::LoadTranscodeTasks => "加载转码任务".to_string(),
        MediaRequest::LoadTranscodeProfiles => "加载转码档位".to_string(),
        MediaRequest::SubmitTranscode { .. } => "提交转码".to_string(),
        MediaRequest::CancelTranscode { .. } => "取消转码".to_string(),
        MediaRequest::LoadHistory => "加载观看历史".to_string(),
        MediaRequest::LoadDownloads => "加载下载队列".to_string(),
        MediaRequest::PauseDownload { .. } => "暂停下载".to_string(),
        MediaRequest::ResumeDownload { .. } => "恢复下载".to_string(),
        MediaRequest::CancelDownload { .. } => "取消下载".to_string(),
        MediaRequest::RetryDownload { .. } => "续传下载".to_string(),
        MediaRequest::StartDownload { .. } => "发起下载".to_string(),
        MediaRequest::SetDownloadLimit { .. } => "设置下载限速".to_string(),
        MediaRequest::SetVolume { .. } => "设置音量".to_string(),
        MediaRequest::VolumeUp => "增大音量".to_string(),
        MediaRequest::VolumeDown => "减小音量".to_string(),
        MediaRequest::ToggleMute => "切换静音".to_string(),
        MediaRequest::ToggleFullscreen => "切换全屏".to_string(),
        MediaRequest::ToggleSubtitle => "切换字幕".to_string(),
        MediaRequest::Screenshot => "截图".to_string(),
        MediaRequest::PausePlayback => "暂停".to_string(),
        MediaRequest::ResumePlayback => "继续".to_string(),
    }
}

/// 批量报告人读行（纯函数）：与域 `BatchOpSummary::summary_line` **同文案**
/// （UI 独立镜像防跨层漂移；三态由单测钉死）：
/// 全成功=「N 项全部成功」；部分失败=「N/M 成功；失败：id（原因）；…」。
pub fn format_assign_report(report: &AssignReport) -> String {
    if report.failures.is_empty() {
        return format!("{} 项全部成功", report.total);
    }
    let mut line = format!("{}/{} 成功", report.succeeded, report.total);
    line.push_str("；失败：");
    let details: Vec<String> = report
        .failures
        .iter()
        .map(|(id, message)| format!("{id}（{message}）"))
        .collect();
    line.push_str(&details.join("；"));
    line
}

/// 批量条计数文案（纯函数）。
pub fn selected_summary(selected: usize, total: usize) -> String {
    format!("已选 {selected} / 共 {total} 项")
}

/// 失败反馈文案（纯函数）。
pub fn failure_feedback(request: &str, message: &str) -> String {
    format!("{request}失败：{message}")
}

/// 播放目标 id 客户端校验（纯函数）：空白 id 禁发（禁发必失败的空转请求，
/// 同 validate_category_name 纪律）。非空即通过（行级播放，语义同原型
/// P7 剧集行「播放」按钮 index.html:1339-1340）。
pub fn validate_play_target(media_id: &str) -> Option<String> {
    if media_id.trim().is_empty() {
        return Some("播放目标为空（条目数据异常）".to_string());
    }
    None
}

/// 播放时间文案（纯函数，⑧步）：`01:05 / 02:36` 形态（原型 P8:1407）。
/// 位置/时长未知 → `--:-- / --:--`（**禁 0 冒充未知**：mpv 未出进度行即未知）。
pub fn playback_time_text(position_secs: Option<i64>, duration_secs: Option<i64>) -> String {
    fn hms(total: Option<i64>) -> String {
        match total.filter(|secs| *secs >= 0) {
            Some(secs) => {
                let hours = secs / 3600;
                let minutes = (secs % 3600) / 60;
                let seconds = secs % 60;
                if hours > 0 {
                    format!("{hours:02}:{minutes:02}:{seconds:02}")
                } else {
                    format!("{minutes:02}:{seconds:02}")
                }
            }
            None => "--:--".to_string(),
        }
    }
    format!("{} / {}", hms(position_secs), hms(duration_secs))
}

/// 播放控制条文案（纯函数）：倍速/音轨/跳过/暂停/继续五态。
/// 倍速文案沿用原型 P8 的 `1.0×` 形态（index.html:1409）。
pub fn playback_control_text(kind: &str, value: Option<&str>) -> String {
    match (kind, value) {
        ("倍速", Some(speed)) => format!("倍速 {speed}×"),
        ("音轨", Some(track)) => format!("音轨 {track}"),
        ("跳过片头", _) => "已跳过片头".to_string(),
        ("暂停", _) => "已暂停".to_string(),
        ("继续", _) => "播放中".to_string(),
        _ => kind.to_string(),
    }
}

/// 播放态人读文案（纯函数）：播放中/已停止两态。
/// 标题源 = 条目标题（缺标题回落 media_id，禁空文案）。
pub fn playback_state_text(playing: bool, title: Option<&str>, media_id: Option<&str>) -> String {
    match (playing, title, media_id) {
        (true, Some(t), _) => format!("播放中 · {t}"),
        (true, None, Some(id)) => format!("播放中 · {id}"),
        (true, None, None) => "播放中".to_string(),
        (false, Some(t), _) => format!("已停止 · {t}"),
        (false, None, Some(id)) => format!("已停止 · {id}"),
        (false, None, None) => "未播放".to_string(),
    }
}

/// 新建行上下文提示（纯函数）：子级新建点名父分类；顶级明确「顶层」。
pub fn new_category_hint(parent_name: Option<&str>) -> String {
    match parent_name {
        Some(name) => format!("新建子分类于：{name}"),
        None => "新建顶级分类".to_string(),
    }
}

/// 统计行人读行（纯函数；D-C-06）：「标题 · N 次 · 最近 {时间}」；
/// 时间 None=「时间未知」；未缓存标题追加「（未缓存）」标注（非事实源提示）。
pub fn format_stat_line(stat: &StatRow) -> String {
    let mut line = format!("{} · {} 次", stat.title, stat.play_count);
    if !stat.cached {
        line.push_str("（未缓存）");
    }
    line.push_str(&match stat.last_played_at.as_deref() {
        Some(at) => format!(" · 最近 {at}"),
        None => " · 时间未知".to_string(),
    });
    line
}

/// 视频页（C-1/C-2：分类管理 UI 闭环 + 批量删除/访问统计；壳层令牌）。
///
/// 异步桥结构：动作 → `MediaRequest` 经 `context.on_request`；本页经
/// `glib::spawn_future_local` 持有 receiver 循环，`MediaEvent` 回主线程渲染。
///
/// Clone 为指针级克隆（GTK 封装类型 + Rc 状态语义），供壳层持有与冒烟驱动。
#[derive(Clone)]
pub struct MediaPage {
    /// 页根（入 stack；与域页同一 CSS 页结构）。
    pub(crate) page: GtkBox,
    /// 页头反馈行（载入/失败/批量报告统一出口）。
    pub(crate) hint: Label,
    /// 分类树（首行=「全部」；widget_name 绑分类 id / "all"）。
    pub(crate) tree: ListBox,
    pub(crate) categories: Rc<RefCell<Vec<CategoryRow>>>,
    /// 当前条目视图（渲染顺序=勾选收集顺序）。
    pub(crate) item_rows: Rc<RefCell<Vec<MediaCardItem>>>,
    /// 当前筛选（None=全部；UI 与 app 两侧同源：只由用户动作经请求推进）。
    pub(crate) current_filter: Rc<RefCell<Option<String>>>,
    // —— 行内新建/重命名（D-C-07 页内化）——
    pub(crate) new_row: GtkBox,
    pub(crate) new_entry: Entry,
    pub(crate) new_context: Label,
    pub(crate) new_parent: Rc<RefCell<Option<String>>>,
    pub(crate) new_confirm_button: Button,
    pub(crate) rename_row: GtkBox,
    pub(crate) rename_entry: Entry,
    pub(crate) rename_id: Rc<RefCell<Option<String>>>,
    /// 删除两步确认：pending=分类 id + 待复位按钮（换目标即复位旧按钮）。
    pub(crate) pending_delete: Rc<RefCell<Option<String>>>,
    pub(crate) pending_button: Rc<RefCell<Option<Button>>>,
    // —— 工具区 ——
    pub(crate) refresh_button: Button,
    pub(crate) search_entry: Entry,
    pub(crate) search_button: Button,
    /// 停止播放按钮（M7-播放入口批①：清会话；mpv 不可用时由 app 侧显式失败）。
    pub(crate) stop_playback_button: Button,
    /// 播放中标志（由 PlaybackState 事件驱动；媒体库页播放态提示用）。
    ///
    /// ⑪轮：播放控制行已**迁到播放器页**（`media.player`）——原型 P6 媒体库页无控制行、
    /// P8 播放器页有（index.html:1404-1417）。此处只留播放态标志供页头提示。
    pub(crate) playing: Rc<Cell<bool>>,
    /// 「待切播放器页」标志（⑪轮）：媒体库页点「播放」→ 播放成功后切 `media.player`。
    /// 标志置位 = 本次播放由本页发起（避免外部触发的播放把用户从别的页拽走）。
    pub(crate) pending_player_route: Rc<Cell<bool>>,
    /// 导航触发共享槽（⑪轮；壳层回填；槽空=不自动切页）。
    pub(crate) navigate_slot: super::types::NavigateSlot,
    // —— 批量条 ——
    pub(crate) selected_label: Label,
    /// 勾选 id 集合（渲染时 set_active 的 suppress 防递归改集合）。
    pub(crate) selected_ids: Rc<RefCell<HashSet<String>>>,
    pub(crate) select_all_button: Button,
    pub(crate) all_selected: Rc<Cell<bool>>,
    pub(crate) target_dropdown: DropDown,
    /// DropDown 选中索引 → 分类 id（模型重建时同序刷新）。
    pub(crate) target_ids: Rc<RefCell<Vec<String>>>,
    pub(crate) assign_button: Button,
    /// 批量删除两步确认（C-2 + D-C-07）：pending=首击翻「确认？」，二击发请求。
    pub(crate) delete_button: Button,
    pub(crate) delete_pending: Rc<Cell<bool>>,
    pub(crate) item_count_label: Label,
    pub(crate) items_list: ListBox,
    /// set_active 回压 toggled 的抑制位。
    pub(crate) suppress_toggle: Rc<Cell<bool>>,
    // —— 访问统计（C-2：history 客户端聚合，D-C-06）——
    pub(crate) stats_count_label: Label,
    pub(crate) stats_list: ListBox,
    pub(crate) stat_rows: Rc<RefCell<Vec<StatRow>>>,
    /// 回合通道发送端（app 执行器每次请求克隆一份）。
    pub(crate) events_sender: Sender<MediaEvent>,
    pub(crate) context: MediaPageContext,
}
