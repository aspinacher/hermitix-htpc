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
use gtk4::{
    gio::SimpleAction, Align, ApplicationWindow, Button, Entry, Label, Orientation, Paned,
    PolicyType, ScrolledWindow, Stack, StackTransitionType,
};

use crate::learn::{LearnPage, LearnPageContext};
use crate::log_panel::{LogLevel, LogPanel};
use crate::login::{header_session_text, LoggedInUser, LoginContext, LoginPage};
use crate::media::{MediaPage, MediaPageContext};
use crate::mini_bar::{MiniBar, MiniBarState};
use crate::music::{MusicPage, MusicPageContext};
use crate::pages::{LOGIN_ID, SETTINGS_ID};
use crate::parental::ParentalSettingsContext;
use crate::preferences::SettingsPage;
use crate::reader::{ReaderPage, ReaderPageContext};
use crate::server_settings::{ProbeServerFn, SaveServerFn, ServerSettingsContext};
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
}

/// 域切换落盘回调签名（app 组装层注入；Err=人读失败原因，入日志面板）。
pub type SaveDomainFn = Rc<dyn Fn(&str) -> Result<(), String>>;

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
}

impl UiShell {
    /// 构建壳层并装配全部占位域页面；外观保存由 app 注入，UI 不持有配置文件。
    pub fn build(
        app: &gtk4::Application,
        theme: ThemeController,
        startup_status: Option<String>,
        on_save: Rc<dyn Fn(Appearance) -> Result<(), String>>,
        server: ServerSettingsContext,
        parental: ParentalSettingsContext,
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
            on_save_domain,
        } = pages;
        let window = ApplicationWindow::builder()
            .application(app)
            .title("Hermitix")
            .default_width(1280)
            .default_height(800)
            .build();
        // 最小可用尺寸：低于此宽高时内容滚动，不压缩导航与页头。
        window.set_size_request(900, 600);

        let status_label = Label::new(Some(startup_status.as_deref().unwrap_or("就绪")));

        // —— 日志面板（任务 A）：默认折叠，壳层装配时注入宿主 Paned ——
        let log = Rc::new(LogPanel::new());

