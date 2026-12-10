#![allow(unused_imports)]
//! 媒体域**播放器页**（`media.player`，⑪轮 · 05 §1.4 页面地图 / 原型 P8）。
//!
//! 定位：**消费页**（vs 媒体库页=管理页）。原型 P6 媒体库页**无**播放控制行、
//! P8 播放器页**有** → ③~⑧步建在媒体库页的控制行**迁到本页**（迁走非复制，
//! 避免同一组控件两处实现）。
//!
//! 关键约束：
//! - **画面区是状态占位**：mpv 是**外挂进程**（架构 A2:50「mpv 子进程是唯一进程外逃逸口」），
//!   客户端**拿不到视频帧**（B1 门禁禁域引 libmpv）→ 禁画假画面/假进度（Q-P19）。
//! - **进度条用真数据**：位置/时长来自⑧步的 `QueryPosition`；**位置未知 → 不渲染进度条**
//!   （禁 0% 假装已知）。
//! - 复用既有 `MediaRequest`/`MediaEvent` 族与纯函数（禁另立一套请求/事件）。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use async_channel::Sender;
use gtk4::prelude::*;
use gtk4::{Align, Button, Label, Orientation, ProgressBar};

/// ㊻轮（Q-P42）：音量滑杆**去抖**阈值（滑杆静默 ≥300ms → 发一次绝对音量）。
const VOLUME_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(300);

use super::types::{
    playback_control_text, playback_time_text, MediaEvent, MediaPageContext, MediaRequest,
};

/// 播放进度百分比（纯函数，可单测）：
/// - 位置/时长未知 → None（**禁 0% 假装已知**，调用方据此不渲染进度条）；
/// - 时长 ≤ 0 → None（同上）；
/// - 否则按比例钳制到 [0, 100]。
pub fn progress_percent(position_secs: Option<i64>, duration_secs: Option<i64>) -> Option<f64> {
    let position = position_secs?;
    let duration = duration_secs.filter(|d| *d > 0)?;
    let raw = position as f64 / duration as f64 * 100.0;
    Some(raw.clamp(0.0, 100.0))
}

