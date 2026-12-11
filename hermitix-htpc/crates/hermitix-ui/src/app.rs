#![allow(unused_imports)]
//! Application 装配（05-前端实现详设 §9.1）。
//!
//! 选型 #1：`gtk::Application::new(Some(APP_ID), Default::default())`；
//! 选型 #2：adw 仅两用——ThemeController 驱动 StyleManager 明暗，外观设置由
//! preferences::SettingsPage 承载（B-2b 弹窗页内化：登录/设置为内容栈页，
//! 关于并入设置页小节，本壳层不再存在任何模态对话框）。
//! 单例锁（core::single_instance + 47850 唤醒通道）随 hermitix-core 批次接入，
//! 本骨架不做实例互斥。

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::Application;
use libadwaita::prelude::ComboRowExt;

use crate::error::UiError;
use crate::learn::{CardItem, DeckItem, LearnPageContext};
use crate::login::LoginContext;
use crate::media::{CategoryRow, MediaCardItem, MediaPageContext, StatRow};
use crate::pages::{
    BOOKS_ID, GAMES_ID, HOME_ID, LEARN_ID, LOGIN_ID, MUSIC_ID, PHOTOS_ID, SETTINGS_ID, VIDEO_ID,
};
use crate::reader::ReaderPageContext;
use crate::server_settings::ServerSettingsContext;
use crate::theme::Appearance;

/// 应用 ID（文档未定值，暂用反向域名；待裁后与打包配置对齐）。
pub const APP_ID: &str = "cn.hermitix.app";

