//! 路由类型层与纯判据（05 §1.2 骨架 + §1.4 页面地图）。
//!
//! 方案已定（05-前端实现详设.md §1.2）：
//! - `RouteId`（`"media.library"` / `"shell.home"`，**域前缀防撞车**）；
//! - `RouteDecl { id, title_key, guard, pane }`（**const 数据，域自描述**）；
//! - 二级键 `(DomainId, RouteId)`（域前缀 + 域内页）。
//!
//! 本模块只落**类型 + 纯判据**（可单测、零依赖）；**注册表（装配态）**归 ui 壳层
//! （壳层持 `HashMap<DomainId, &'static [RouteDecl]>`，域 unload = 移除该域条目，
//! 与 §1.2「域 unload 后该域全部路由不可达」一致）。
//!
//! 纪律：core **无会话概念** → `RouteGuard` 只做**门槛判据枚举 + 可读谓词**，
//! **禁在 core 判权限**（权限判定实现属 app 层）。

/// 域 id（`media` / `video` / `books` …）——与 05 §1.4 页面地图的域前缀一致。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DomainId(pub &'static str);

/// 路由 id（`media.library` / `shell.home`）——**域前缀防撞车**。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RouteId(pub &'static str);

/// 路由访问门槛（**判据枚举**，非权限判定实现；权限判定属 app 层会话/Guard）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteGuard {
    /// 公开（无需登录）。
    Public,
    /// 需登录。
    LoginRequired,
    /// 需分级过滤（kid Profile）。
    ProfileFiltered,
    /// 需资源 Guard（如 GPU/Audio 独占）。
    ResourceGuard,
}

impl RouteGuard {
    /// 是否需要登录态。
    pub fn requires_login(self) -> bool {
        matches!(
            self,
            RouteGuard::LoginRequired | RouteGuard::ProfileFiltered
        )
    }

    /// 是否需要资源 Guard（如 GPU/Audio 独占）。
    pub fn is_resource_guard(self) -> bool {
        matches!(self, RouteGuard::ResourceGuard)
    }
}

/// 页的载体形态（决定壳层用内容栈 / 沉浸窗 / 模态承载）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneKind {
    /// 内容栈页（域内页栈的常规页）。
    Content,
    /// 沉浸窗（独立 ApplicationWindow，如 book.reader）。
    Immersive,
    /// 模态页。
    Modal,
}

/// 路由声明（**const 数据，域自描述**；05 §1.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteDecl {
    /// 路由 id（域前缀式，全局唯一）。
    pub id: RouteId,
    /// 标题键（i18n 键；此处给中文页面名键位）。
    pub title_key: &'static str,
    /// 访问门槛。
    pub guard: RouteGuard,
    /// 载体形态。
    pub pane: PaneKind,
}

/// 二级键 `(DomainId, RouteId)`——域前缀 + 域内页（05 §1.2 表查找键）。
pub fn route_key(domain: DomainId, route: RouteId) -> (DomainId, RouteId) {
    (domain, route)
}