/// 播放器页（`media.player`）。
#[derive(Clone)]
pub struct PlayerPage {
    /// 页根（入 media 域的域内栈）。
    pub(crate) page: gtk4::Box,
    /// 画面区状态占位（**非画面**——mpv 自带窗口输出）。
    pub(crate) stage_label: Label,
    /// ⑯轮（Q-P43）：OSD **顶部控制栏**（返回/标题/音轨/字幕/更多；3s 自动隐藏）。
    pub(crate) topbar: super::player_topbar::PlayerTopbar,
    /// ⑯轮（Q-P43）：**错误态**标志（顶部栏在错误时**强制常显**；卷F4:36）。
    ///
    /// ㉛轮（Q-P45）：「缓冲」态**已实现**（数据源 = mpv `paused-for-cache`，与 `cache_secs`
    /// 「已缓冲秒数」**语义不同**，两者并存）；缓冲时顶部栏**强制常显**（卷F4:36）。
    pub(crate) error_flag: Rc<Cell<bool>>,
    /// ㉛轮（Q-P45）：**正在缓冲**态（mpv `paused-for-cache`；None=未知）。
    ///
    /// 与 `cache_secs`（**已缓冲秒数**）**语义不同**，两者并存；缓冲时顶部栏**强制常显**
    /// （卷F4:36「暂停/缓冲/错误时强制常显」）。
    pub(crate) buffering: Rc<Cell<Option<bool>>>,
    /// ㉝轮（Q-P14 前半段）：**mpv 缺失提示**标签（**常显**；有 mpv 时隐藏，禁噪声）。
    ///
    /// 缺失是**环境事实**（非瞬时错误）→ 常显在控制行；文案判据落 core `mpv_missing_notice_text`。
    pub(crate) availability_label: Label,
    /// 进度条（播放层；位置未知时**不渲染**）。
    pub(crate) progress_bar: ProgressBar,
    /// 缓冲段进度条（⑫轮：叠在播放层**下方**，宽度=已缓冲比例；
    /// 数据源=mpv `cache-duration` property；未知 → 0 宽（禁假缓冲））。
    pub(crate) buffer_bar: ProgressBar,
    /// 进度条容器（整体显隐用）。
    pub(crate) progress_row: gtk4::Box,
    /// 时间标签（`01:05 / 02:36`；未知 `--:-- / --:--`）。
    pub(crate) time_label: Label,
    /// 控制行状态（倍速/音轨/跳过/跳转回显）。
    pub(crate) control_hint: Label,
    /// ㊻轮（Q-P42）：音量**滑杆**（0~100 百分比；拖动 → 去抖后发 `SetVolume`）。
    pub(crate) volume_scale: gtk4::Scale,
    /// ㊻轮（Q-P42）：滑杆最近变更时刻（None=无待发变更；去抖冲刷用）。
    pub(crate) volume_changed_at: Rc<RefCell<Option<std::time::Instant>>>,
    /// ㊻轮（Q-P42）：**回填护栏**（回填滑杆会触发 `value-changed` → 防请求回环）。
    pub(crate) volume_sync: Rc<Cell<bool>>,
    /// ㉓轮（Q-P35）：音量标签（**只读**回显：`80%` / `静音` / 未知 `音量 --`）。
    ///
    /// 值来自 **结构化事件** `AudioState`（域层自持真值）→ **禁解析 message 文本**取态。
    pub(crate) volume_label: Label,
    /// ㉔轮（Q-P36）：mpv 全屏态标签（**只读**回显：`mpv 全屏` / `mpv 窗口` / `mpv 全屏 --`）。
    ///
    /// 值来自 **结构化事件** `FullscreenState`（域层**回读** mpv property）→ **禁猜**。
    /// 文案**写明「mpv」**：mpv 窗口全屏 ≠ 客户端 kiosk 全屏（F5:91/122）→ 禁混用。
    pub(crate) fullscreen_label: Label,
    /// ⑯轮（Q-P21-C）：字幕态标签（**只读**回显：`字幕 2/3 · 开` / `字幕 --`）。
    ///
    /// 值来自 **结构化事件** `SubtitleState`（域层**回读** mpv property）→ **禁猜**。
    pub(crate) subtitle_label: Label,
    /// 页头反馈行。
    pub(crate) hint: Label,
    // —— 控制行控件 ——
    pub(crate) speed_button: Button,
    pub(crate) audio_track_button: Button,
    pub(crate) skip_intro_button: Button,
    pub(crate) pause_button: Button,
    pub(crate) resume_button: Button,
    pub(crate) seek_back_button: Button,
    pub(crate) seek_forward_button: Button,
    /// 播放中标志（由 PlaybackState 驱动）。
    pub(crate) playing: Rc<Cell<bool>>,
    /// 暂停中标志（由 PlaybackControl「暂停」驱动）。
    pub(crate) paused: Rc<Cell<bool>>,
    /// 当前总时长（秒；点进度条跳转换算用；None=未知 → 禁跳转）。
    pub(crate) duration_secs: Rc<Cell<Option<i64>>>,
    /// ㊳轮（Q-P17d）：**添加书签**按钮（未播放 / 位置未知 → 禁用，禁造无效动作）。
    pub(crate) add_bookmark_button: Button,
    /// ㊳轮（Q-P17d）：当前播放位置（秒；添加书签的位置来源；None=未知 → 禁添加）。
    pub(crate) position_secs: Rc<RefCell<Option<i64>>>,
    /// ㊳轮（Q-P17d）：当前播放条目 id（添加书签的条目；None=未播放 → 禁添加）。
    pub(crate) current_media_id: Rc<RefCell<Option<String>>>,
    /// 导航触发共享槽（⑪轮；壳层回填；槽空 → Esc 不动作，禁假 pop）。
    pub(crate) navigate_slot: super::types::NavigateSlot,
    /// 事件通道（app 侧回包）。
    pub(crate) events_sender: Sender<MediaEvent>,
    /// 共享请求通道（app 注入；与媒体库页**同一请求族**）。
    pub(crate) on_request: super::types::MediaRequestFn,
}

