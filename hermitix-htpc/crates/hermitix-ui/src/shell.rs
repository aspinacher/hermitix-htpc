//! UiShell：窗口层级宿主（05-前端实现详设 §9.1，布局改版）。
//!
//! 层级契约：`ApplicationWindow → UiShell(HeaderBar/NavRail/Content/StatusBar)
//! → DomainHost → 域页面树`；浮层（Toast/PIN/锁定遮罩）归壳级 Overlay，本骨架
//! 预留 overlay 挂点。DomainHost 不随域销毁——销毁的只是其中挂载的域页面树，
//! 这是「切域不白屏」的结构保证（05 §1 域宿主行）。
//!
//! 布局改版要点（用户反馈驱动）：
//! - HeaderBar 只设一次（窗口 titlebar），内部分三段：左=目录收起，中=全局搜索，
//!   右=连接状态/设置；避免旧版「只有标题文字」的信息浪费。
//! - NavRail 可收起；导航与总览快捷入口共用窗口级 `win.navigate` action，
//!   单一收口保证 active 态与页面切换一致。
//! - Content 用 ScrolledWindow 承载 Stack：小窗口/窄宽下内容可滚，不被压扁。
//! - NavRail 与 Content 以水平 Paned 承载（批次 L-1）：分隔条即拖拽手柄，
//!   拖动区间由子级最小尺寸收敛（侧栏下限 176 / 内容最小 480），窗口缩放由
//!   内容区吸收（resize-start-child=false）；目录键收起/展开带回位。

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{ApplicationWindow, Button, Label, Orientation, Stack, StackTransitionType};

use crate::learn::{LearnPage, LearnPageContext};
use crate::log_panel::{LogLevel, LogPanel};
use crate::login::{header_session_text, LoggedInUser, LoginContext, LoginPage};
use crate::media::{MediaPage, MediaPageContext};
use crate::music::{MusicPage, MusicPageContext};
use crate::pages::{LOGIN_ID, SETTINGS_ID};
use crate::parental::ParentalSettingsContext;
use crate::preferences::SettingsPage;
use crate::reader::{ReaderPage, ReaderPageContext};
use crate::server_settings::ServerSettingsContext;
use crate::theme::{Appearance, ThemeController};
use crate::vision::{VisionPage, VisionPageContext};

/// 域宿主（§1：域 HeaderBar 槽 + NavStack 槽 + 域状态浮层槽；壳持有不销毁）。
///
/// 占位阶段仅挂 content_slot；域 HeaderBar 槽与浮层槽随域接线批次启用，
/// 结构先行以保住「切域不白屏」的层级契约。
pub struct DomainHost {
    root: gtk4::Box,
    /// NavStack 槽：域页面树挂载点（工厂产物插此槽；占位阶段即页面根）。
    pub content_slot: gtk4::Box,
}

impl DomainHost {
    pub fn new() -> Self {
        let root = gtk4::Box::new(Orientation::Vertical, 0);
        let content_slot = gtk4::Box::new(Orientation::Vertical, 0);
        root.append(&content_slot);
        Self { root, content_slot }
    }

    pub fn root(&self) -> &gtk4::Box {
        &self.root
    }
}

impl Default for DomainHost {
    fn default() -> Self {
        Self::new()
    }
}

/// 单一导航收口：切页 + active 态联动（导航按钮与快捷入口共用）。
fn select_view(stack: &Stack, buttons: &[(String, Button)], id: &str) {
    stack.set_visible_child_name(id);
    for (other_id, other_btn) in buttons {
        if other_id == id {
            other_btn.add_css_class("active");
        } else {
            other_btn.remove_css_class("active");
        }
    }
}