/// 按 id 精确解析路由声明；未知 id → None（**禁回落猜路由**）。
pub fn resolve_route(decls: &'static [RouteDecl], id: &str) -> Option<&'static RouteDecl> {
    decls.iter().find(|decl| decl.id.0 == id)
}

/// 域默认页 = 注册表**首项**（域自注册时声明顺序即默认序；05 §1.3「回域时重建栈并落到该路由」）。
/// 空声明切片 → None（**禁造默认页**）。
pub fn default_route(decls: &'static [RouteDecl]) -> Option<&'static RouteDecl> {
    decls.first()
}

/// 路由可达判据（域未 unload = 该域声明非空且含该路由；§1.2「域 unload 后该域全部路由不可达」）。
pub fn route_reachable(decls: &'static [RouteDecl], id: &str) -> bool {
    resolve_route(decls, id).is_some()
}

/// 路由归属域（纯函数）：路由 id 的**域前缀**（点前段）。
/// 无点 → None（**禁猜归属**：域内路由 id 必带点）。
pub fn route_domain_prefix(id: &str) -> Option<&str> {
    id.split_once('.').map(|(prefix, _)| prefix)
}

/// 路由归属一致性判据（纯函数）：路由 id 前缀必须 == 注册表 key（域 id）。
///
/// 用途：注册表 key 与其声明的路由前缀**不一致**时（如误把 `MEDIA_ROUTES` 挂到
/// `video` 域），若不校验就会**跨域误命中**（域内路由 id 被解析到别的域）。
/// → 本函数返回 false，调用方**跳过该域**（禁跨域误命中）。
pub fn route_belongs_to(domain: &str, route_id: &str) -> bool {
    route_domain_prefix(route_id) == Some(domain)
}

/// media 域 id。
pub const MEDIA_DOMAIN: DomainId = DomainId("media");

/// media 域路由声明（05 §1.4 页面地图六行；**顺序即默认页序**）。
pub const MEDIA_ROUTES: &[RouteDecl] = &[
    RouteDecl {
        id: RouteId("media.library"),
        title_key: "media.library",
        guard: RouteGuard::LoginRequired,
        pane: PaneKind::Content,
    },
    RouteDecl {
        id: RouteId("media.detail"),
        title_key: "media.detail",
        guard: RouteGuard::LoginRequired,
        pane: PaneKind::Content,
    },
    RouteDecl {
        id: RouteId("media.player"),
        title_key: "media.player",
        guard: RouteGuard::ResourceGuard,
        pane: PaneKind::Content,
    },
    RouteDecl {
        id: RouteId("media.transcode"),
        title_key: "media.transcode",
        guard: RouteGuard::LoginRequired,
        pane: PaneKind::Content,
    },
    RouteDecl {
        id: RouteId("media.history"),
        title_key: "media.history",
        guard: RouteGuard::LoginRequired,
        pane: PaneKind::Content,
    },
    RouteDecl {
        id: RouteId("media.downloads"),
        title_key: "media.downloads",
        guard: RouteGuard::LoginRequired,
        pane: PaneKind::Content,
    },
];

/// 播放缓冲比例（纯函数，唯一真相）：cache/duration → 百分数，钳制到 [0,100]。
///
/// ⑫轮（Q-P16）：判据落 **core**（ui 与域共用一份——hermitix-ui **零依赖 hermitix-media**，
/// 故禁在 ui 层复刻此判据）。
/// - 时长未知/≤0 → None（**禁 0% 假装已知**）；
/// - 缓冲未知 → None（禁渲染缓冲段）。
pub fn buffer_percent(cache_secs: Option<i64>, duration_secs: Option<i64>) -> Option<f64> {
    let cache = cache_secs.filter(|c| *c >= 0)?;
    let duration = duration_secs.filter(|d| *d > 0)?;
    let raw = cache as f64 / duration as f64 * 100.0;
    Some(raw.clamp(0.0, 100.0))
}

/// 进度条点击位置 → 绝对秒（纯函数，唯一真相）：F4「进度条 interactive seek」。
///
/// ⑫轮：判据落 **core**（ui/域共用；ui 零依赖 hermitix-media）。
/// - 比例越界（<0 / >1）→ None（**禁越界跳转**）；
/// - 时长未知/≤0 → None（禁猜时长）；
/// - 否则 = 比例 × 时长（取整秒）。
pub fn seek_target_seconds(percent: f64, duration_secs: Option<i64>) -> Option<i64> {
    if !percent.is_finite() || percent < 0.0 || percent > 1.0 {
        return None;
    }
    let duration = duration_secs.filter(|d| *d > 0)?;
    Some((percent * duration as f64).floor() as i64)
}

/// 播放器页键位动作（⑬轮 · Q-P15）：F4:41 键位合同的**当前有能力**部分。
///
/// 只含**已有能力**的键位：无能力/无数据源的键位（字幕/截图/JKL）
/// **不接**（接了就是假键位，登记 Q-P21）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlayerKeyAction {
    /// 空格：按当前暂停态发暂停或继续（**禁 UI toggle 猜态**）。
    TogglePause,
    /// ←：快退 10s。
    SeekBackward,
    /// →：快进 10s。
    SeekForward,
    /// 数字键 1~9：跳到进度 10%~90%。
    JumpPercent(f64),
    /// Esc：pop 域内页栈（回该域默认页；F5 §7.7 + F3:69）。
    PopDomainPage,
    /// ㉓轮（Q-P35）：↑：音量增（步长 5%，㉒轮能力侧）。
    VolumeUp,
    /// ㉓轮（Q-P35）：↓：音量减（步长 5%）。
    VolumeDown,
    /// ㉓轮（Q-P35）：M：翻转静音（域层自持当前态）。
    ToggleMute,
    /// ㉓轮（Q-P35）：F：切换全屏（mpv 窗口自有全屏；客户端**无句柄**→禁回显客户端态）。
    ToggleFullscreen,
    /// ⑯轮（Q-P21-C）：C：字幕**可见性**开关（F4:41「字幕开关/循环」；轨循环另用 `cycle sub`）。
    ToggleSubtitle,
    /// ⑰轮（Q-P21-S）：S：截图（F4:41「S 截图」；mpv `screenshot-to-file`）。
    Screenshot,
}

/// 数字键 → 进度比例（纯函数）：键位 1~9 → 0.1~0.9。
/// 越界键（0 / >9 / 非数字）→ None（**禁猜比例**）。
pub fn progress_key_percent(key: u32) -> Option<f64> {
    if !(1..=9).contains(&key) {
        return None;
    }
    Some(key as f64 / 10.0)
}

/// 键位 → 播放器动作（纯函数，唯一真相）：F4:41 键位合同的**当前有能力**部分。
///
/// - `space` → `TogglePause`；
/// - `Left` / `Right` → ±10s；
/// - 数字键 `1`~`9` → `JumpPercent(0.1~0.9)`；
/// - `Escape` → `PopDomainPage`；
/// - 其余键 → None（**不做假键位**）。
pub fn player_key_action(key: &str) -> Option<PlayerKeyAction> {
    match key {
        "space" => Some(PlayerKeyAction::TogglePause),
        "Left" => Some(PlayerKeyAction::SeekBackward),
        "Right" => Some(PlayerKeyAction::SeekForward),
        "Escape" => Some(PlayerKeyAction::PopDomainPage),
        "Up" => Some(PlayerKeyAction::VolumeUp),
        "Down" => Some(PlayerKeyAction::VolumeDown),
        "m" | "M" => Some(PlayerKeyAction::ToggleMute),
        "f" | "F" => Some(PlayerKeyAction::ToggleFullscreen),
        "c" | "C" => Some(PlayerKeyAction::ToggleSubtitle),
        "s" | "S" => Some(PlayerKeyAction::Screenshot),
        other => {
            let digit = other.parse::<u32>().ok()?;
            progress_key_percent(digit).map(PlayerKeyAction::JumpPercent)
        }
    }
}

/// 媒体详情页：时长文案（纯函数，唯一真相）：`2h36m` / `36m`；未知 → None。
///
/// ⑭轮：判据落 core（ui 与域共用一份，禁在 ui 层各写字符串拼装）。
pub fn media_duration_text(seconds: Option<i64>) -> Option<String> {
    let total = seconds.filter(|s| *s >= 0)?;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    if hours > 0 {
        Some(format!("{hours}h{minutes}m"))
    } else {
        Some(format!("{minutes}m"))
    }
}

/// 下载任务可执行动作（⑰轮 · 纯函数，唯一真相）：按状态给出可用动作集。
///
/// 终态（done/failed）→ **无可用动作**（禁显示点了没反应的假控件）；
/// paused → 恢复 + 取消；其余活动态（queued/running）→ 暂停 + 取消。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadActions {
    /// 仅展示（终态）。
    None,
    /// 暂停 + 取消。
    PauseCancel,
    /// 恢复 + 取消。
    ResumeCancel,
    /// ⑱轮（Q-P28）：续传 + 取消（**失败态专属**；done 态不显示——无需续传）。
    RetryCancel,
}