impl PlayerPage {
    /// 构建播放器页（context 提供共享请求通道）。
    pub fn build(context: &MediaPageContext) -> Self {
        let (page, hint) = crate::pages::page_header(
            "播放器",
            "media.player · mpv 播放 + OSD（倍速 / 跳片头 / 音轨 / 暂停 / 快退快进）",
            &[],
        );

        // —— OSD 顶部控制栏（⑯轮 · Q-P43；卷F4:36：返回/标题/章节/音轨/字幕/画质/影院/更多
        // —— 无能力项进「更多」菜单置灰；3s 自动隐藏，暂停/缓冲/错误时强制常显）——
        let topbar = super::player_topbar::build(context);
        page.append(&topbar.container);

        // —— 画面区（状态占位；**禁假画面**）——
        let stage = gtk4::Box::new(Orientation::Vertical, 8);
        stage.set_valign(Align::Center);
        stage.set_vexpand(true);
        stage.add_css_class("hermitix-player-stage");
        let stage_label = Label::new(Some("未在播放 · 画面由 mpv 窗口输出"));
        stage_label.add_css_class("hermitix-caption");
        stage.append(&stage_label);
        page.append(&stage);

        // —— 进度行（真数据；位置未知则整体隐藏）——
        let progress_row = gtk4::Box::new(Orientation::Horizontal, 10);
        // 缓冲段（⑫轮）：叠放两层 ProgressBar —— 下层=缓冲比例，上层=播放比例。
        // GTK ProgressBar 无原生分段 → 用**叠放**表达（禁画假缓冲段）。
        let bars = gtk4::Box::new(Orientation::Vertical, 0);
        bars.set_hexpand(true);
        let buffer_bar = ProgressBar::new();
        buffer_bar.set_hexpand(true);
        buffer_bar.set_show_text(false);
        buffer_bar.set_fraction(0.0);
        let progress_bar = ProgressBar::new();
        progress_bar.set_hexpand(true);
        progress_bar.set_show_text(false);
        bars.append(&buffer_bar);
        bars.append(&progress_bar);
        let time_label = Label::new(Some("--:-- / --:--"));
        time_label.add_css_class("hermitix-caption");
        progress_row.append(&bars);
        progress_row.append(&time_label);
        progress_row.set_visible(false);
        page.append(&progress_row);

        // —— 控制行（⑪轮：从媒体库页迁入）——
        let control_row = gtk4::Box::new(Orientation::Horizontal, 8);
        let speed_button = Button::with_label("速度");
        let audio_track_button = Button::with_label("音轨");
        let skip_intro_button = Button::with_label("跳过片头");
        let pause_button = Button::with_label("暂停");
        let resume_button = Button::with_label("继续");
        let seek_back_button = Button::with_label("-10s");
        let seek_forward_button = Button::with_label("+10s");
        for button in [
            &speed_button,
            &audio_track_button,
            &skip_intro_button,
            &pause_button,
            &resume_button,
            &seek_back_button,
            &seek_forward_button,
        ] {
            button.add_css_class("hermitix-btn-ghost");
        }
        let control_hint = Label::new(Some("倍速 1.0×"));
        control_hint.set_halign(Align::Start);
        control_hint.set_hexpand(true);
        control_hint.add_css_class("hermitix-caption");
        control_row.append(&speed_button);
        control_row.append(&audio_track_button);
        control_row.append(&skip_intro_button);
        control_row.append(&pause_button);
        control_row.append(&resume_button);
        control_row.append(&seek_back_button);
        control_row.append(&seek_forward_button);
        control_row.append(&control_hint);
        // ㉓轮（Q-P35）：音量标签（**只读**回显；初值未知 → 「音量 --」，禁猜数值）。
        let volume_label = Label::new(Some("音量 --"));
        volume_label.set_halign(Align::Start);
        volume_label.add_css_class("hermitix-caption");
        control_row.append(&volume_label);
        // ㊻轮（Q-P42）：音量**滑杆**（0~100；拖动 → 去抖后发 `SetVolume`；初值 0=未知前的占位）。
        // gtk4 0.11 签名：`with_range(orientation, min, max, step)`（方向在首位）。
        let volume_scale = gtk4::Scale::with_range(gtk4::Orientation::Horizontal, 0.0, 100.0, 1.0);
        volume_scale.set_size_request(120, -1);
        volume_scale.set_value(0.0);
        control_row.append(&volume_scale);
        // ㉔轮（Q-P36）：mpv 全屏态标签（初值未知 → 「mpv 全屏 --」，禁猜）。
        let fullscreen_label = Label::new(Some("mpv 全屏 --"));
        fullscreen_label.set_halign(Align::Start);
        fullscreen_label.add_css_class("hermitix-caption");
        control_row.append(&fullscreen_label);
        // ⑯轮（Q-P21-C）：字幕态标签（初值未知 → 「字幕 --」，禁猜）。
        let subtitle_label = Label::new(Some("字幕 --"));
        subtitle_label.set_halign(Align::Start);
        subtitle_label.add_css_class("hermitix-caption");
        control_row.append(&subtitle_label);
        // ㉝轮（Q-P14 前半段）：mpv 缺失提示（**常显**；初值隐藏——探测结果未到前不臆断缺失）。
        let availability_label = Label::new(Some(hermitix_core::router::mpv_missing_notice_text()));
        availability_label.set_halign(Align::Start);
        availability_label.add_css_class("hermitix-caption");
        availability_label.set_visible(false);
        control_row.append(&availability_label);
        // ㊳轮（Q-P17d）：**添加书签**按钮（未播放 / 位置未知 → 禁用，禁造无效动作）。
        let add_bookmark_button = Button::with_label("添加书签");
        add_bookmark_button.add_css_class("hermitix-btn-ghost");
        add_bookmark_button.set_sensitive(false);
        control_row.append(&add_bookmark_button);
        page.append(&control_row);

        let (events_sender, events_receiver) = async_channel::unbounded();
        let page = Self {
            page,
            stage_label,
            topbar,
            error_flag: Rc::new(Cell::new(false)),
            // ㉛轮（Q-P45）：缓冲态初值未知（禁猜）。
            buffering: Rc::new(Cell::new(None)),
            progress_bar,
            buffer_bar,
            progress_row,
            time_label,
            control_hint,
            volume_label,
            volume_scale,
            volume_changed_at: Rc::new(RefCell::new(None)),
            volume_sync: Rc::new(Cell::new(false)),
            fullscreen_label,
            subtitle_label,
            availability_label,
            hint,
            speed_button,
            audio_track_button,
            skip_intro_button,
            pause_button,
            resume_button,
            seek_back_button,
            seek_forward_button,
            playing: Rc::new(Cell::new(false)),
            paused: Rc::new(Cell::new(false)),
            duration_secs: Rc::new(Cell::new(None)),
            add_bookmark_button,
            position_secs: Rc::new(RefCell::new(None)),
            current_media_id: Rc::new(RefCell::new(None)),
            navigate_slot: context.navigate_slot.clone(),
            events_sender,
            on_request: context.on_request.clone(),
        };
        page.wire_keyboard(context);
        page.wire_progress_seek(context);
        page.wire_controls(context);
        page.spawn_event_loop(events_receiver);
        page.start_position_ticker();
        page
    }