/// 页面接线上下文束（RT-3 起）：登录/媒体/阅读三页注入上下文 + 壳层级注入回调
/// 聚合——防壳层 build 参数超臂展（clippy::too_many_arguments；本仓纪律为
/// 重构成束，非 allow 豁免）。UI 仍零持有配置存储与执行器。
pub struct PageContexts {
    /// 登录页上下文（会话桥）。
    pub login: LoginContext,
    /// 视频域页上下文（None=渠道未启用媒体接线）。
    pub media: Option<MediaPageContext>,
    /// 阅读器上下文（None=渠道未启用阅读接线，RT-4 翻转）。
    pub reader: Option<ReaderPageContext>,
    /// 学习页上下文（None=渠道未启用学习接线，RT-11 起：learn+lobby 双渠道
    /// 注入 LearnBridge 生产执行器；单渠道回落，页内给显式未启用反馈）。
    pub learn: Option<LearnPageContext>,
    /// 图片域页上下文（2026-12-05 首批；None=渠道未启用图片接线，图片位回落占位骨架）。
    pub vision: Option<VisionPageContext>,
    /// 音乐域页上下文（2026-12-05 首批；None=渠道未启用音乐接线，音乐位回落占位骨架）。
    pub music: Option<MusicPageContext>,
    /// 存储与媒体源区上下文（2026-12-04：服务端声明存储后端只读状态）。
    pub storage: crate::storage_status::StorageStatusContext,
    /// Q1 余项：域切换落盘回调（app 组装层持 ConfigStore；UI 零持有配置存储）。
    /// None 不适用——壳层导航恒调用点，失败入日志面板（禁假报成功）。
    pub on_save_domain: SaveDomainFn,
    /// ⑩轮：域内路由落盘回调（app 组装层 → `save_last_route`；与域落盘**两个事实**）。
    pub on_save_route: SaveRouteFn,
    /// 窗口初始尺寸（㊿+18轮 · 清单⑭「窗口 bounds 持久化」恢复侧）：
    /// Some=(width,height) → 壳层按此设窗口默认尺寸；None → 用默认 1280×800。
    /// **只读**（app 组装层从 ConfigStore 读出注入；UI 零持有配置存储）。
    pub window_size: Option<(i32, i32)>,
    /// 窗口尺寸**保存回调**（㊿+20轮 · 清单⑭「窗口 bounds 持久化」写回侧）：
    /// 壳层在窗口关闭时以**当前实际尺寸**（gdk Surface 宽高）调用 → app 组装层落盘。
    /// UI 零持有配置存储（只递尺寸，不碰存储）。
    pub on_save_window_size: SaveWindowSizeFn,
}

/// 域切换落盘回调签名（app 组装层注入；Err=人读失败原因，入日志面板）。
pub type SaveDomainFn = Rc<dyn Fn(&str) -> Result<(), String>>;

/// 域内路由落盘回调签名（⑩轮 · app 组装层注入 → `save_last_route`；
/// Err=人读失败原因，入日志面板，**不打断导航**）。
pub type SaveRouteFn = Rc<dyn Fn(&str) -> Result<(), String>>;

/// 窗口尺寸保存回调签名（㊿+20轮 · app 组装层注入 → `save_window_size`；
/// Err=人读失败原因，入日志面板，**不打断关闭流程**）。
pub type SaveWindowSizeFn = Rc<dyn Fn(i32, i32) -> Result<(), String>>;