/// 下载任务动作集判定（纯函数）：状态 → 可用动作。
pub fn download_actions(state: &str) -> DownloadActions {
    match state {
        "paused" => DownloadActions::ResumeCancel,
        "queued" | "running" => DownloadActions::PauseCancel,
        // ⑱轮：失败态 → 续传 + 取消（done 态不显示续传——已完成无需续传）。
        "failed" => DownloadActions::RetryCancel,
        // 其余终态与未知态 → 无动作（**禁假控件**）。
        _ => DownloadActions::None,
    }
}

/// 下载进度百分比（⑰轮 · 纯函数）：received/total → 0..=100；
/// total 未知 → None（**禁 0 冒充未知**）。
pub fn download_progress_percent(received: u64, total: Option<u64>) -> Option<f64> {
    let total = total.filter(|t| *t > 0)?;
    Some(((received as f64 / total as f64) * 100.0).clamp(0.0, 100.0))
}

/// 下载文件名派生（⑲轮 · 纯函数，唯一真相）：`{media_id}[.{format}]`。
///
/// - **标题不入路径**（标题是展示字段，可能含 `/ : * ? " < > |` 等非法字符）→
///   用服务生成的稳定 `media_id` + `format` 派生；
/// - `format` 未知/空白 → **无扩展名**（**禁猜** `mp4`）；
/// - `format` 含路径分隔符或非法字符 → **丢弃该 format**（只留 id），防目录穿越。
pub fn download_file_name(media_id: &str, format: Option<&str>) -> String {
    let id = media_id.trim();
    let mut name = id.to_string();
    if let Some(format) = format.map(str::trim).filter(|f| !f.is_empty()) {
        // 只接受「字母数字 + 点」组成的扩展名（禁路径分隔符与其他非法字符）。
        let safe = format
            .trim_start_matches('.')
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.');
        if safe {
            name.push('.');
            name.push_str(format.trim_start_matches('.'));
        }
    }
    name
}

/// 下载限速换算：kbps → MB/s（⑳轮 UI 滑杆用；**纯函数**，ui 与 app 共用一份）。
///
/// 口径依据：net/download.rs「`config.network.bandwidth_limit_kbps`」+ config.example.toml
/// （方案口径 = kbps）vs 原型 P15 限速卡（滑杆 0~20 **MB/s**）→ 换算判据落 core。
/// 0 kbps → 0.0 MB/s（**0 = 不限速**，禁显示成「限速 0 MB/s」）。
pub fn download_limit_mb_per_sec(kbps: u32) -> f64 {
    f64::from(kbps) / 8.0
}

/// 下载限速换算：MB/s → kbps（⑳轮 UI 滑杆 → 请求单位）。
///
/// - **向上取整**（避免实际限速低于用户设定：用户设 1 MB/s → 8 kbps 恰好；
///   小数如 1.5 MB/s → 12 kbps，保证不小于设定值）；
/// - 负/非有限 → **0 = 不限速**（禁负值进引擎）；
/// - 上限夹到 `u32::MAX`（防溢出）。
pub fn download_limit_kbps(mb_per_sec: f64) -> u32 {
    if !mb_per_sec.is_finite() || mb_per_sec <= 0.0 {
        return 0;
    }
    let kbps = (mb_per_sec * 8.0).ceil();
    if kbps >= f64::from(u32::MAX) {
        return u32::MAX;
    }
    kbps as u32
}

/// ㉝轮（Q-P14 前半段）：mpv 缺失提示**是否应显示**（纯函数，唯一真相）。
///
/// `mpv_available=true` → **不显示**（禁「已就绪」之类噪声）；`false` → 显示缺失提示。
pub fn mpv_missing_notice_visible(mpv_available: bool) -> bool {
    !mpv_available
}

/// ㉝轮（Q-P14 前半段）：**mpv 缺失提示**文案（纯函数，唯一真相）。
///
/// 口径：明说「未检测到 mpv」+「播放不可用」+ **三条处置途径**（安装 mpv / 设 `HERMITIX_MPV` /
/// 加入 PATH）—— 禁只说「播放失败」（用户不知怎么办）。
pub fn mpv_missing_notice_text() -> &'static str {
    "未检测到 mpv 可执行 · 播放不可用 · 请安装 mpv，或设置 HERMITIX_MPV 环境变量，或将 mpv 加入 PATH"
}