/// 构建 Application 并进入主循环；Profile 配置由 app 组装层加载并注入。
/// 参数随域页接线增长（当前 14 个：外观/状态/保存/服务端/家长控制/登录/
/// media/reader/learn/vision/music/存储/initial_domain/on_save_domain）；bundle 折叠会
/// 切断 main.rs 组装层同构演进，同 lobby 域 allow 范式。
#[allow(clippy::too_many_arguments)]
pub fn launch(
    initial_appearance: Appearance,
    startup_status: Option<String>,
    on_save: impl Fn(Appearance) -> Result<(), String> + 'static,
    server: ServerSettingsContext,
    parental: crate::parental::ParentalSettingsContext,
    // ㊴轮（Q-P50a）：「关于」区上下文（app 版本 + 渠道；由 app 注入）。
    about: crate::about::AboutContext,
    // ㊱轮（Q-P51）：意见反馈区块上下文（app 注入执行器）。
    feedback: crate::feedback_settings::FeedbackSettingsContext,
    login: LoginContext,
    media: Option<MediaPageContext>,
    reader: Option<ReaderPageContext>,
    learn: Option<LearnPageContext>,
    // 2026-12-05 图片域首批：None=渠道未启用图片接线，图片位回落占位骨架。
    vision: Option<crate::vision::VisionPageContext>,
    // 2026-12-05 音乐域首批：None=渠道未启用音乐接线，音乐位回落占位骨架。
    music: Option<crate::music::MusicPageContext>,
    storage: crate::storage_status::StorageStatusContext,
    // Q1 余项：壳层恢复启动落位（None=总览；仅内容域页可恢复）+ 域切换落盘
    // 注入（app 组装层持 ConfigStore；UI 零持有）。
    initial_domain: Option<String>,
    // ⑪轮：域内路由恢复记录（[shell] last_route；与域记录两个事实）。
    initial_route: Option<String>,
    on_save_domain: impl Fn(&str) -> Result<(), String> + 'static,
    // ⑩轮：域内路由落盘回调（app 组装层 → save_last_route；与域落盘两个事实）。
    on_save_route: impl Fn(&str) -> Result<(), String> + 'static,
    // ㊿+18轮：窗口初始尺寸（[shell] width/height；app 组装层从 ConfigStore 读出注入）。
    window_size: Option<(i32, i32)>,
    // ㊿+20轮：窗口尺寸保存回调（app 组装层落盘；UI 只递当前实际尺寸）。
    on_save_window_size: impl Fn(i32, i32) -> Result<(), String> + 'static,
    // ㊾轮（Q-P50c）：**日志导出执行器**（app 注入写文件能力；入参=日志行，返回=落盘路径）。
    on_export_logs: impl Fn(Vec<String>) -> Result<String, String> + 'static,
    // ㊺轮（Q-P50d）：诊断报告区上下文（app 注入导出执行器）。
    diagnostic: crate::diagnostic::DiagnosticContext,
) -> Result<gtk4::glib::ExitCode, UiError> {
    libadwaita::init().map_err(|err| UiError::InitFailed(err.to_string()))?;

    let app = Application::new(Some(APP_ID), Default::default());
    let themes = crate::theme::ThemeController::new();
    let on_save = Rc::new(on_save);
    // Q1 余项：域切换落盘回调（PageContexts 成束入壳层；别名见 shell::SaveDomainFn）。
    let on_save_domain: crate::shell::SaveDomainFn = Rc::new(on_save_domain);
    // ⑩轮：域内路由落盘回调（别名见 shell::SaveRouteFn）。
    let on_save_route: crate::shell::SaveRouteFn = Rc::new(on_save_route);
    // ㊾轮（Q-P50c）：导出执行器转共享句柄 → 传给壳层（写文件能力在 app 层，UI 只递日志行）。
    let on_export_logs: Rc<crate::log_panel::LogExportFn> = Rc::new(on_export_logs);
    // ㊿+20轮：窗口尺寸保存回调转共享句柄 → 传入壳层（UI 只递尺寸，落盘在 app 层）。
    let on_save_window_size: crate::shell::SaveWindowSizeFn = Rc::new(on_save_window_size);
    app.connect_activate(move |app| {
        themes.apply(initial_appearance);
        let shell = crate::shell::UiShell::build(
            app,
            themes.clone(),
            startup_status.clone(),
            on_save.clone(),
            server.clone(),
            parental.clone(),
            about.clone(),
            feedback.clone(),
            // ㊾轮（Q-P50c）：日志导出执行器（壳层 → 日志面板按钮）。
            on_export_logs.clone(),
            // ㊺轮（Q-P50d）：诊断报告区上下文。
            diagnostic.clone(),
            crate::shell::PageContexts {
                login: login.clone(),
                media: media.clone(),
                reader: reader.clone(),
                learn: learn.clone(),
                vision: vision.clone(),
                music: music.clone(),
                storage: storage.clone(),
                on_save_domain: on_save_domain.clone(),
                on_save_route: on_save_route.clone(),
                // ㊿+18轮：窗口初始尺寸（app 组装层从 ConfigStore 读出注入；UI 零持有配置存储）。
                window_size,
                on_save_window_size: on_save_window_size.clone(),
            },
        );
        // Q1 余项：启动落位=上次记录的域页（未记录/未知名回落总览）。
        shell.show_start_page(initial_domain.as_deref(), initial_route.as_deref());
        attach_actions(app);
        // 钩子须先于 present 注册：GTK4 的 map 信号在首帧呈现时发出。
        attach_smoke_hook(app, &shell);
        shell.window.present();
    });
    // `--profile` 由 core 在 app 入口解析，不再交给 GTK/GApplication 二次解释。
    Ok(app.run_with_args(&[] as &[&str]))
}

/// 应用动作：退出（Ctrl+Q）、外观（Ctrl+,）与日志面板（F12）。
fn attach_actions(app: &Application) {
    app.set_accels_for_action("app.quit", &["<Ctrl>Q"]);
    app.set_accels_for_action("win.preferences", &["<Ctrl>comma"]);
    // 任务 A：日志折叠/展开与状态栏按钮共用 win.toggle-log（shell.rs 注册）。
    app.set_accels_for_action("win.toggle-log", &["F12"]);
    // 任务 B-2：登录/登出入口与 win.login 共用唯一入口（shell.rs 注册）。
    app.set_accels_for_action("win.login", &["<Ctrl>L"]);
    let app_for_quit = app.clone();
    let quit = gtk4::gio::SimpleAction::new("quit", None);
    quit.connect_activate(move |_, _| app_for_quit.quit());
    app.add_action(&quit);
    // B-2b 弹窗页内化：原「关于」模态对话框内容并入设置页「关于」区，
    // app.about 动作整体删除——壳层不再存在任何模态对话框。
}

pub mod smoke_hook;
use smoke_hook::attach_smoke_hook;
use smoke_reader::run_reader_checks;
pub mod smoke_reader;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_id_is_reverse_dns_ascii() {
        assert_eq!(APP_ID, "cn.hermitix.app");
        assert!(APP_ID
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.'));
    }
}
