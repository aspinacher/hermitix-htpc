//! hermitix-ui：GTK4 壳层单一落点（05-前端实现详设 §9）。
//!
//! 职责边界（05 §1/主文档三层 Guard 裁决）：
//! - GTK 只准出现在 ui / settings / 各域 ui/ 三层；core 不得出现 `use gtk`。
//! - 壳层只做结构宿主（UiShell/DomainHost）与令牌渲染（theme），零业务判断；
//!   域页面（pages）为占位视图，业务数据接线归各域 crate（M1+ 里程碑）。
//! - 跨域数据流三条通道（§9.3）：HomeCard / Notification / DomainEvent——本骨架
//!   预留 `pages` 工厂签名扩展位，通道落地随域接线批次启用。
//!
//! 扩展入口：
//! - 新增域页面：`pages.rs` 增加工厂函数 + `shell.rs` NavRail 注册一项。
//! - 主题调节：`theme.rs` 令牌表为单一事实源（Dark/Light/Ocean 三主题）；
//!   `preferences.rs` 提供外观设置窗，font_scale 经 CSS 生成时乘法缩放全字号档。
//! - 域消息通道：`glib::spawn_future_local` 消费 `async_channel::unbounded<UiMsg>`
//!   （§9.3，依赖已在 INFRA_REGISTRY_OK 白名单，按批次激活）。

pub mod about;
pub mod app;
pub mod diagnostic;
pub mod error;
pub mod feedback_settings;
pub mod learn;
pub mod log_panel;
pub mod login;
pub mod media;
pub mod media_key;
pub mod mini_bar;
pub mod music;
pub mod pages;
pub mod parental;
pub mod preferences;
pub mod reader;
pub mod server_settings;
pub mod shell;
pub mod storage_status;
pub mod theme;
pub mod vision;

/// 供 app 外壳引用的 glib 重导出（app 不直接依赖 gtk 族，保持唯一 feature hub 干净）。
pub use gtk4::glib;

/// 跨线程优雅退出（P1-6 泄漏哨兵重启路径）：把退出动作投递到主线程上下文
/// （GTK 非线程安全，禁后台线程直碰）后令默认 `gtk::Application` 退出——
/// APP_ID 单实例语义下旧实例退尽才会释放注册，继任实例方可拉起。
///
/// 无默认 Application（单测/极早启动失败路径）→ 静默无操作。
pub fn request_graceful_quit() {
    use gtk4::prelude::*;
    glib::MainContext::default().spawn(async {
        if let Some(app) = gtk4::gio::Application::default() {
            if let Ok(app) = app.downcast::<gtk4::Application>() {
                app.quit();
            }
        }
    });
}

pub const CRATE_NAME: &str = "hermitix-ui";

/// 应用入口：app 注入 Profile 初始外观、保存回调、服务端设置、登录上下文、
/// 媒体上下文（批次 C-1：视频域分类管理页）、阅读器上下文（批次 RT-3：书籍
/// 阅读器窗）、学习上下文（批次 RT-11：卡组/卡片两级呈现 + LearnBridge 生产
/// 执行器；None=当前渠道未启用学习接线，页内动作给显式未启用反馈——同媒体页
/// Option 范式），UI 不直接持有配置存储与网络执行器。
///
/// 错误处理约定（error.rs）：初始化失败落 `UiError`，终端环境打印 stderr 返回
/// FAILURE；有显示环境时由 `error::show_error_dialog` 呈现（当前骨架以 stderr
/// 兜底，对话框助手供页面层复用）。
/// 壳层入口参数集随域页接线增长（media/reader/learn/vision/music/storage 六上下文 + 外观/
/// 状态/保存/服务端/家长控制（Q9-b）/登录/initial_domain/on_save_domain 共 14）；
/// 逐个折叠为 bundle 反而切断
/// 调用方与签名的同构演进（main.rs 组装层镜像），同 lobby 域 allow 范式。
#[allow(clippy::too_many_arguments)]
pub fn run(
    initial_appearance: theme::Appearance,
    startup_status: Option<String>,
    on_save: impl Fn(theme::Appearance) -> Result<(), String> + 'static,
    server: server_settings::ServerSettingsContext,
    parental: parental::ParentalSettingsContext,
    // ㊴轮（Q-P50a）：「关于」区上下文（app 版本 + 渠道；由 app 注入）。
    about: about::AboutContext,
    // ㊱轮（Q-P51）：意见反馈区块（关于·诊断区；app 注入执行器，UI 零网络）。
    feedback: feedback_settings::FeedbackSettingsContext,
    login: login::LoginContext,
    media: Option<media::MediaPageContext>,
    reader: Option<reader::ReaderPageContext>,
    learn: Option<learn::LearnPageContext>,
    // 2026-12-05 图片域首批：None=渠道未启用图片接线（页内回落占位+显式反馈）。
    vision: Option<vision::VisionPageContext>,
    // 2026-12-05 音乐域首批：None=渠道未启用音乐接线（页内回落占位+显式反馈）。
    music: Option<music::MusicPageContext>,
    storage: storage_status::StorageStatusContext,
    initial_domain: Option<String>,
    // ⑪轮：域内路由恢复记录（[shell] last_route；与域记录两个事实）。
    initial_route: Option<String>,
    on_save_domain: impl Fn(&str) -> Result<(), String> + 'static,
    // ⑩轮：域内路由落盘回调（app 组装层 → save_last_route；与域落盘两个事实）。
    on_save_route: impl Fn(&str) -> Result<(), String> + 'static,
    // ㊿+18轮：窗口初始尺寸（[shell] width/height；app 组装层从 ConfigStore 读出注入）。
    window_size: Option<(i32, i32)>,
    // ㊿+20轮：窗口尺寸保存回调（app 组装层落盘）。
    on_save_window_size: impl Fn(i32, i32) -> Result<(), String> + 'static,
    // ㊾轮（Q-P50c）：**日志导出执行器**（app 注入写文件能力；入参=日志行，返回=落盘路径）。
    on_export_logs: impl Fn(Vec<String>) -> Result<String, String> + 'static,
    // ㊺轮（Q-P50d）：诊断报告区上下文（app 注入导出执行器）。
    diagnostic: diagnostic::DiagnosticContext,
) -> glib::ExitCode {
    match app::launch(
        initial_appearance,
        startup_status,
        on_save,
        server,
        parental,
        about,
        // ㊱轮（Q-P51）：意见反馈区块上下文（app 注入执行器）。
        feedback,
        login,
        media,
        reader,
        learn,
        vision,
        music,
        storage,
        initial_domain,
        initial_route,
        on_save_domain,
        on_save_route,
        window_size,
        on_save_window_size,
        on_export_logs,
        diagnostic,
    ) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("hermitix-ui 启动失败：{err}");
            glib::ExitCode::FAILURE
        }
    }
}