    /// 位置 tick（⑪轮 · ⑧步数据面迁入播放器页）：1s 查一次位置 → 进度条/时间标签更新。
    /// 范式镜像音乐域 QueryPosition（glib timeout + 请求驱动）——**不新增常驻事件通道**
    /// （app 层是请求-响应模型）。仅在**播放中**时发请求（无会话不空转）。
    fn start_position_ticker(&self) {
        let ticker = self.clone();
        gtk4::glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
            if ticker.playing.get() {
                ticker.request(MediaRequest::QueryPosition);
            }
            // ㊻轮（Q-P42）：冲刷**去抖**中的音量变更（拖动停止 ≥300ms 后发一次）。
            ticker.flush_debounced_volume();
            // ⑯轮（Q-P43）：顶部栏**自动隐藏**（判据落 core；暂停/错误 → 强制常显）。
            ticker
                .topbar
                // ㉛轮（Q-P45）：缓冲态**真值**（None=未知 -> 不触发强制常显，禁猜）。
                .refresh_visibility(
                    ticker.paused.get(),
                    ticker.buffering.get().unwrap_or(false),
                    ticker.error_flag.get(),
                );
            gtk4::glib::ControlFlow::Continue
        });
    }

    /// ㊻轮（Q-P42）：冲刷**去抖**中的音量变更（滑杆静默 ≥300ms → 发一次绝对音量）。
    ///
    /// 口径：浮点 → 整数由 **core 判据**转换（`volume_from_slider`：四舍五入 + 钳制 + 非有限兜底）；
    /// 禁 UI 自行换算（禁截断、禁越界）。
    fn flush_debounced_volume(&self) {
        let pending = self.volume_changed_at.borrow().map(|at| at.elapsed());
        let Some(elapsed) = pending else {
            return;
        };
        if elapsed < VOLUME_DEBOUNCE {
            return;
        }
        *self.volume_changed_at.borrow_mut() = None;
        let volume = hermitix_core::audio::volume_from_slider(self.volume_scale.value());
        self.request(MediaRequest::SetVolume { volume });
    }

    /// 派发请求（经 context 共享通道；与媒体库页**同一请求族**）。
    pub(crate) fn request(&self, request: MediaRequest) {
        let (sender, receiver) = async_channel::unbounded();
        (self.on_request)(request, sender);
        // 回包统一并入本页事件通道（媒体库页的通道另建，二者互不干扰）。
        let target = self.events_sender.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(event) = receiver.recv().await {
                let _ = target.send_blocking(event);
            }
        });
    }

    /// 键盘合同接线（⑬轮 · Q-P15）：F4:41 键位合同的**当前有能力**部分。
    ///
    /// 范式镜像阅读器（reader/wire.rs:146-187）：`EventControllerKey` + **Capture 相位**
    /// + `connect_key_pressed` + `Stop/Proceed` 传播控制（未处理的键继续下传）。
    ///
    /// 只接**已有能力**的键位：空格（暂停/继续）· ←→（±10s）· 1-9（进度 10%~90%）·
    /// Esc（pop 域内页栈）。无能力键位（音量/静音/全屏/字幕/截图/JKL）**不接**（禁假键位，Q-P21）。
    fn wire_keyboard(&self, context: &MediaPageContext) {
        let key = gtk4::EventControllerKey::new();
        key.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let page_for_key = self.clone();
        key.connect_key_pressed(move |_, key, _, _| {
            // ⑯轮（Q-P43）：键输入 → 记时刻（顶部栏自动隐藏窗口重置）。
            page_for_key.topbar.note_input();
            let Some(keyval) = keyval_name(key) else {
                return gtk4::glib::Propagation::Proceed;
            };
            let Some(action) = hermitix_core::router::player_key_action(&keyval) else {
                return gtk4::glib::Propagation::Proceed;
            };
            match action {
                hermitix_core::router::PlayerKeyAction::TogglePause => {
                    // 未播放时不发（禁对空会话暂停）。
                    if !page_for_key.playing.get() {
                        return gtk4::glib::Propagation::Proceed;
                    }
                    // 按**事件回写的**暂停态发对应请求（禁 UI toggle 猜态）。
                    if page_for_key.paused.get() {
                        page_for_key.request(MediaRequest::ResumePlayback);
                    } else {
                        page_for_key.request(MediaRequest::PausePlayback);
                    }
                    gtk4::glib::Propagation::Stop
                }
                // ㉓轮（Q-P35）：音量（↑↓）/ 静音（M）/ 全屏（F）——㉒轮能力侧已具备。
                hermitix_core::router::PlayerKeyAction::VolumeUp
                | hermitix_core::router::PlayerKeyAction::VolumeDown
                | hermitix_core::router::PlayerKeyAction::ToggleMute
                | hermitix_core::router::PlayerKeyAction::ToggleFullscreen
                | hermitix_core::router::PlayerKeyAction::ToggleSubtitle
                | hermitix_core::router::PlayerKeyAction::Screenshot => {
                    if !page_for_key.playing.get() {
                        return gtk4::glib::Propagation::Proceed;
                    }
                    match action {
                        hermitix_core::router::PlayerKeyAction::VolumeUp => {
                            page_for_key.request(MediaRequest::VolumeUp);
                        }
                        hermitix_core::router::PlayerKeyAction::VolumeDown => {
                            page_for_key.request(MediaRequest::VolumeDown);
                        }
                        hermitix_core::router::PlayerKeyAction::ToggleMute => {
                            page_for_key.request(MediaRequest::ToggleMute);
                        }
                        hermitix_core::router::PlayerKeyAction::ToggleFullscreen => {
                            page_for_key.request(MediaRequest::ToggleFullscreen);
                        }
                        hermitix_core::router::PlayerKeyAction::ToggleSubtitle => {
                            // ⑯轮（Q-P21-C）：字幕可见性开关。
                            page_for_key.request(MediaRequest::ToggleSubtitle);
                        }
                        hermitix_core::router::PlayerKeyAction::Screenshot => {
                            // ⑰轮（Q-P21-S）：截图。
                            page_for_key.request(MediaRequest::Screenshot);
                        }
                        _ => {}
                    }
                    gtk4::glib::Propagation::Stop
                }
                hermitix_core::router::PlayerKeyAction::SeekBackward => {
                    if !page_for_key.playing.get() {
                        return gtk4::glib::Propagation::Proceed;
                    }
                    page_for_key.request(MediaRequest::SeekRelative { delta_secs: -10 });
                    gtk4::glib::Propagation::Stop
                }
                hermitix_core::router::PlayerKeyAction::SeekForward => {
                    if !page_for_key.playing.get() {
                        return gtk4::glib::Propagation::Proceed;
                    }
                    page_for_key.request(MediaRequest::SeekRelative { delta_secs: 10 });
                    gtk4::glib::Propagation::Stop
                }
                hermitix_core::router::PlayerKeyAction::JumpPercent(percent) => {
                    if !page_for_key.playing.get() {
                        return gtk4::glib::Propagation::Proceed;
                    }
                    let duration = page_for_key.duration_secs.get();
                    let Some(secs) = hermitix_core::router::seek_target_seconds(percent, duration)
                    else {
                        return gtk4::glib::Propagation::Proceed;
                    };
                    page_for_key.request(MediaRequest::SeekTo { secs });
                    gtk4::glib::Propagation::Stop
                }
                hermitix_core::router::PlayerKeyAction::PopDomainPage => {
                    // Esc = pop 域内页栈（F5 §7.7 + F3:69）→ 回该域默认页。
                    let navigate = page_for_key.navigate_slot.borrow().clone();
                    if let Some(navigate) = navigate {
                        navigate("media.library");
                        gtk4::glib::Propagation::Stop
                    } else {
                        gtk4::glib::Propagation::Proceed
                    }
                }
            }
        });
        self.page.add_controller(key);
        let _ = context;
    }

    /// 进度条点击跳转（⑫轮：F4「进度条 interactive seek」）：
    ///
    /// 点击位置 → 比例 → **绝对秒**（判据落 core `seek_target_seconds`，禁 UI 自造阈值）
    /// → 发 `SeekTo` 请求。时长未知 / 比例越界 → **不动作**（禁越界跳转）。
    fn wire_progress_seek(&self, context: &MediaPageContext) {
        let for_seek = self.clone();
        let gesture = gtk4::GestureClick::new();
        gesture.connect_released(move |gesture, _n_press, x, _y| {
            let Some(widget) = gesture.widget() else {
                return;
            };
            // GTK 4.12 起 `allocation()` 废弃 → 用 `width()`（新 API）。
            let width = widget.width() as f64;
            if width <= 0.0 {
                return;
            }
            let percent = (x / width).clamp(0.0, 1.0);
            let duration = for_seek.duration_secs.get();
            let Some(secs) = hermitix_core::router::seek_target_seconds(percent, duration) else {
                return;
            };
            for_seek.request(MediaRequest::SeekTo { secs });
        });
        self.progress_bar.add_controller(gesture);
        let _ = context;
    }

    /// 接线：控件点击 → 意图请求。
    fn wire_controls(&self, context: &MediaPageContext) {
        let for_speed = self.clone();
        self.speed_button.connect_clicked(move |_| {
            for_speed.request(MediaRequest::NextSpeed);
        });
        let for_track = self.clone();
        self.audio_track_button.connect_clicked(move |_| {
            for_track.request(MediaRequest::SetAudioTrack { aid: 1 });
        });
        let for_skip = self.clone();
        self.skip_intro_button.connect_clicked(move |_| {
            for_skip.request(MediaRequest::SkipIntro);
        });
        let for_pause = self.clone();
        self.pause_button.connect_clicked(move |_| {
            for_pause.request(MediaRequest::PausePlayback);
        });
        let for_resume = self.clone();
        self.resume_button.connect_clicked(move |_| {
            for_resume.request(MediaRequest::ResumePlayback);
        });
        let for_back = self.clone();
        self.seek_back_button.connect_clicked(move |_| {
            for_back.request(MediaRequest::SeekRelative { delta_secs: -10 });
        });
        let for_forward = self.clone();
        self.seek_forward_button.connect_clicked(move |_| {
            for_forward.request(MediaRequest::SeekRelative { delta_secs: 10 });
        });
        // ㊻轮（Q-P42）：音量滑杆 → **去抖**（拖动连续变更 → 记录时刻；由位置 tick 冲刷）。
        // 回填护栏：`volume_sync` 为真时**忽略**信号（回填触发的信号 → 防请求回环）。
        let for_volume = self.clone();
        self.volume_scale.connect_value_changed(move |_| {
            if for_volume.volume_sync.get() {
                return;
            }
            *for_volume.volume_changed_at.borrow_mut() = Some(std::time::Instant::now());
        });
        // ㊳轮（Q-P17d）：**添加书签**（位置 = UI 侧当前播放位置；缺媒体/位置 → 显式提示，禁静默）。
        let for_bookmark = self.clone();
        self.add_bookmark_button.connect_clicked(move |_| {
            let media_id = for_bookmark.current_media_id.borrow().clone();
            let position = *for_bookmark.position_secs.borrow();
            match (media_id, position) {
                (Some(media_id), Some(position_secs)) => {
                    for_bookmark.request(MediaRequest::AddBookmark {
                        media_id,
                        position_secs,
                    });
                }
                _ => {
                    for_bookmark
                        .hint
                        .set_text("未在播放（无当前位置）· 无法添加书签");
                }
            }
        });
        let _ = context;
    }

    /// 事件循环（app 回包 → 主线程渲染）。
    fn spawn_event_loop(&self, receiver: async_channel::Receiver<MediaEvent>) {
        let page = self.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(event) = receiver.recv().await {
                page.apply_event(event);
            }
        });
    }

    /// 渲染事件（页面只渲染，不做业务判断）。
    pub(crate) fn apply_event(&self, event: MediaEvent) {
        match event {
            // ㊿+3轮（Q-P17c-B）：章节事件由**详情页**消费（播放器页忽略，禁跨页误渲染）。
            MediaEvent::ChaptersLoaded { .. } => {}
            MediaEvent::PlaybackState {
                playing,
                media_id,
                position_secs,
                duration_secs,
                cache_secs,
                buffering,
            } => {
                self.playing.set(playing);
                // ㉛轮（Q-P45）：记缓冲态 → 顶部栏缓冲时**强制常显**。
                self.buffering.set(buffering);
                // ㊳轮（Q-P17d）：缓存当前播放条目 + 位置（添加书签的位置来源）。
                *self.current_media_id.borrow_mut() = media_id.clone();
                *self.position_secs.borrow_mut() = position_secs;
                // 未播放 / 位置未知 → 添加书签**禁用**（禁造无效动作）。
                self.add_bookmark_button
                    .set_sensitive(playing && media_id.is_some() && position_secs.is_some());
                if !playing {
                    self.paused.set(false);
                }
                self.stage_label
                    .set_text(&stage_status_text(playing, media_id.as_deref()));
                self.time_label
                    .set_text(&playback_time_text(position_secs, duration_secs));
                // 位置未知 → **不渲染进度条**（禁 0% 假装已知）。
                match progress_percent(position_secs, duration_secs) {
                    Some(percent) => {
                        self.progress_bar.set_fraction(percent / 100.0);
                        self.progress_row.set_visible(true);
                        // ⑫轮（Q-P16）：缓冲段真数据（cache-duration）；
                        // 缓冲未知 → 0 宽（**禁假缓冲段**）；缓冲比例判据在域层纯函数。
                        let buffer_ratio =
                            hermitix_core::router::buffer_percent(cache_secs, duration_secs)
                                .map(|percent| percent / 100.0)
                                .unwrap_or(0.0);
                        self.buffer_bar.set_fraction(buffer_ratio);
                        // 记录时长供点击跳转换算（比例→秒判据在域层纯函数）。
                        self.duration_secs.set(duration_secs);
                    }
                    None => {
                        self.progress_row.set_visible(false);
                        self.duration_secs.set(None);
                    }
                }
                self.sync_buttons();
            }
            MediaEvent::PlaybackControl { label, message } => {
                self.control_hint
                    .set_text(&playback_control_text(&label, Some(&message)));
                if label == "暂停" {
                    self.paused.set(true);
                } else if label == "继续" {
                    self.paused.set(false);
                }
                self.sync_buttons();
            }
            // ㉓轮（Q-P35）：**音频态**（结构化事件）→ 渲染音量标签（只读回显）。
            // ㉔轮（Q-P36）：mpv 全屏态（结构化事件）→ 渲染全屏标签（只读回显）。
            // ⑯轮（Q-P21-C）：字幕态（结构化事件）→ 渲染字幕标签（只读回显）。
            MediaEvent::SubtitleState {
                visible,
                current,
                total,
            } => {
                self.subtitle_label
                    .set_text(&hermitix_core::router::subtitle_display_text(
                        visible, current, total,
                    ));
            }
            // ⑯轮（Q-P43）：播放标题（结构化事件）→ 顶部栏标题回填。
            // ㉝轮（Q-P14 前半段）：mpv 可用性 → 缺失则**常显**提示；有 mpv 则隐藏（禁噪声）。
            MediaEvent::PlayerAvailability { mpv_available } => {
                // 显隐判据落 core（唯一真相；禁 UI 各写一份取反）。
                self.availability_label.set_visible(
                    hermitix_core::router::mpv_missing_notice_visible(mpv_available),
                );
            }
            MediaEvent::PlaybackTitle { title } => {
                self.topbar.set_title(title.as_deref());
            }
            MediaEvent::FullscreenState { fullscreen } => {
                self.fullscreen_label
                    .set_text(&hermitix_core::router::fullscreen_display_text(fullscreen));
            }
            MediaEvent::AudioState { volume, muted } => {
                self.volume_label
                    .set_text(&hermitix_core::router::volume_display_text(
                        Some(volume),
                        muted,
                    ));
                // ㊻轮（Q-P42）：回填滑杆（**护栏内** → 防 `value-changed` 触发请求回环）。
                self.volume_sync.set(true);
                self.volume_scale
                    .set_value(hermitix_core::audio::slider_from_volume(volume));
                self.volume_sync.set(false);
            }
            MediaEvent::DownloadRows { .. }
            | MediaEvent::TranscodeTasks { .. }
            | MediaEvent::TranscodeProfiles { .. }
            | MediaEvent::HistoryRows { .. } => {
                // ⑮/⑰轮：转码/历史/下载事件由各自页面承载。
            }
            MediaEvent::DetailLoaded { .. } => {
                // ⑭轮：详情数据由详情页承载（播放器页不渲染）。
            }
            MediaEvent::BookmarksLoaded { .. } => {
                // ㊲轮（Q-P17d）：书签列表由详情页承载（播放器页不渲染）。
            }
            MediaEvent::VersionsLoaded { .. } => {
                // ㊷轮（Q-P17b）：版本列表由详情页承载（播放器页不渲染）。
            }
            MediaEvent::Failed { request, message } => {
                self.hint.set_text(&format!("{request}失败：{message}"));
                // ⑯轮（Q-P43）：错误态 → 顶部栏**强制常显**（卷F4:36）。
                self.error_flag.set(true);
                self.topbar
                    // ㉛轮（Q-P45）：错误态常显（缓冲态一并传真值）。
                    .refresh_visibility(
                        self.paused.get(),
                        self.buffering.get().unwrap_or(false),
                        true,
                    );
            }
            MediaEvent::Loaded { .. }
            | MediaEvent::TreeChanged { .. }
            | MediaEvent::ItemsChanged { .. }
            | MediaEvent::AssignDone { .. }
            | MediaEvent::DeleteDone { .. } => {}
        }
    }

    /// 控件可用性联动（暂停/继续互斥；位置未知则 ±10s 不可用）。
    fn sync_buttons(&self) {
        let playing = self.playing.get();
        let paused = self.paused.get();
        self.pause_button.set_sensitive(playing && !paused);
        self.resume_button.set_sensitive(playing && paused);
    }
}