/// 壳层：HeaderBar + NavRail(可收起,Paned 拖拽调宽) + Content(滚动 Stack) + StatusBar(折叠日志)。
pub struct UiShell {
    pub window: ApplicationWindow,
    pub stack: Stack,
    pub(crate) theme: ThemeController,
    /// 设置页（B-2b 弹窗页内化：模态窗 → 内容栈页；壳层即时构建，冒烟经此回归）。
    pub(crate) settings: Option<SettingsPage>,
    pub(crate) status_label: Label,
    /// 状态栏日志面板（任务 A：折叠/展开 + Paned 拖拽调高；冒烟断言经此暴露）。
    pub log: Rc<LogPanel>,
    /// 登录页（任务 B-2 登录页 + B-2b 去模态：壳层即时构建入栈）。
    pub(crate) login: Option<LoginPage>,
    /// 视频域页（批次 C-1：分类管理 UI 闭环；None=渠道未启用媒体接线，
    /// 视频位回落占位骨架；Some 时冒烟钩子经此驱动页内状态机）。
    pub(crate) media: Option<MediaPage>,
    /// 书籍阅读器页（批次 RT-3：沉浸全屏阅读面；None=渠道未启用阅读接线，
    /// 书籍页「打开阅读器」给显式未启用反馈；RT-4 起 app 注入执行器后翻转）。
    pub(crate) reader: Option<ReaderPage>,
    /// 学习域页（批次 RT-10：学习页 UI 闭环，纯 UI 零 app 桥）：壳层即时构建入栈，
    /// 冒烟钩子经此驱动页内状态机；on_request 恒 None=桥未接线（RT-11 接线后 app
    /// 注入执行器），页内动作给显式未启用反馈，禁假功能。
    pub(crate) learn: Option<LearnPage>,
    /// 图片域页（同 learn 恒构建；None=渠道未启用，页内给显式未启用反馈）。
    pub(crate) vision: Option<VisionPage>,
    /// 音乐域页（同 learn 恒构建；None=渠道未启用，页内给显式未启用反馈）。
    pub(crate) music: Option<MusicPage>,
    /// 阅读器沉浸窗（独立全屏 ApplicationWindow，非 stack 页）：壳层 build 时
    /// 构造并 hidden；X/Escape/工具栏「退出」统一走 close_request → on_exit
    /// 隐藏防销毁，阅读态保活可再 present（win.reader action）。
    pub(crate) reader_window: Option<ApplicationWindow>,
    /// HeaderBar 会话状态标签（未登录/已登录；服务端连接口径）。
    pub(crate) session_label: Label,
    /// HeaderBar 登录/登出入口按钮。
    pub(crate) login_button: Button,
    /// P-RT-20：阅读器运行期字号档同步通道（壳层先于阅读器页构建而置 None，
    /// 页构建后登记；设置页外观变更回调经此触达 `ReaderPage::set_font_scale`，
    /// 收口「构期快照永久失效」缺口）。冒烟钩子经此取证登记态。
    pub(crate) reader_scale_sync: crate::reader::FontScaleSyncCell,
    nav_buttons: Vec<(&'static str, Button)>,
    /// 域路由注册表（⑩轮 · 05 §1.2「域自注册」）：域 id → 该域路由声明切片。
    /// **单一装配点** = `pages::domain_route_decls()`；域 unload = 移除该域条目
    /// （§1.2「域 unload 后该域全部路由不可达」）。
    pub(crate) domain_routes: Vec<(&'static str, &'static [hermitix_core::router::RouteDecl])>,
    /// 每域独立页栈（⑩轮 · 05 §1.3「NavStack 每域独立页栈」）：域 id → 该域的域内栈。
    /// 域级 `stack` 的每一项 = 一个域的 `DomainHost`（其内含该域的域内栈）。
    pub(crate) domain_stacks: Vec<(&'static str, Stack)>,
    /// 当前可见的域内路由 id（None=当前在域首页/系统页；冒烟取证用）。
    pub(crate) current_route: std::cell::RefCell<Option<String>>,
}

impl UiShell {
    /// 构建壳层并装配全部占位域页面；外观保存由 app 注入，UI 不持有配置文件。
    /// 壳层装配（参数成束传入：域页上下文走 `PageContexts`）。
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        app: &gtk4::Application,
        theme: ThemeController,
        startup_status: Option<String>,
        on_save: Rc<dyn Fn(Appearance) -> Result<(), String>>,
        server: ServerSettingsContext,
        parental: ParentalSettingsContext,
        // ㊴轮（Q-P50a）：「关于」区上下文（app 版本 + 渠道；由 app 注入）。
        about: crate::about::AboutContext,
        // ㊱轮（Q-P51）：意见反馈区块上下文（app 注入执行器）。
        feedback: crate::feedback_settings::FeedbackSettingsContext,
        // ㊾轮（Q-P50c）：**日志导出执行器**（app 注入写文件能力；入参=日志行，返回=落盘路径）。
        on_export_logs: Rc<crate::log_panel::LogExportFn>,
        // ㊺轮（Q-P50d）：诊断报告区上下文（app 注入导出执行器）。
        diagnostic: crate::diagnostic::DiagnosticContext,
        pages: PageContexts,
    ) -> UiShell {
        let PageContexts {
            login,
            media,
            reader,
            learn,
            vision,
            music,
            storage: storage_context,
            window_size,
            on_save_window_size,
            on_save_domain,
            on_save_route,
        } = pages;
        let window = ApplicationWindow::builder()
            .application(app)
            .title("Hermitix")
            .default_width(window_size.map(|value| value.0).unwrap_or(1280))
            .default_height(window_size.map(|value| value.1).unwrap_or(800))
            .build();
        // 最小可用尺寸：低于此宽高时内容滚动，不压缩导航与页头。
        window.set_size_request(900, 600);

        let status_label = Label::new(Some(startup_status.as_deref().unwrap_or("就绪")));

        // —— 日志面板（任务 A）：默认折叠，壳层装配时注入宿主 Paned ——
        let log = Rc::new(LogPanel::new());
        // ㊾轮（Q-P50c）：注入**日志导出执行器**（app 侧写文件；面板「导出日志」按钮据此启用）。
        log.set_export_handler(on_export_logs);

        let (rail, nav_buttons, stack, body) = assemblers::build_nav_rail_and_content();
        // —— 登录/设置页（B-2b 弹窗页内化）：壳层即时构建入栈，不再有模态窗 ——
        // 会话状态收敛目标（header 标签/按钮 + 状态栏 + 日志同一口径）。
        // 服务端地址与会话用户为页间共享可变状态（B-3 登录页服务端发现区
        // 选定即改址；apply_session 与 on_server_changed 双写收口于本 cell），
        // header 文案一律走 `login::header_session_text` 单一事实源。
        let session_label = Label::new(None);
        let login_button = Button::new();
        let current_server: Rc<RefCell<Option<String>>> =
            Rc::new(RefCell::new(login.server_url.clone()));
        let session_user: Rc<RefCell<Option<LoggedInUser>>> = Rc::new(RefCell::new(None));
        // 存储状态区句柄槽（壳层装配序：会话闭包先于设置页构建 → 槽登记后置，
        // 登录成功时若已登记即触发探测；未登记=设置页未构建完成，静默跳过）。
        let storage_slot: Rc<RefCell<Option<crate::storage_status::StorageStatusSection>>> =
            Rc::new(RefCell::new(None));
        // —— BuilderCtx 第 2 步：骨架 shell 提前构造（域页字段 None 占位，域页构建后回填）——
        // 装配上下文唯一持有点=UiShell 字段：此后全部闭包捕获 shell.xxx 克隆，禁再捕获局部变量。
        #[allow(unused_mut)]
        let mut shell = UiShell {
            window: window.clone(),
            stack: stack.clone(),
            theme: theme.clone(),
            settings: None,
            status_label: status_label.clone(),
            log: log.clone(),
            login: None,
            media: None,
            reader: None,
            reader_window: None,
            learn: None,
            vision: None,
            music: None,
            session_label: session_label.clone(),
            login_button: login_button.clone(),
            reader_scale_sync: crate::reader::FontScaleSyncCell::default(),
            nav_buttons,
            domain_routes: Vec::new(),
            domain_stacks: Vec::new(),
            current_route: RefCell::new(None),
        };

        let apply_session = {
            let session_label = session_label.clone();
            let login_button = login_button.clone();
            let status_label = shell.status_label.clone();
            let log = shell.log.clone();
            let current_server = current_server.clone();
            let session_user = session_user.clone();
            // 2026-12-04：登录成功即探测一次服务端存储状态（设置页「存储与媒体源」区
            // 与只读展示同源；执行器同步探测由 app 注入，此处只触发登记态句柄）。
            let storage_slot = storage_slot.clone();
            move |user: Option<LoggedInUser>| match user {
                Some(user) => {
                    *session_user.borrow_mut() = Some(user.clone());
                    session_label.set_text(&header_session_text(
                        current_server.borrow().as_deref(),
                        Some(&user),
                    ));
                    login_button.set_label("登出");
                    status_label.set_text(&format!("已登录：{}（{}）", user.username, user.role));
                    log.append(
                        LogLevel::Info,
                        &format!("登录成功：{}（{}）", user.username, user.role),
                    );
                    if let Some(storage) = storage_slot.borrow().as_ref() {
                        storage.run_probe();
                    }
                }
                None => {
                    *session_user.borrow_mut() = None;
                    session_label.set_text(&header_session_text(
                        current_server.borrow().as_deref(),
                        None,
                    ));
                    login_button.set_label("登录");
                    status_label.set_text("未登录");
                    log.append(LogLevel::Info, "会话已清除：未登录");
                }
            }
        };
        // 服务端地址变更（B-3 登录页下拉/手动选定落盘后通知）：header 标签
        // 重算 + 状态栏/日志留痕（与设置页保存同一反馈口径，禁双轨文案）。
        let on_server_changed = {
            let session_label = session_label.clone();
            let status_label = shell.status_label.clone();
            let log = shell.log.clone();
            let current_server = current_server.clone();
            let session_user = session_user.clone();
            Rc::new(move |server_url: Option<String>| {
                *current_server.borrow_mut() = server_url.clone();
                session_label.set_text(&header_session_text(
                    current_server.borrow().as_deref(),
                    session_user.borrow().as_ref(),
                ));
                let target = server_url.as_deref().unwrap_or("（清除）").to_string();
                status_label.set_text(&format!("服务端地址已保存：{target}"));
                log.append(
                    LogLevel::Info,
                    &format!("服务端地址已保存（登录页选定）：{target}"),
                );
            })
        };
        let login_page = LoginPage::build(&login, apply_session, Some(on_server_changed));

        // 服务端保存/探测 wrapper（任务 B-1）：持久化回调由 app 注入，此处只补
        // 状态栏与日志回写，与外观保存同一反馈口径。
        // 服务端保存/探测 wrapper（装配器拆分）：持久化回调由 app 注入，反馈走 shell 句柄。
        let server_context = assemblers::build_server_wrappers(&server, &shell);
        // P-RT-20：阅读器运行期字号同步通道（设置页构建在先、阅读器页在后，
        // 故先置空槽、页构建后登记）。
        let reader_scale_sync: crate::reader::FontScaleSyncCell = Rc::new(RefCell::new(None));
        let settings_page = SettingsPage::build(
            &theme,
            {
                let status = shell.status_label.clone();
                let save_log = shell.log.clone();
                let reader_scale_sync = reader_scale_sync.clone();
                move |appearance: Appearance| {
                    let summary = format!(
                        "{} · 字号 {}",
                        appearance.theme.label(),
                        appearance.font_scale.label()
                    );
                    match on_save(appearance) {
                        Ok(()) => {
                            save_log.append(LogLevel::Info, &format!("外观已保存：{summary}"));
                            status.set_text(&format!("外观已保存：{summary}"));
                        }
                        Err(error) => {
                            save_log.append(LogLevel::Warn, &format!("外观保存失败：{error}"));
                            status.set_text(&format!(
                                "外观仅本次生效（{summary}），保存失败：{error}"
                            ));
                        }
                    }
                    // P-RT-20：外观字号档运行期推达阅读器页（保存成败均同步——
                    // 主题已由 ThemeController 即时应用，阅读页字体度量不得滞留旧档）。
                    if let Some(sync) = reader_scale_sync.borrow().as_ref() {
                        sync(appearance.font_scale.value());
                    }
                }
            },
            &server_context,
            &parental,
            &feedback,
            // ㊴轮（Q-P50a）：「关于」区上下文（版本 + 渠道）。
            &about,
            // ㊺轮（Q-P50d）：诊断报告区上下文（导出执行器）。
            &diagnostic,
            &storage_context,
        );

        // 登录成功 → 服务端存储状态自动探测（设置页区与登录态同源触发）。
        storage_slot
            .borrow_mut()
            .replace(settings_page.storage.clone());

        // 批次 C-1：视频域页（分类管理 UI 闭环）——壳层即时构建入栈，冒烟经此回归。
        let media_page = media.as_ref().map(MediaPage::build);
        // ㊿+11轮（Q-P53 日志覆盖面）：媒体域关键事件 → 壳层日志面板。
        // async_channel 的 Receiver **可 clone（广播语义）** → 壳层另订阅一份，页面照旧消费自己的那份；
        // 零 app 改动、零 MediaPageContext 改动。net 层 tracing 日志仍**不进**面板（两套体系分离，登记在册）。
        if let Some(media_context) = media.as_ref() {
            let media_events = media_context.events_receiver.clone();
            let media_log = shell.log.clone();
            gtk4::glib::spawn_future_local(async move {
                while let Ok(event) = media_events.recv().await {
                    if let Some((level, text)) =
                        crate::media::log_line::media_event_log_line(&event)
                    {
                        media_log.append(level, &text);
                    }
                }
            });
        }
        // ⑪轮：播放器页（`media.player`）——media 域的**域内路由页**（原型 P8）。
        // 与媒体库页**共用** MediaPageContext 的请求通道（同一请求/事件族，禁另立一套）。
        let player_page = media.as_ref().map(crate::media::PlayerPage::build);
        // ⑭轮：媒体详情页（`media.detail`，原型 P7 元数据部分）。
        let detail_page = media.as_ref().map(crate::media::DetailPage::build);
        // ⑮轮：转码任务页（`media.transcode`，原型 P13）与观看历史页（`media.history`，原型 P14）。
        let transcode_page = media.as_ref().map(crate::media::TranscodePage::build);
        let history_page = media.as_ref().map(crate::media::HistoryPage::build);
        // ⑰轮：下载队列页（`media.downloads`，原型 P15；队列**全域唯一**）。
        let downloads_page = media.as_ref().map(crate::media::DownloadsPage::build);
        let vision_page = vision.as_ref().map(VisionPage::build);
        let music_page = music.as_ref().map(MusicPage::build);

        // 批次 RT-3：阅读器页 + 沉浸全屏窗（独立 ApplicationWindow，非 stack 页）。
        // None=渠道未启用阅读接线（main.rs RT-4 前恒 None）：书籍页入口给显式
        // 未启用反馈，本壳层不构造阅读器窗。
        let reader_page = reader.as_ref().map(|context| {
            // 沉浸窗先建：退出闭包须持有它（X/Escape/工具栏「退出」共用收口）。
            let reader_window = ApplicationWindow::builder()
                .application(app)
                .title("阅读 · Hermitix")
                .default_width(1280)
                .default_height(800)
                .build();
            reader_window.set_fullscreened(true);
            // 退出收口：app on_exit（RT-4 起停 TTS 等）+ 隐藏窗（防销毁，阅读态
            // 保活可再 present）+ 日志；reader.rs 工具栏「退出」经注入的
            // composed on_exit 到达，无需另接线。
            let app_exit = context.on_exit.clone();
            let hide_window = reader_window.clone();
            let exit_log = shell.log.clone();
            let composed_exit = Rc::new(move || {
                app_exit();
                // hide() 自 4.10 废弃：WidgetExt::set_visible(false) 同义。
                hide_window.set_visible(false);
                exit_log.append(LogLevel::Info, "退出阅读器（沉浸窗已收起）");
            }) as Rc<dyn Fn()>;
            let page_context = ReaderPageContext {
                font_scale: context.font_scale,
                user_id: context.user_id.clone(),
                on_exit: composed_exit.clone(),
                on_request: context.on_request.clone(),
            };
            let reader_root = ReaderPage::build(&page_context);
            reader_window.set_child(Some(&reader_root.page));
            // 批次 RT-6：媒体键钩子（音量键翻页 + 媒体键 TTS 段导航）——仅阅读器
            // 沉浸窗可见期安装全局 LL 钩（connect_map/unmap 生命周期；非 Windows
            // 空实现）。分发回合主循环后进 handle_media_key，与方向键同路。
            crate::media_key::attach(&reader_root, &reader_window);
            // X 键 → 退出收口（返回 Stop 防销毁；窗与阅读态保活）。
            let close_exit = composed_exit.clone();
            reader_window.connect_close_request(move |_| {
                close_exit();
                gtk4::glib::Propagation::Stop
            });
            // Escape → 退出收口（窗级捕获相位先于页内；其余键 Proceed 交页内
            // 控制器——reader.rs 键盘面明确不处理 Escape）。
            let escape_key = gtk4::EventControllerKey::new();
            escape_key.set_propagation_phase(gtk4::PropagationPhase::Capture);
            let escape_exit = composed_exit;
            escape_key.connect_key_pressed(move |_, key_value, _, _| {
                if key_value == gtk4::gdk::Key::Escape {
                    escape_exit();
                    gtk4::glib::Propagation::Stop
                } else {
                    gtk4::glib::Propagation::Proceed
                }
            });
            reader_window.add_controller(escape_key);
            (reader_root, reader_window)
        });

        // P-RT-20：阅读器页构建后登记运行期同步通道（set_font_scale 收口构期
        // 快照缺口：外观设置在阅读器构造后变更时字号档仍可推达）。
        if let Some((page, _)) = reader_page.as_ref() {
            let page = page.clone();
            *reader_scale_sync.borrow_mut() =
                Some(Rc::new(move |scale: f32| page.set_font_scale(scale)));
        }

        // 批次 RT-11：学习域页（RT-10 UI 闭环 + 本批 app 桥接线）——壳层即时
        // 构建入栈；上下文缺省回落 None=未接线（页内动作给显式未启用反馈）。
        let learn_wired = learn
            .as_ref()
            .map(|context| context.on_request.is_some())
            .unwrap_or(false);
        let learn_context =
            learn.unwrap_or_else(|| crate::learn::LearnPageContext { on_request: None });
        let learn_page = LearnPage::build(&learn_context);

        // —— BuilderCtx 第 3 步：域页字段回填（骨架 shell 构造时 None 占位，域页构建后统一回填）——
        shell.login = Some(login_page);
        shell.settings = Some(settings_page);
        shell.media = media_page.clone();
        shell.reader = reader_page.as_ref().map(|(page, _)| page.clone());
        shell.reader_window = reader_page.as_ref().map(|(_, window)| window.clone());
        shell.learn = Some(learn_page.clone());
        shell.vision = vision_page.clone();
        shell.music = music_page.clone();

        // 阅读器 present 收口（RT-3）：书籍页入口闭包（None=未接线，入口显式未启用）。
        let open_reader: Option<Rc<dyn Fn()>> = reader_page.as_ref().map(|(_, _window)| {
            let present_window = shell.window.clone();
            let present_log = shell.log.clone();
            Rc::new(move || {
                present_window.present();
                present_log.append(LogLevel::Info, "打开阅读器（沉浸窗已呈现）");
            }) as Rc<dyn Fn()>
        });
        // 装配日志（壳层「界面就绪」同族）：阅读器接线态显式落日志，禁静默。
        if shell.reader.is_some() {
            shell.log.append(
                LogLevel::Info,
                "阅读器已接线：沉浸窗就绪（开书管线随 RT-4）",
            );
        }
        // 装配日志：学习页恒入栈（与设置页同定位）；接线态显式落日志，禁静默。
        shell.log.append(
            LogLevel::Info,
            if learn_wired {
                "学习页已装配：卡组/卡片两级呈现就绪（桥已接线：刷新/选卡组走 LearnBridge 生产执行器）"
            } else {
                "学习页已装配：卡组/卡片两级呈现就绪（桥未接线：动作给显式未启用反馈）"
            },
        );

        // ⑩轮（补篇九）：每域独立页栈（05 §1.3「NavStack 每域独立页栈」）。
        // 域级 stack 的每一项 = 一个域的 DomainHost（其内含该域的域内栈）；
        // 域内路由页挂进该域的域内栈；域首页 = 该域默认路由页。
        // 域路由注册表 = pages::domain_route_decls()（**单一装配点**，禁各页自报）。
        shell.domain_routes = crate::pages::domain_route_decls();
        for (id, label, page) in crate::pages::domain_pages(
            media_page.as_ref(),
            open_reader,
            &learn_page,
            vision_page.as_ref(),
            music_page.as_ref(),
        ) {
            let host = DomainHost::new();
            // 域内栈：承载该域的域内路由页（域首页 = 该域默认路由页 → 现有域页本身）。
            let domain_stack = Stack::new();
            domain_stack.set_transition_type(StackTransitionType::Crossfade);
            domain_stack.set_vexpand(true);
            domain_stack.set_hexpand(true);
            domain_stack.add_titled(&page, Some(id), label);
            // ⑪轮：media 域追加域内路由页 `media.player`（原型 P8 播放器页）。
            // 域内页 id = **路由 id**（`media.player`），与注册表一致（导航二分按此匹配）。
            if id == crate::pages::VIDEO_ID {
                if let Some(player) = player_page.as_ref() {
                    domain_stack.add_titled(&player.page, Some("media.player"), "播放器");
                }
                // ⑭轮：详情页（域内路由 id = `media.detail`，与注册表一致）。
                if let Some(detail) = detail_page.as_ref() {
                    domain_stack.add_titled(&detail.page, Some("media.detail"), "媒体详情");
                }
                // ⑮轮：转码任务页 + 观看历史页（域内路由 id 与注册表一致）。
                if let Some(transcode) = transcode_page.as_ref() {
                    domain_stack.add_titled(&transcode.page, Some("media.transcode"), "转码任务");
                }
                if let Some(history) = history_page.as_ref() {
                    domain_stack.add_titled(&history.page, Some("media.history"), "观看历史");
                }
                // ⑰轮：下载队列页（域内路由 id = `media.downloads`，与注册表一致）。
                if let Some(downloads) = downloads_page.as_ref() {
                    domain_stack.add_titled(&downloads.page, Some("media.downloads"), "离线下载");
                }
            }
            host.content_slot.append(&domain_stack);
            shell.domain_stacks.push((id, domain_stack));
            shell.stack.add_titled(host.root(), Some(id), label);
        }
        // 登录/设置页入栈（与域页同构，经 win.navigate 切页；侧栏「系统」组同源）。
        shell.stack.add_titled(
            &shell.login.as_ref().expect("login 页恒构建").page,
            Some(LOGIN_ID),
            "登录",
        );
        shell.stack.add_titled(
            &shell.settings.as_ref().expect("settings 页恒构建").page,
            Some(SETTINGS_ID),
            "设置",
        );

        let navigate = assemblers::build_navigate_action(
            &shell,
            on_save_domain.clone(),
            on_save_route.clone(),
        );
        shell.window.add_action(&navigate);
        // ⑪轮：回填**导航触发槽**（media context 由 app 组装层构造，壳层无法改其字段
        // → 用共享槽回填）。媒体库页点「播放」成功后经此切到 `media.player`。
        // 导航仍走 `win.navigate` 单一收口（禁第二条导航路径）。
        if let Some(media_context) = media.as_ref() {
            let window_for_nav = shell.window.clone();
            let slot = media_context.navigate_slot.clone();
            *slot.borrow_mut() = Some(Rc::new(move |target: &str| {
                gtk4::gio::prelude::ActionGroupExt::activate_action(
                    &window_for_nav,
                    "navigate",
                    Some(&target.to_variant()),
                );
            }));
        }
        // —— HeaderBar（装配器拆分，BuilderCtx 后闭包从 shell 参数捕获）——
        let header = assemblers::build_headerbar(
            &shell,
            rail.clone(),
            body.clone(),
            shell.nav_buttons.clone(),
            &server,
        );
        shell.window.set_titlebar(Some(&header));

        // ㊿+20轮（清单⑭「窗口 bounds 持久化」写回侧）：窗口关闭时以**当前实际尺寸**落盘。
        // 尺寸来源 = `gdk::Surface` 的 width/height（gtk4 re-export gdk → 零新增依赖）；
        // **default_width/height 是默认尺寸不是当前尺寸**，不可用于本处。
        {
            let window_for_save = shell.window.clone();
            let save_size_for_close = on_save_window_size.clone();
            let log_for_size = shell.log.clone();
            shell.window.connect_close_request(move |_| {
                // `surface()` 返回 Option（窗口尚未 realized 时为 None）-> 跳过落盘，不猜尺寸。
                if let Some(surface) = window_for_save.surface() {
                    let width = surface.width();
                    let height = surface.height();
                    if let Err(error) = save_size_for_close(width, height) {
                        log_for_size.append(
                            crate::log_panel::LogLevel::Warn,
                            &format!("窗口尺寸落盘失败（{width}x{height}）：{error}"),
                        );
                    }
                }
                gtk4::glib::Propagation::Proceed
            });
        }

        // —— 日志折叠 action（装配器）——
        let log_action = assemblers::build_log_action(&shell);
        shell.window.add_action(&log_action);

        // —— 尾部面板（装配器，返回 root）——
        let root = assemblers::build_tail_panels(&shell, body.clone(), music_page.clone());
        shell.window.set_child(Some(&root));

        shell.window.set_child(Some(&root));
        // 关闭按钮收口（2026-12-04 真机复现修复）：旧态无 close_request 接线，
        // 窗口销毁后主循环未及时收敛 → 进程存活但无窗口的僵滞态（两次复现）。
        // 显式 quit：run() 返回 → main 退出，行为与「工具栏退出」一致（退出=终止）。
        let app_for_quit = app.clone();
        shell.window.connect_close_request(move |_| {
            app_for_quit.quit();
            gtk4::glib::Propagation::Proceed
        });
        shell
            .log
            .append(LogLevel::Info, "界面就绪：状态栏与日志面板已启用");
        shell.show_home();
        shell
    }
    /// 状态栏文案（跨页反馈统一出口；Toast 浮层随 COM-05 批次接入）。
    pub fn set_status(&self, text: &str) {
        self.status_label.set_text(text);
    }

    /// 当前栈页 id（冒烟取证启动落位用；None=无可见页）。
    ///
    /// ⑩轮：若当前在**域内路由页**，返回**域内路由 id**（如 `media.player`）——
    /// 取证粒度与「当前页」语义一致（域内页也是当前页）；否则返回域级 id。
    pub fn current_page_id(&self) -> Option<String> {
        if let Some(route) = self.current_route.borrow().clone() {
            return Some(route);
        }
        self.stack.visible_child_name().map(|name| name.to_string())
    }

    /// 启动落位（Q1 余项 + ⑪轮域内路由恢复）：
    ///
    /// **两个粒度依次恢复**（§1.3「页栈只持久化 `last_route`，回域时重建栈并落到该路由」）：
    /// 1. `preferred`（域记录 `[shell] last_active_domain`）→ 域级落位；
    /// 2. `route`（域内路由记录 `[shell] last_route`）→ 该域的**域内栈**落页；
    ///    命中该域路由表才落，否则落该域**默认页**（`resolve_start_route` 判据）。
    ///
    /// 登录/设置系统页不在恢复集（见 pages::resolve_start_domain）。
    pub fn show_start_page(&self, preferred: Option<&str>, route: Option<&str>) {
        let id = crate::pages::resolve_start_domain(preferred);
        let buttons: Vec<(String, Button)> = self
            .nav_buttons
            .iter()
            .map(|(id, btn)| (id.to_string(), btn.clone()))
            .collect();
        select_view(&self.stack, &buttons, id);
        // 域内路由恢复：命中该域路由表 → 切域内栈；否则该域保持默认页（禁乱落）。
        for (domain, decls) in &self.domain_routes {
            if *domain != id {
                continue;
            }
            let Some(resolved) = crate::pages::resolve_start_route(decls, route) else {
                return;
            };
            if let Some((_, domain_stack)) = self.domain_stacks.iter().find(|(d, _)| *d == id) {
                domain_stack.set_visible_child_name(resolved);
                *self.current_route.borrow_mut() = Some(resolved.to_string());
            }
        }
    }
    /// 默认落位「总览」。
    pub fn show_home(&self) {
        let buttons: Vec<(String, Button)> = self
            .nav_buttons
            .iter()
            .map(|(id, btn)| (id.to_string(), btn.clone()))
            .collect();
        select_view(&self.stack, &buttons, crate::pages::HOME_ID);
    }
}

mod assemblers;
mod select_view;
