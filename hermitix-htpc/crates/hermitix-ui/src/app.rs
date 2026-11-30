//! Application 装配（05-前端实现详设 §9.1）。
//!
//! 选型 #1：`gtk::Application::new(Some(APP_ID), Default::default())`；
//! 选型 #2：adw 仅两用——ThemeController 驱动 StyleManager 明暗，外观设置由
//! preferences::PreferencesWindow 承载。单例锁（core::single_instance + 47850
//! 唤醒通道）随 hermitix-core 批次接入，本骨架不做实例互斥。

use gtk4::prelude::*;
use gtk4::Application;
use libadwaita::prelude::ComboRowExt;

use crate::error::UiError;
use crate::pages::{BOOKS_ID, GAMES_ID, HOME_ID, MUSIC_ID, PHOTOS_ID, VIDEO_ID};

/// 应用 ID（文档未定值，暂用反向域名；待裁后与打包配置对齐）。
pub const APP_ID: &str = "cn.hermitix.app";

/// 构建 Application 并进入主循环（lib::run 的唯一组装点）。
pub fn launch() -> Result<gtk4::glib::ExitCode, UiError> {
    libadwaita::init().map_err(|err| UiError::InitFailed(err.to_string()))?;

    let app = Application::new(Some(APP_ID), Default::default());
    let themes = crate::theme::ThemeController::new();
    app.connect_activate(move |app| {
        themes.apply(crate::theme::Appearance::default());
        let shell = crate::shell::UiShell::build(app, themes.clone());
        shell.show_home();
        attach_actions(app);
        // 钩子须先于 present 注册：GTK4 的 map 信号在首帧呈现时发出。
        attach_smoke_hook(app, &shell);
        shell.window.present();
    });
    Ok(app.run())
}

/// 应用动作：退出（Ctrl+Q）与关于。
fn attach_actions(app: &Application) {
    app.set_accels_for_action("app.quit", &["<Ctrl>Q"]);
    app.set_accels_for_action("win.preferences", &["<Ctrl>comma"]);
    let app_for_quit = app.clone();
    let quit = gtk4::gio::SimpleAction::new("quit", None);
    quit.connect_activate(move |_, _| app_for_quit.quit());
    app.add_action(&quit);

    let app_for_about = app.clone();
    let about = gtk4::gio::SimpleAction::new("about", None);
    about.connect_activate(move |_, _| {
        let dialog = gtk4::AboutDialog::new();
        dialog.set_program_name(Some("Hermitix"));
        dialog.set_version(Some(env!("CARGO_PKG_VERSION")));
        dialog.set_comments(Some("融合五域媒体中心 · 桌面客户端（GTK4 壳层骨架）"));
        dialog.set_transient_for(Some(&app_for_about.active_window().unwrap_or_default()));
        dialog.set_modal(true);
        dialog.present();
    });
    app.add_action(&about);
}

/// 冒烟钩子（构建运行验证辅助，CI/终端可执行）：HERMITIX_UI_SMOKE=1 时，
/// 首帧 map 后遍历全部域页面并自退（打印 smoke-ok），不进入常驻循环。
fn attach_smoke_hook(app: &Application, shell: &crate::shell::UiShell) {
    if std::env::var_os("HERMITIX_UI_SMOKE").is_none() {
        return;
    }
    let stack = shell.stack.clone();
    let window = shell.window.clone();
    let themes = shell.theme.clone();
    let preferences_slot = shell.preferences.clone();
    let app = app.clone();
    // 标题栏结构回归：自定义 HeaderBar 必须挂窗口层，内容区不得再出现第二条。
    assert!(window.titlebar().is_some(), "标题栏未挂到窗口层");
    let root = window
        .child()
        .and_downcast::<gtk4::Box>()
        .expect("内容根应为 Box");
    assert_eq!(
        root.observe_children().n_items(),
        2,
        "内容区应仅含 body + statusbar（双标题栏回归）"
    );
    let window_for_map = window.clone();
    window_for_map.connect_map(move |_| {
        for id in [
            HOME_ID, VIDEO_ID, PHOTOS_ID, MUSIC_ID, BOOKS_ID, GAMES_ID, HOME_ID,
        ] {
            stack.set_visible_child_name(id);
        }
        // 新布局导航收口：侧栏与快捷入口共用 win.navigate，action 必须可达。
        gtk4::gio::prelude::ActionGroupExt::activate_action(
            &window,
            "navigate",
            Some(&BOOKS_ID.to_variant()),
        );
        assert_eq!(
            stack.visible_child_name().as_deref(),
            Some(BOOKS_ID),
            "win.navigate action 未切页"
        );
        // 外观设置回归：动作打开窗口，三主题与四档字号均实时写回共享控制器。
        gtk4::gio::prelude::ActionGroupExt::activate_action(&window, "preferences", None);
        let preferences = preferences_slot
            .borrow()
            .clone()
            .expect("win.preferences 应构建设置窗");
        assert!(preferences.window.is_visible(), "设置窗未呈现");
        for (index, theme) in crate::theme::Theme::ALL.into_iter().enumerate() {
            preferences.theme_row.set_selected(index as u32);
            assert_eq!(themes.current().theme, theme, "主题选择未实时生效");
        }
        for (index, font_scale) in crate::theme::FontScale::ALL.into_iter().enumerate() {
            preferences.font_scale_row.set_selected(index as u32);
            assert_eq!(
                themes.current().font_scale,
                font_scale,
                "字号选择未实时生效"
            );
        }
        preferences.window.close();
        println!("smoke-ok: 六页导航 + 设置动作 + 三主题四档字号校验通过，自退");
        app.quit();
    });
}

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