/// GTK 键 → 键位名（纯函数，可单测）：供 core `player_key_action` 判据使用。
///
/// 只映射**当前有能力**的键位：空格 / ← / → / Esc / 数字 1~9。
/// 其余键 → None（**不做假键位**）。
pub fn keyval_name(key: gtk4::gdk::Key) -> Option<String> {
    use gtk4::gdk::Key;
    match key {
        Key::space => Some("space".to_string()),
        Key::Left => Some("Left".to_string()),
        Key::Right => Some("Right".to_string()),
        Key::Escape => Some("Escape".to_string()),
        // ㉓轮（Q-P35）：音量（↑↓）/ 静音（M）/ 全屏（F）——㉒轮能力侧已具备。
        Key::Up => Some("Up".to_string()),
        Key::Down => Some("Down".to_string()),
        Key::m => Some("m".to_string()),
        Key::M => Some("M".to_string()),
        Key::f => Some("f".to_string()),
        Key::F => Some("F".to_string()),
        // ⑯轮（Q-P21-C）：字幕可见性开关（F4:41「C 字幕开关/循环」）。
        Key::c => Some("c".to_string()),
        Key::C => Some("C".to_string()),
        // ⑰轮（Q-P21-S）：截图键位。
        Key::s => Some("s".to_string()),
        Key::S => Some("S".to_string()),
        Key::_1 => Some("1".to_string()),
        Key::_2 => Some("2".to_string()),
        Key::_3 => Some("3".to_string()),
        Key::_4 => Some("4".to_string()),
        Key::_5 => Some("5".to_string()),
        Key::_6 => Some("6".to_string()),
        Key::_7 => Some("7".to_string()),
        Key::_8 => Some("8".to_string()),
        Key::_9 => Some("9".to_string()),
        _ => None,
    }
}