/// ⑰轮（Q-P21-S）：截图文件名（纯函数，唯一真相；**禁路径穿越 / 禁覆盖**）。
///
/// - `media_id` 中的路径分隔符与非法字符（`/` `\\` `:` 等）→ 替换为 `_`；
/// - 空 / 全非法 → `media`（禁空名）；
/// - 拼 `screenshot-<safe_id>-<timestamp>.png`（**时间戳防同名覆盖**）。
pub fn screenshot_file_name(media_id: &str, timestamp: &str) -> String {
    let safe: String = media_id
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        })
        .collect();
    let safe = safe.trim().trim_matches('.').to_string();
    let safe = if safe.is_empty() {
        "media"
    } else {
        safe.as_str()
    };
    let stamp: String = timestamp
        .chars()
        .map(|ch| if ch.is_ascii_digit() { ch } else { '_' })
        .collect();
    let stamp = if stamp.is_empty() {
        "0"
    } else {
        stamp.as_str()
    };
    format!("screenshot-{safe}-{stamp}.png")
}

// ㊲轮（Q-P17d）：书签展示判据已拆至 `core/src/bookmark.rs`（rule-22 按主题拆分）；
// 此处 re-export → 调用方路径 `hermitix_core::router::*` 零改动。
pub use crate::bookmark::{bookmark_time_text, bookmark_title_text};

/// ⑯轮（Q-P24）：转码任务**是否可取消**（纯函数，唯一真相）。
///
/// 终态（done/failed/canceled/cancelled）→ **不可取消**（禁对已结束任务发取消）；
/// 其余（pending/queued/running/未知）→ 可取消（未知态**允许尝试**，由服务端裁决）。
pub fn transcode_task_cancellable(status: &str) -> bool {
    !matches!(
        status.trim().to_ascii_lowercase().as_str(),
        "done" | "failed" | "canceled" | "cancelled"
    )
}

/// ⑯轮（Q-P43）：OSD 顶部栏**自动隐藏延时**（卷F4:36「3s 自动隐藏」）。
pub const OSD_TOPBAR_HIDE_DELAY: std::time::Duration = std::time::Duration::from_secs(3);

/// ⑯轮（Q-P43）：OSD 顶部栏**可见性**判据（纯函数，唯一真相；卷F4:36）。
///
/// - `error` / `buffering` / `paused` → **恒可见**（F4:36「暂停/缓冲/错误时强制常显」）；
/// - `last_input_at=None` → **可见**（刚进入页面，尚未有输入 → 不立即隐藏）；
/// - 否则：距最近输入 ≥ `OSD_TOPBAR_HIDE_DELAY` → **隐藏**；< 延时 → 可见。
///
/// 判据落 core（禁在 UI 线程里各写一份阈值）。
pub fn osd_topbar_visible(
    since_last_input: Option<std::time::Duration>,
    paused: bool,
    buffering: bool,
    error: bool,
) -> bool {
    if paused || buffering || error {
        return true;
    }
    match since_last_input {
        None => true,
        Some(elapsed) => elapsed < OSD_TOPBAR_HIDE_DELAY,
    }
}

/// 播放器页字幕态文案（⑯轮 · Q-P21-C；纯函数，唯一真相）。
///
/// - `visible=None`（未知）→ 「字幕 --」（**禁猜**）；
/// - 轨统计已知 → 「字幕 2/3 · 开」/「字幕 2/3 · 关」（current=None → 「字幕 ?/3 · 开」）；
/// - 轨统计未知 → 「字幕 · 开」/「字幕 · 关」（轨数未知 → **禁猜**）。
pub fn subtitle_display_text(
    visible: Option<bool>,
    current: Option<usize>,
    total: Option<usize>,
) -> String {
    let Some(visible) = visible else {
        return "字幕 --".to_string();
    };
    let state = if visible { "开" } else { "关" };
    match (current, total) {
        (Some(current), Some(total)) => format!("字幕 {current}/{total} · {state}"),
        (None, Some(total)) => format!("字幕 ?/{total} · {state}"),
        _ => format!("字幕 · {state}"),
    }
}

/// 播放器页 mpv 全屏态文案（㉔轮 · Q-P36；纯函数，唯一真相）。
///
/// - `Some(true)` → 「mpv 全屏」；`Some(false)` → 「mpv 窗口」；
/// - `None`（未知）→ 「mpv 全屏 --」（**禁猜**；不得回落「窗口」= 假状态）；
/// - 文案**必须写明「mpv」**：mpv 窗口全屏 ≠ 客户端 kiosk 全屏（F5:91/122）→
///   禁混用（否则用户误以为客户端进全屏）。
pub fn fullscreen_display_text(fullscreen: Option<bool>) -> String {
    match fullscreen {
        Some(true) => "mpv 全屏".to_string(),
        Some(false) => "mpv 窗口".to_string(),
        None => "mpv 全屏 --".to_string(),
    }
}

/// 播放器页音量文案（㉓轮 · Q-P35；纯函数，唯一真相）。
///
/// - `muted=true` → 「静音」（**优先于**音量数值，静音时音量不可见更贴实况）；
/// - `volume=None`（未知）→ 「音量 --」（**禁猜数值**）；
/// - 否则 → 「音量 N%」。
pub fn volume_display_text(volume: Option<u8>, muted: bool) -> String {
    if muted {
        return "静音".to_string();
    }
    match volume {
        Some(value) => format!("音量 {value}%"),
        None => "音量 --".to_string(),
    }
}