        let (rail, nav_buttons, stack, body) = Self::build_nav_rail_and_content();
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
        let server_context = Self::build_server_wrappers(&server, &shell);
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
            &storage_context,
        );

        // 登录成功 → 服务端存储状态自动探测（设置页区与登录态同源触发）。
        storage_slot
            .borrow_mut()
            .replace(settings_page.storage.clone());

        // 批次 C-1：视频域页（分类管理 UI 闭环）——壳层即时构建入栈，冒烟经此回归。
        let media_page = media.as_ref().map(MediaPage::build);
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

        for (id, label, page) in crate::pages::domain_pages(
            media_page.as_ref(),
            open_reader,
            &learn_page,
            vision_page.as_ref(),
            music_page.as_ref(),
        ) {
            let host = DomainHost::new();
            host.content_slot.append(&page);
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

        let navigate = Self::build_navigate_action(&shell, on_save_domain.clone());
        shell.window.add_action(&navigate);
        // —— HeaderBar（装配器拆分，BuilderCtx 后闭包从 shell 参数捕获）——
        let header = Self::build_headerbar(&shell, rail.clone(), body.clone(), &server);
        shell.window.set_titlebar(Some(&header));

        // —— 日志折叠 action（装配器）——
        let log_action = Self::build_log_action(&shell);
        shell.window.add_action(&log_action);

        // —— 尾部面板（装配器，返回 root）——
        let root = Self::build_tail_panels(&shell, body.clone(), music_page.clone());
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
    fn build_navigate_action(shell: &UiShell, on_save_domain: SaveDomainFn) -> SimpleAction {
        // —— 窗口级导航 action：导航按钮与总览快捷入口共用同一收口 ——
        let navigate = SimpleAction::new("navigate", Some(gtk4::glib::VariantTy::STRING));
        let stack_for_action = shell.stack.clone();
        let buttons_for_action: Vec<(String, Button)> = shell
            .nav_buttons
            .iter()
            .map(|(id, btn)| (id.to_string(), btn.clone()))
            .collect();
        // 导航日志与状态回写：id→页面显示名按注册表对账（pages::PAGES 单一事实源）。
        let page_labels: Vec<(String, String)> = crate::pages::PAGES
            .iter()
            .map(|(id, label)| (id.to_string(), label.to_string()))
            .collect();
        let log_for_nav = shell.log.clone();
        let status_for_nav = shell.status_label.clone();
        let save_domain_for_nav = on_save_domain.clone();
        navigate.connect_activate(move |_, param| {
            let id = param.and_then(|p| p.str()).unwrap_or_default();
            select_view(&stack_for_action, &buttons_for_action, id);
            if let Some((_, label)) = page_labels.iter().find(|(page_id, _)| page_id == id) {
                log_for_nav.append(LogLevel::Info, &format!("导航：{label}（{id}）"));
                status_for_nav.set_text(&format!("当前：{label}"));
            }
            // Q1 余项：域切换落盘。只有内容域页记录（resolve_start_domain 收编
            // 的才回显原 id；登录/设置等系统页不记录、不恢复）——恢复语义
            // 「开机即回原域」（05 §首域激活顺序，kiosk SC-12 步 1）。
            if crate::pages::resolve_start_domain(Some(id)) == id {
                if let Err(error) = save_domain_for_nav(id) {
                    log_for_nav.append(LogLevel::Warn, &format!("域记录落盘失败（{id}）：{error}"));
                }
            }
        });
        shell.window.add_action(&navigate);
        navigate
    }

    fn build_nav_rail_and_content() -> (gtk4::Box, Vec<(&'static str, Button)>, Stack, gtk4::Paned)
    {
        // —— NavRail（总览/媒体库五域/学习；可通过 HeaderBar 侧栏键收起）——
        // 2026-12-04 改版：三段式（品牌行 → 导航分区 → 底部系统区）取代旧四组平铺。
        let rail = gtk4::Box::new(Orientation::Vertical, 0);
        rail.add_css_class("hermitix-sidebar");
        // 批次 L-1：width-request 兼作最小宽（Paned min-position 只读派生，经子级
        // 最小尺寸收敛）= 拖拽下限；初始档位由 body Paned position 单独表达。
        rail.set_width_request(crate::theme::SIDEBAR_MIN_WIDTH);
        rail.set_valign(Align::Fill);

        // 品牌行：侧栏标识锚点（原首屏被「总览」组标签占据，识别度弱）。
        let brand = Label::new(Some("Hermitix"));
        brand.set_halign(Align::Start);
        brand.add_css_class("hermitix-brand");
        rail.append(&brand);

        let mut nav_buttons = Vec::new();
        for section in crate::pages::nav_sections() {
            if let Some(text) = section.label {
                let group_label = Label::new(Some(text));
                group_label.set_halign(Align::Start);
                group_label.add_css_class("hermitix-nav-label");
                rail.append(&group_label);
            }
            for (id, label) in section.items {
                let btn = Button::builder()
                    .label(*label)
                    .action_name("win.navigate")
                    .action_target(&id.to_variant())
                    .build();
                btn.set_halign(Align::Fill);
                btn.add_css_class("hermitix-nav-item");
                rail.append(&btn);
                nav_buttons.push((*id, btn));
            }
        }

        // 底部系统区（登录/设置）：spacer 压底 + 分隔线 + foot 样式按钮——
        // 账号/设置入口与内容导航同动作不同权重，防混排在视觉上同级。
        let nav_spacer = gtk4::Box::new(Orientation::Vertical, 0);
        nav_spacer.set_vexpand(true);
        rail.append(&nav_spacer);
        let nav_sep = gtk4::Separator::new(Orientation::Horizontal);
        nav_sep.add_css_class("hermitix-nav-sep");
        rail.append(&nav_sep);
        for (id, label) in crate::pages::nav_system_entries() {
            let btn = Button::builder()
                .label(*label)
                .action_name("win.navigate")
                .action_target(&id.to_variant())
                .build();
            btn.set_halign(Align::Fill);
            btn.add_css_class("hermitix-nav-item");
            btn.add_css_class("hermitix-nav-foot");
            rail.append(&btn);
            nav_buttons.push((*id, btn));
        }

        // —— Content：Stack 承载各域 DomainHost（切域不白屏：不销毁子页）——
        let stack = Stack::new();
        stack.set_transition_type(StackTransitionType::Crossfade);
        stack.set_vexpand(true);
        stack.set_hexpand(true);

        // —— Content：ScrolledWindow 承载 Stack（内容区最小可用宽=侧栏拖宽上限）——
        let scroll = ScrolledWindow::new();
        scroll.set_hscrollbar_policy(PolicyType::Never);
        scroll.set_child(Some(&stack));
        scroll.set_vexpand(true);
        scroll.set_hexpand(true);
        // 内容区最小宽（width-request 兼作最小宽）：侧栏拖宽上限随之收敛。
        scroll.set_width_request(crate::theme::CONTENT_MIN_WIDTH);

        // —— body：NavRail + Content 水平 Paned（批次 L-1：分隔条拖拽调宽；
        // 先于 HeaderBar 目录钮构造——收起/展开闭包须持有本 Paned 回位）——
        let body = Paned::new(Orientation::Horizontal);
        body.add_css_class("hermitix-body-paned");
        body.set_position(crate::theme::SIDEBAR_WIDTH);
        // 窗口缩放由内容区吸收：侧栏保持用户拖出的宽度，不随窗口伸缩。
        body.set_resize_start_child(false);
        body.set_resize_end_child(true);
        // 拖拽手柄加宽（视觉分离提示 + 易抓取），分隔条样式见 theme::css。
        body.set_wide_handle(true);
        body.set_vexpand(true);
        body.set_hexpand(true);
        body.set_start_child(Some(&rail));
        body.set_end_child(Some(&scroll));
        (rail, nav_buttons, stack, body)
    }

    fn build_headerbar(
        shell: &UiShell,
        rail: gtk4::Box,
        body: gtk4::Paned,
        server: &ServerSettingsContext,
    ) -> gtk4::HeaderBar {
        // —— HeaderBar（窗口 layer，三段式工具条）——
        let header = gtk4::HeaderBar::new();
        header.add_css_class("hermitix-header");
        // 侧栏收起键（2026-12-04 改版）：原裸文案「目录」表意不清（用户反馈没看懂），
        // 改通用三横线 glyph + 明确 tooltip；功能不变（收起/展开 NavRail）。
        let toggle = Button::with_label("☰");
        toggle.set_tooltip_text(Some("收起 / 展开侧栏"));
        toggle.add_css_class("hermitix-btn-ghost");
        let rail_for_toggle = rail.clone();
        let paned_for_toggle = body.clone();
        let rail_log = shell.log.clone();
        toggle.connect_clicked(move |_| {
            let shown = !rail_for_toggle.is_visible();
            rail_for_toggle.set_visible(shown);
            if shown {
                // 收起→展开：子级隐藏会把 Paned 位置压到 0，低于拖拽下限时
                // 回默认档位（§5.1 sidebar240），避免展开即贴边。
                if paned_for_toggle.position() < crate::theme::SIDEBAR_MIN_WIDTH {
                    paned_for_toggle.set_position(crate::theme::SIDEBAR_WIDTH);
                }
            }
            rail_log.append(
                LogLevel::Info,
                if shown {
                    "侧栏展开"
                } else {
                    "侧栏收起"
                },
            );
        });
        header.pack_start(&toggle);

        let search = Entry::new();
        search.set_placeholder_text(Some("搜索图片 / 音乐 / 书籍 …"));
        search.set_width_request(220);
        search.add_css_class("hermitix-entry");
        header.set_title_widget(Some(&search));
        let search_status = shell.status_label.clone();
        let search_log = shell.log.clone();
        search.connect_changed(move |entry| {
            let term = entry.text().to_string();
            let text = if term.is_empty() {
                "就绪".to_string()
            } else {
                format!("搜索：{term}（检索接线随域批次）")
            };
            search_status.set_text(&text);
        });
        // 检索落日志走 Enter 提交（connect_activate）：逐字符 changed 太噪。
        search.connect_activate(move |entry| {
            let term = entry.text().to_string();
            if !term.is_empty() {
                search_log.append(LogLevel::Info, &format!("检索：{term}"));
            }
        });

        // 会话状态（任务 B-2）：服务端地址未配置时显式提示，禁「假连接」文案。
        let initial_session = match &server.server_url {
            Some(url) => format!("{url} · 未登录"),
            None => "未配置服务端地址".to_string(),
        };
        shell.session_label.set_text(&initial_session);
        shell.session_label.add_css_class("hermitix-status");
        header.pack_end(&shell.session_label);
        // 登录入口：按钮即当前会话状态（未登录=「登录」；已登录=「登出」）。
        // 动作挂 win.login（未登录=切登录栈页；已登录=本地登出），按钮文案随
        // 会话状态收敛刷新（apply_session），禁裸 connect_clicked 双收口。
        shell.login_button.set_action_name(Some("win.login"));
        shell.login_button.set_label("登录");
        shell.login_button.add_css_class("hermitix-btn-ghost");
        header.pack_end(&shell.login_button);
        // 2026-12-04 改版：头部「设置」按钮移除——设置入口收敛至侧栏底部系统区
        // （与登录同权不同重），头部只保留会话状态与登录/登出切换，减双入口冗余。
        // win.preferences 动作保留（快捷键与壳层 API 仍可用唯一收口）。

        Self::build_session_actions(shell);
        header
    }

    fn build_server_wrappers(
        server: &ServerSettingsContext,
        shell: &UiShell,
    ) -> ServerSettingsContext {
        let server_save: SaveServerFn = {
            let inner_save = server.on_save.clone();
            let save_status = shell.status_label.clone();
            let save_log = shell.log.clone();
            Rc::new(move |server_url: Option<String>| {
                let target = server_url.clone().unwrap_or_else(|| "（清除）".to_string());
                match inner_save(server_url) {
                    Ok(()) => {
                        save_status.set_text(&format!("服务端地址已保存：{target}"));
                        save_log.append(LogLevel::Info, &format!("服务端地址已保存：{target}"));
                        Ok(())
                    }
                    Err(error) => {
                        save_status.set_text(&format!("服务端地址保存失败：{error}"));
                        save_log.append(LogLevel::Warn, &format!("服务端地址保存失败：{error}"));
                        Err(error)
                    }
                }
            })
        };
        let server_probe: ProbeServerFn = {
            let inner_probe = server.on_probe.clone();
            let probe_status = shell.status_label.clone();
            let probe_log = shell.log.clone();
            Rc::new(move |base_url: &str| match inner_probe(base_url) {
                Ok(detail) => {
                    probe_status.set_text(&format!("服务端测试：{detail}"));
                    probe_log.append(LogLevel::Info, &format!("服务端测试：{detail}"));
                    Ok(detail)
                }
                Err(error) => {
                    probe_status.set_text(&format!("服务端测试失败：{error}"));
                    probe_log.append(LogLevel::Warn, &format!("服务端测试失败：{error}"));
                    Err(error)
                }
            })
        };
        ServerSettingsContext {
            server_url: server.server_url.clone(),
            candidates: server.candidates.clone(),
            on_save: server_save,
            on_probe: server_probe,
        }
    }

    fn build_session_actions(shell: &UiShell) {
        // 登录 action（任务 B-2 + B-2b）：按钮与快捷键共用唯一入口——未登录切
        // 登录栈页（win.navigate，非模态），已登录点击=登出（本地会话清除；
        // 禁调不存在的服务端 logout 端点）。
        let login_action = SimpleAction::new("login", None);
        let login_for_action = shell.login.clone().expect("login 页恒构建");
        let window_for_login = shell.window.clone();
        let log_for_login = shell.log.clone();
        login_action.connect_activate(move |_, _| {
            if login_for_action.logout_enabled() {
                login_for_action.activate_logout();
                return;
            }
            gtk4::gio::prelude::ActionGroupExt::activate_action(
                &window_for_login,
                "navigate",
                Some(&LOGIN_ID.to_variant()),
            );
            log_for_login.append(LogLevel::Info, "打开登录页");
        });
        shell.window.add_action(&login_action);

        // 外观设置与导航同属窗口动作：按钮、快捷键、冒烟测试共用唯一入口
        // （B-2b：切设置栈页；设置页由壳层即时构建，动作只负责导航收口）。
        let preferences_action = SimpleAction::new("preferences", None);
        let window_for_preferences = shell.window.clone();
        let log_for_preferences = shell.log.clone();
        preferences_action.connect_activate(move |_, _| {
            log_for_preferences.append(LogLevel::Info, "打开设置页");
            gtk4::gio::prelude::ActionGroupExt::activate_action(
                &window_for_preferences,
                "navigate",
                Some(&SETTINGS_ID.to_variant()),
            );
        });
        shell.window.add_action(&preferences_action);

        // 批次 RT-3：阅读器 action（win.reader）——书籍页「打开阅读器」与
        // 程序化入口（RT-5 冒烟）共用；None=未接线，不注册（activate 空动作=no-op）。
        if let Some(reader_window) = shell.reader_window.clone() {
            let reader_action = SimpleAction::new("reader", None);
            reader_action.connect_activate(move |_, _| {
                reader_window.present();
            });
            shell.window.add_action(&reader_action);
        }
    }

    fn build_log_action(shell: &UiShell) -> SimpleAction {
        // —— 日志面板折叠/展开 action：状态栏按钮与 F12 共用唯一收口 ——
        let log_for_action = shell.log.clone();
        let log_action = SimpleAction::new("toggle-log", None);
        log_action.connect_activate(move |_, _| {
            let next = !log_for_action.is_expanded();
            log_for_action.set_expanded(next);
        });
        shell.window.add_action(&log_action);
        log_action
    }

    fn build_tail_panels(
        shell: &UiShell,
        body: gtk4::Paned,
        music_page: Option<MusicPage>,
    ) -> gtk4::Box {
        // —— 日志面板（任务 A）：Paned 承载 body + Revealer(log)，分隔条即拖拽调高手柄 ——
        let log_paned = Paned::new(Orientation::Vertical);
        log_paned.add_css_class("hermitix-log-paned");
        log_paned.set_start_child(Some(body.upcast_ref::<gtk4::Widget>()));
        log_paned.set_end_child(Some(shell.log.widget()));
        log_paned.set_vexpand(true);
        log_paned.set_hexpand(true);
        // resize-start-child 默认 TRUE：窗口缩放由 body 吸收，日志面板保持拖拽高度。
        shell.log.attach_paned(&log_paned);

        // —— 根纵向容器：Paned(body+log) / statusbar（标题栏在窗口层，不占内容行）——
        let root = gtk4::Box::new(Orientation::Vertical, 0);
        root.add_css_class("hermitix-root");
        root.append(&log_paned);

        // —— 音乐迷你条（壳层常驻；无播放隐藏，占位不挤内容）——
        // 控制经音乐页代发（同一 request 回路，事件仍回音乐页 apply——壳层不做域二夺）；
        // 条体点击=win.navigate 音乐页；显隐/文案由 500ms 轮询桥镜像 now-playing 三件套。
        let mini = music_page.as_ref().map(|music_page| {
            let page_for_control = music_page.clone();
            let on_request = Rc::new(move |request: crate::music::MusicRequest| {
                page_for_control.request_via_mini(request);
            }) as Rc<dyn Fn(crate::music::MusicRequest)>;
            let window_for_open = shell.window.clone();
            let on_open = Rc::new(move || {
                gtk4::gio::prelude::ActionGroupExt::activate_action(
                    &window_for_open,
                    "navigate",
                    Some(&crate::pages::MUSIC_ID.to_variant()),
                );
            }) as Rc<dyn Fn()>;
            MiniBar::build(on_request, on_open)
        });
        if let Some(mini) = mini.as_ref() {
            root.append(mini.root());
        }
        // 轮询桥（500ms，与歌词 tick 同节律；稳态空转=隐藏条不重渲）。
        if let (Some(mini), Some(music_page)) = (mini, music_page.as_ref()) {
            let mini_tick = mini.clone();
            let page_tick = music_page.clone();
            gtk4::glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
                let state = MiniBarState {
                    title: page_tick.now_playing_title(),
                    playing: page_tick.is_playing(),
                    position_ms: page_tick.last_position_ms(),
                };
                mini_tick.apply(&state);
                gtk4::glib::ControlFlow::Continue
            });
        }

        // —— StatusBar（footer32）：左=状态文案，右=日志折叠按钮 + 域计数 ——
        let statusbar = gtk4::Box::new(Orientation::Horizontal, 0);
        statusbar.add_css_class("hermitix-statusbar");
        statusbar.set_height_request(crate::theme::STATUSBAR_HEIGHT);
        shell.status_label.set_halign(Align::Start);
        shell.status_label.set_margin_start(16);
        shell.status_label.add_css_class("hermitix-status");
        statusbar.append(&shell.status_label);
        let log_toggle = shell.log.toggle_button();
        log_toggle.set_hexpand(true);
        log_toggle.set_halign(Align::End);
        statusbar.append(&log_toggle);
        let domain_count = Label::new(Some("5 域 · 本地缓存就绪"));
        domain_count.set_halign(Align::End);
        domain_count.set_margin_end(16);
        domain_count.add_css_class("hermitix-status");
        statusbar.append(&domain_count);
        root.append(&statusbar);
        root
    }

    /// 状态栏文案（跨页反馈统一出口；Toast 浮层随 COM-05 批次接入）。
    pub fn set_status(&self, text: &str) {
        self.status_label.set_text(text);
    }

    /// 当前栈页 id（冒烟取证启动落位用；None=无可见页）。
    pub fn current_page_id(&self) -> Option<String> {
        self.stack.visible_child_name().map(|name| name.to_string())
    }

    /// 启动落位（Q1 余项）：显式记录的域页原样恢复；未记录/未知名回落
    /// 总览。登录/设置系统页不在恢复集（见 pages::resolve_start_domain）。
    pub fn show_start_page(&self, preferred: Option<&str>) {
        let id = crate::pages::resolve_start_domain(preferred);
        let buttons: Vec<(String, Button)> = self
            .nav_buttons
            .iter()
            .map(|(id, btn)| (id.to_string(), btn.clone()))
            .collect();
        select_view(&self.stack, &buttons, id);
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