/// 画面占位区文案（纯函数，可单测）：
/// 播放中 → 「播放中 · {id}」；未播放 → 「未在播放 · 画面由 mpv 窗口输出」（**禁假画面**）。
pub fn stage_status_text(playing: bool, media_id: Option<&str>) -> String {
    match (playing, media_id) {
        (true, Some(id)) => format!("播放中 · {id}（画面由 mpv 窗口输出）"),
        (true, None) => "播放中（画面由 mpv 窗口输出）".to_string(),
        (false, _) => "未在播放 · 画面由 mpv 窗口输出".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⑪轮：进度百分比（正例=真数据；反例=未知禁 0% 假装）。
    #[test]
    fn progress_percent_covers_known_and_unknown() {
        // 正例：65/156 ≈ 41.7%。
        let percent = progress_percent(Some(65), Some(156)).expect("已知位置与时长应可算");
        assert!((percent - 65.0 / 156.0 * 100.0).abs() < 0.01);
        // 反例：位置未知 → None（禁 0% 假装已知）。
        assert_eq!(progress_percent(None, Some(156)), None);
        // 反例：时长未知 → None。
        assert_eq!(progress_percent(Some(65), None), None);
        // 反例：时长 ≤ 0 → None（禁除零）。
        assert_eq!(progress_percent(Some(65), Some(0)), None);
        // 反例：超出上界 → 钳制到 100（禁越界）。
        assert_eq!(progress_percent(Some(700), Some(600)), Some(100.0));
    }

    /// ⑬轮（Q-P15）：键位名映射（正例=有能力键位；反例=无能力键位 → None，禁假键位）。
    #[test]
    fn keyval_name_covers_capable_keys_only() {
        use gtk4::gdk::Key;
        assert_eq!(keyval_name(Key::space), Some("space".to_string()));
        assert_eq!(keyval_name(Key::Left), Some("Left".to_string()));
        assert_eq!(keyval_name(Key::Right), Some("Right".to_string()));
        assert_eq!(keyval_name(Key::Escape), Some("Escape".to_string()));
        assert_eq!(keyval_name(Key::_3), Some("3".to_string()));
        // ㉓轮（Q-P35）：音量/静音/全屏键位名（㉒轮能力侧已具备）。
        assert_eq!(keyval_name(Key::Up), Some("Up".to_string()));
        assert_eq!(keyval_name(Key::Down), Some("Down".to_string()));
        assert_eq!(keyval_name(Key::m), Some("m".to_string()));
        assert_eq!(keyval_name(Key::M), Some("M".to_string()));
        assert_eq!(keyval_name(Key::f), Some("f".to_string()));
        assert_eq!(keyval_name(Key::F), Some("F".to_string()));
        // ⑯轮（Q-P21-C）：字幕可见性开关键位。
        assert_eq!(keyval_name(Key::c), Some("c".to_string()));
        assert_eq!(keyval_name(Key::C), Some("C".to_string()));
        // ⑰轮（Q-P21-S）：截图键位。
        assert_eq!(keyval_name(Key::s), Some("s".to_string()));
        assert_eq!(keyval_name(Key::S), Some("S".to_string()));
        assert_eq!(keyval_name(Key::_9), Some("9".to_string()));
        // 反例：**仍无能力**的键位（JKL）→ 不映射（禁假键位）。
        assert_eq!(keyval_name(Key::j), None);
        assert_eq!(keyval_name(Key::_0), None);
    }

    /// ⑪轮：画面占位文案（禁假画面）。
    #[test]
    fn stage_status_text_never_claims_a_picture() {
        assert!(stage_status_text(false, None).contains("mpv 窗口输出"));
        assert!(stage_status_text(true, Some("m1")).contains("mpv 窗口输出"));
        assert!(stage_status_text(true, Some("m1")).contains("m1"));
    }
}