/// 下载状态文案（⑯轮 · Q-P23；纯函数，唯一真相）。
///
/// 状态值为服务端/引擎给出的原文（`queued`/`running`/`paused`/`done`/`failed`）。
/// 未知状态 → **原样透出**（禁编造已知状态名）。
pub fn download_state_text(state: &str) -> String {
    match state {
        "queued" => "排队中".to_string(),
        "running" => "下载中".to_string(),
        "paused" => "已暂停".to_string(),
        "done" => "已完成".to_string(),
        "failed" => "失败".to_string(),
        other => other.to_string(),
    }
}

/// 媒体详情页：时钟文案（纯函数，唯一真相）：`01:05` / `02:36`（**保留秒**）。
///
/// ⑮轮：与 `media_duration_text`（`2h36m`，用于简介/档位）**分属两种形态**——
/// 进度条与历史行用时钟形态（秒级可见），简介用时长形态。未知 → None。
pub fn media_clock_text(seconds: Option<i64>) -> Option<String> {
    let total = seconds.filter(|s| *s >= 0)?;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        Some(format!("{hours:02}:{minutes:02}:{secs:02}"))
    } else {
        Some(format!("{minutes:02}:{secs:02}"))
    }
}

/// 媒体详情页：画质 tag（纯函数，唯一真相）：4K / 1080P / 720P / 480P；未知 → None。
///
/// ⑭轮：原型 P7 的「4K HDR」tag **无独立字段** → 由 width/height 推（**禁猜画质**：
/// 任一未知 → None，不渲染 tag）。
pub fn media_quality_tag(width: Option<i64>, height: Option<i64>) -> Option<String> {
    let w = width.filter(|v| *v > 0)?;
    let h = height.filter(|v| *v > 0)?;
    let long_edge = w.max(h);
    match long_edge {
        v if v >= 3800 => Some("4K".to_string()),
        v if v >= 1900 => Some("1080P".to_string()),
        v if v >= 1200 => Some("720P".to_string()),
        v if v >= 600 => Some("480P".to_string()),
        _ => None,
    }
}

/// 媒体详情页：副标题行（纯函数，唯一真相）：
/// `年份 · 类型 · 时长 · 导演：X · 主演：A / B`——**缺项跳过**（禁空片段、禁「未知」占位）。
///
/// ⑭轮：release_date 取前 4 位年份；runtime 为**分钟**（服务端元数据口径）。
pub fn media_meta_line(
    release_date: Option<&str>,
    genres: Option<&str>,
    runtime_minutes: Option<i64>,
    director: Option<&str>,
    cast_names: Option<&str>,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(year) = release_date
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| {
            s.get(0..4)
                .filter(|part| part.chars().all(|c| c.is_ascii_digit()))
        })
    {
        parts.push(year.to_string());
    }
    if let Some(genre) = genres.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(genre.to_string());
    }
    if let Some(minutes) = runtime_minutes.filter(|m| *m > 0) {
        parts.push(format!("{minutes} 分钟"));
    }
    if let Some(director) = director.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(format!("导演：{director}"));
    }
    if let Some(cast) = cast_names.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(format!("主演：{cast}"));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P1：media 域 6 路由齐备且 id 精确（§1.4 页面地图六行）。
    #[test]
    fn media_routes_cover_page_map_six_rows() {
        assert_eq!(MEDIA_ROUTES.len(), 6, "media 域 6 个路由（05 §1.4）");
        for id in [
            "media.library",
            "media.detail",
            "media.player",
            "media.transcode",
            "media.history",
            "media.downloads",
        ] {
            assert!(
                resolve_route(MEDIA_ROUTES, id).is_some(),
                "media 域应含路由 {id}"
            );
        }
    }

    /// P2：域默认页 = `media.library`（注册表首项）。
    #[test]
    fn default_route_is_library_page() {
        let decl = default_route(MEDIA_ROUTES).expect("media 域应有默认页");
        assert_eq!(decl.id, RouteId("media.library"));
    }

    /// P3：RouteGuard 纯谓词（LoginRequired/ProfileFiltered 需登录；ResourceGuard 需资源）。
    #[test]
    fn route_guard_predicates() {
        assert!(RouteGuard::LoginRequired.requires_login());
        assert!(RouteGuard::ProfileFiltered.requires_login());
        assert!(!RouteGuard::Public.requires_login());
        assert!(!RouteGuard::LoginRequired.is_resource_guard());
        assert!(RouteGuard::ResourceGuard.is_resource_guard());
    }

    /// P3b：media.player 的门槛是资源 Guard（GPU/Audio，§1.4「登录+Guard(GPU/Audio)」）。
    #[test]
    fn player_route_requires_resource_guard() {
        let player = resolve_route(MEDIA_ROUTES, "media.player").expect("应存在");
        assert!(player.guard.is_resource_guard(), "播放器需 GPU/Audio Guard");
    }

    /// N1：未知路由 id → None（**禁回落猜路由**）。
    #[test]
    fn resolve_unknown_route_returns_none() {
        assert!(resolve_route(MEDIA_ROUTES, "media.nope").is_none());
        assert!(resolve_route(MEDIA_ROUTES, "video.library").is_none());
        assert!(resolve_route(MEDIA_ROUTES, "media.library.extra").is_none());
    }

    /// N2：空声明切片 → default_route = None（**禁造默认页**）。
    #[test]
    fn empty_decls_have_no_default_route() {
        let empty: &[RouteDecl] = &[];
        assert!(default_route(empty).is_none());
        assert!(!route_reachable(empty, "media.library"));
    }

    /// 域未 unload 判据：声明非空且含该路由 → 可达。
    #[test]
    fn route_reachable_follows_domain_decls() {
        assert!(route_reachable(MEDIA_ROUTES, "media.player"));
        assert!(!route_reachable(MEDIA_ROUTES, "media.unknown"));
    }

    /// ⑭轮：媒体详情页展示判据（正例 + 反例：未知 → None/空行，禁猜/禁空片段）。
    #[test]
    fn media_detail_criteria_cover_known_and_unknown() {
        // 时长：9360s → 2h36m；未知 → None。
        assert_eq!(media_duration_text(Some(9360)), Some("2h36m".to_string()));
        assert_eq!(media_duration_text(Some(2160)), Some("36m".to_string()));
        assert_eq!(media_duration_text(None), None);
        // 时钟形态（保留秒）：65s → 01:05；9360s → 02:36:00；未知 → None。
        assert_eq!(media_clock_text(Some(65)), Some("01:05".to_string()));
        assert_eq!(media_clock_text(Some(156)), Some("02:36".to_string()));
        assert_eq!(media_clock_text(Some(9360)), Some("02:36:00".to_string()));
        assert_eq!(media_clock_text(None), None);
        // 画质：3840×2160 → 4K；1920×1080 → 1080P；未知 → None（禁猜画质）。
        assert_eq!(
            media_quality_tag(Some(3840), Some(2160)),
            Some("4K".to_string())
        );
        assert_eq!(
            media_quality_tag(Some(1920), Some(1080)),
            Some("1080P".to_string())
        );
        assert_eq!(media_quality_tag(None, Some(1080)), None);
        assert_eq!(media_quality_tag(Some(1920), None), None);
        // 副标题行：缺项跳过（禁空片段）；全缺 → 空串（不渲染该行）。
        assert_eq!(
            media_meta_line(
                Some("2026-03-01"),
                Some("科幻 / 冒险"),
                Some(156),
                Some("D· Denis"),
                Some("A / B")
            ),
            "2026 · 科幻 / 冒险 · 156 分钟 · 导演：D· Denis · 主演：A / B"
        );
        assert_eq!(
            media_meta_line(None, None, None, None, None),
            "",
            "全缺 → 空串（调用方据此不渲染该行）"
        );
        assert_eq!(
            media_meta_line(None, Some("科幻"), None, None, None),
            "科幻",
            "缺项跳过，禁出现「· ·」空片段"
        );
    }

    /// ⑰轮：下载动作集与进度百分比（正例 + 反例：终态无动作/total 未知 → None）。
    #[test]
    fn download_actions_and_progress_reject_fake_controls() {
        // 正例：活动态 → 暂停+取消；暂停态 → 恢复+取消。
        assert_eq!(download_actions("running"), DownloadActions::PauseCancel);
        assert_eq!(download_actions("queued"), DownloadActions::PauseCancel);
        assert_eq!(download_actions("paused"), DownloadActions::ResumeCancel);
        // 反例：终态 → 无动作（禁假控件）；未知态 → 无动作。
        assert_eq!(download_actions("done"), DownloadActions::None);
        // ⑱轮：失败态 → 续传 + 取消（done 不给续传——已完成无需续传）。
        assert_eq!(download_actions("failed"), DownloadActions::RetryCancel);
        assert_eq!(download_actions("failed"), DownloadActions::RetryCancel);
        assert_eq!(download_actions("weird"), DownloadActions::None);
        // 进度：已知总量 → 百分比；总量未知/为零 → None（禁 0 冒充）。
        assert_eq!(download_progress_percent(50, Some(200)), Some(25.0));
        assert_eq!(download_progress_percent(0, None), None);
        assert_eq!(download_progress_percent(0, Some(0)), None);
    }

    /// ⑲轮：下载文件名派生（正例 + 反例：format 非法/未知 → 不带扩展名，禁猜/禁目录穿越）。
    #[test]
    fn download_file_name_rejects_unsafe_format() {
        assert_eq!(download_file_name("m1", Some("mkv")), "m1.mkv");
        assert_eq!(download_file_name("m1", Some(".mp4")), "m1.mp4");
        // 反例：format 未知/空白 → 无扩展名（禁猜 mp4）。
        assert_eq!(download_file_name("m1", None), "m1");
        assert_eq!(download_file_name("m1", Some("  ")), "m1");
        // 反例：format 含路径分隔符 → 丢弃 format（防目录穿越），只留 id。
        assert_eq!(download_file_name("m1", Some("../evil")), "m1");
        assert_eq!(download_file_name("m1", Some("a/b")), "m1");
    }

    /// ⑳轮：下载限速换算（正例双向 + 反例：0/负/非有限 → 不限速）。
    #[test]
    fn download_limit_conversion_is_bidirectional() {
        assert_eq!(download_limit_mb_per_sec(80), 10.0);
        assert_eq!(download_limit_kbps(10.0), 80);
        // 反例：0 → 不限速（双向都是 0，禁「限速 0 MB/s」歧义）。
        assert_eq!(download_limit_mb_per_sec(0), 0.0);
        assert_eq!(download_limit_kbps(0.0), 0);
        // 反例：负/非有限 → 0 = 不限速（禁负值进引擎）。
        assert_eq!(download_limit_kbps(-5.0), 0);
        assert_eq!(download_limit_kbps(f64::NAN), 0);
        assert_eq!(download_limit_kbps(f64::INFINITY), 0);
        // 小数向上取整（实际限速不小于设定值）。
        assert_eq!(download_limit_kbps(1.5), 12);
    }

    /// ㉝轮（Q-P14 前半段）：mpv 缺失提示**显隐**判据（正例 + 反例：有 mpv 时**不显示**噪声）。
    #[test]
    fn mpv_missing_notice_hidden_when_available() {
        assert!(mpv_missing_notice_visible(false), "缺 mpv 时应显示提示");
        assert!(!mpv_missing_notice_visible(true), "有 mpv 时禁显示噪声");
    }

    /// ㉝轮（Q-P14 前半段）：mpv 缺失提示文案（正例：含三条处置途径，禁只说「播放失败」）。
    #[test]
    fn mpv_missing_notice_lists_recovery_paths() {
        let text = mpv_missing_notice_text();
        assert!(text.contains("mpv"), "应点明缺的是 mpv");
        assert!(text.contains("播放不可用"), "应明说影响（禁只说失败）");
        assert!(text.contains("HERMITIX_MPV"), "应给出环境变量途径");
        assert!(text.contains("PATH"), "应给出 PATH 途径");
    }

    /// ⑰轮（Q-P21-S）：截图文件名（正例 + 反例：路径穿越 → 安全名；空 id → media）。
    #[test]
    fn screenshot_file_name_is_path_safe() {
        assert_eq!(
            screenshot_file_name("m1", "1700000000123"),
            "screenshot-m1-1700000000123.png"
        );
        // 反例①：路径穿越串 → 路径分隔符被替换且**前导点被去掉**（禁隐藏目录/相对路径）。
        let evil = screenshot_file_name("../evil", "123");
        assert_eq!(evil, "screenshot-_evil-123.png");
        assert!(!evil.contains('/'), "禁路径穿越");
        assert!(!evil.contains('\\'), "禁路径穿越");
        assert!(!evil.contains(".."), "禁相对路径片段");
        // 反例②：空 id → `media`（禁空名）。
        assert_eq!(screenshot_file_name("", "123"), "screenshot-media-123.png");
        // 反例③：时间戳非数字 → 替换（禁文件名注入分隔符）。
        assert_eq!(
            screenshot_file_name("m1", "12/34"),
            "screenshot-m1-12_34.png"
        );
    }

    /// ⑯轮（Q-P24）：转码任务可取消性（正例：非终态可取消；反例：终态禁取消）。
    #[test]
    fn transcode_task_cancellable_rejects_terminal_states() {
        assert!(transcode_task_cancellable("running"));
        assert!(transcode_task_cancellable("pending"));
        assert!(transcode_task_cancellable("queued"));
        assert!(transcode_task_cancellable(""));
        assert!(!transcode_task_cancellable("done"));
        assert!(!transcode_task_cancellable("failed"));
        assert!(!transcode_task_cancellable("canceled"));
        assert!(!transcode_task_cancellable("cancelled"));
    }

    /// ⑯轮（Q-P43）：OSD 顶部栏可见性（正例 + 反例：3s 无输入 → 隐藏；暂停/缓冲/错误 → 恒可见）。
    #[test]
    fn osd_topbar_hides_after_delay_but_stays_on_pause_buffer_error() {
        use std::time::Duration;
        // 正例①：刚有输入 → 可见。
        assert!(osd_topbar_visible(
            Some(Duration::from_millis(500)),
            false,
            false,
            false
        ));
        // 正例②：无输入记录（刚进页面）→ 可见。
        assert!(osd_topbar_visible(None, false, false, false));
        // 反例①：3s 无输入 → 隐藏。
        assert!(!osd_topbar_visible(
            Some(Duration::from_secs(3)),
            false,
            false,
            false
        ));
        // 反例②：暂停 / 缓冲 / 错误 → **恒可见**（F4:36 强制常显）。
        assert!(osd_topbar_visible(
            Some(Duration::from_secs(60)),
            true,
            false,
            false
        ));
        assert!(osd_topbar_visible(
            Some(Duration::from_secs(60)),
            false,
            true,
            false
        ));
        assert!(osd_topbar_visible(
            Some(Duration::from_secs(60)),
            false,
            false,
            true
        ));
    }

    /// ⑯轮（Q-P21-C）：字幕态文案（正例 + 反例：未知 → 「字幕 --」，禁猜轨数/可见性）。
    #[test]
    fn subtitle_display_text_distinguishes_unknown_from_known() {
        assert_eq!(
            subtitle_display_text(Some(true), Some(2), Some(3)),
            "字幕 2/3 · 开"
        );
        assert_eq!(
            subtitle_display_text(Some(false), Some(2), Some(3)),
            "字幕 2/3 · 关"
        );
        assert_eq!(
            subtitle_display_text(Some(true), None, Some(3)),
            "字幕 ?/3 · 开"
        );
        assert_eq!(subtitle_display_text(Some(true), None, None), "字幕 · 开");
        // 反例：可见性未知 → 「字幕 --」（**禁猜**）。
        assert_eq!(subtitle_display_text(None, Some(2), Some(3)), "字幕 --");
    }

    /// ㉔轮（Q-P36）：mpv 全屏态文案（正例 + 反例：未知 → 「mpv 全屏 --」，禁猜/禁假状态）。
    #[test]
    fn fullscreen_display_text_distinguishes_mpv_window_state() {
        assert_eq!(fullscreen_display_text(Some(true)), "mpv 全屏");
        assert_eq!(fullscreen_display_text(Some(false)), "mpv 窗口");
        // 反例：未知 → 「mpv 全屏 --」（**禁**回落「mpv 窗口」= 假状态）。
        assert_eq!(fullscreen_display_text(None), "mpv 全屏 --");
    }

    /// ㉓轮（Q-P35）：音量文案（正例 + 反例：未知 → 「音量 --」，禁猜数值；静音优先）。
    #[test]
    fn volume_display_text_handles_unknown_and_muted() {
        assert_eq!(volume_display_text(Some(80), false), "音量 80%");
        assert_eq!(volume_display_text(Some(80), true), "静音");
        assert_eq!(volume_display_text(None, false), "音量 --");
        assert_eq!(volume_display_text(None, true), "静音");
    }

    /// ⑯轮：下载状态文案（已知五态 + 未知原样透出，禁编造）。
    #[test]
    fn download_state_text_covers_known_states() {
        assert_eq!(download_state_text("queued"), "排队中");
        assert_eq!(download_state_text("running"), "下载中");
        assert_eq!(download_state_text("paused"), "已暂停");
        assert_eq!(download_state_text("done"), "已完成");
        assert_eq!(download_state_text("failed"), "失败");
        // 反例：未知状态 → 原样透出（禁编造已知状态名）。
        assert_eq!(download_state_text("weird"), "weird");
    }

    /// ⑬轮（Q-P15）：键位 → 动作映射（正例四类 + 反例：无能力键位/越界数字 → None）。
    #[test]
    fn player_key_action_covers_capable_keys_only() {
        assert_eq!(
            player_key_action("space"),
            Some(PlayerKeyAction::TogglePause)
        );
        assert_eq!(
            player_key_action("Left"),
            Some(PlayerKeyAction::SeekBackward)
        );
        assert_eq!(
            player_key_action("Right"),
            Some(PlayerKeyAction::SeekForward)
        );
        assert_eq!(
            player_key_action("Escape"),
            Some(PlayerKeyAction::PopDomainPage)
        );
        assert_eq!(
            player_key_action("3"),
            Some(PlayerKeyAction::JumpPercent(0.3))
        );
        // ㉓轮（Q-P35）：音量/静音/全屏**已有能力**（㉒轮能力侧）→ 键位已接。
        assert_eq!(player_key_action("Up"), Some(PlayerKeyAction::VolumeUp));
        assert_eq!(player_key_action("Down"), Some(PlayerKeyAction::VolumeDown));
        assert_eq!(player_key_action("m"), Some(PlayerKeyAction::ToggleMute));
        assert_eq!(player_key_action("M"), Some(PlayerKeyAction::ToggleMute));
        assert_eq!(
            player_key_action("f"),
            Some(PlayerKeyAction::ToggleFullscreen)
        );
        assert_eq!(
            player_key_action("F"),
            Some(PlayerKeyAction::ToggleFullscreen)
        );
        // ⑯轮（Q-P21-C）：字幕可见性开关**已有能力**（㉘轮能力侧）→ 键位已接。
        assert_eq!(
            player_key_action("c"),
            Some(PlayerKeyAction::ToggleSubtitle)
        );
        assert_eq!(
            player_key_action("C"),
            Some(PlayerKeyAction::ToggleSubtitle)
        );
        // ⑰轮（Q-P21-S）：截图**已有能力**（㉚轮能力侧）→ 键位已接。
        assert_eq!(player_key_action("s"), Some(PlayerKeyAction::Screenshot));
        assert_eq!(player_key_action("S"), Some(PlayerKeyAction::Screenshot));
        // 反例：**仍无能力**的键位（JKL）→ 不做假键位。
        assert_eq!(player_key_action("j"), None);
        // 反例：越界数字键 → None（禁猜比例）。
        assert_eq!(player_key_action("0"), None);
        assert_eq!(progress_key_percent(0), None);
        assert_eq!(progress_key_percent(10), None);
        assert_eq!(progress_key_percent(9), Some(0.9));
    }

    /// ⑫轮（Q-P16）：缓冲比例与点击跳转判据（正例 + 反例：未知 → None，禁 0%/越界）。
    #[test]
    fn buffer_and_seek_criteria_reject_unknown_and_out_of_range() {
        assert_eq!(buffer_percent(Some(50), Some(200)), Some(25.0));
        assert_eq!(buffer_percent(Some(500), Some(200)), Some(100.0));
        assert_eq!(buffer_percent(None, Some(200)), None);
        assert_eq!(buffer_percent(Some(50), None), None);
        assert_eq!(seek_target_seconds(0.5, Some(200)), Some(100));
        assert_eq!(seek_target_seconds(-0.1, Some(200)), None);
        assert_eq!(seek_target_seconds(1.1, Some(200)), None);
        assert_eq!(seek_target_seconds(0.5, None), None);
    }

    /// 路由归属一致性：前缀必须 == 域 key（防跨域误命中）。
    #[test]
    fn route_belongs_to_requires_matching_prefix() {
        assert!(route_belongs_to("media", "media.player"));
        // 反例：域 key 与路由前缀不一致 → 不属该域（禁跨域误命中）。
        assert!(!route_belongs_to("video", "media.player"));
        // 反例：无点 id → 无归属（禁猜归属）。
        assert!(!route_belongs_to("media", "player"));
        assert_eq!(route_domain_prefix("media.player"), Some("media"));
        assert_eq!(route_domain_prefix("player"), None);
    }

    /// 二级键：(DomainId, RouteId) 组合可区分同 id 不同域。
    #[test]
    fn route_key_is_two_level() {
        assert_ne!(
            route_key(MEDIA_DOMAIN, RouteId("media.library")),
            route_key(DomainId("video"), RouteId("media.library"))
        );
    }
}
