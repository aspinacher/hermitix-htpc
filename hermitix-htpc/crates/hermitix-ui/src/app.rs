//! Application 装配（05-前端实现详设 §9.1）。
//!
//! 选型 #1：`gtk::Application::new(Some(APP_ID), Default::default())`；
//! 选型 #2：adw 仅两用——ThemeController 驱动 StyleManager 明暗，外观设置由
//! preferences::PreferencesWindow 承载。单例锁（core::single_instance + 47850
//! 唤醒通道）随 hermitix-core 批次接入，本骨架不做实例互斥。

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::Application;
use libadwaita::prelude::ComboRowExt;

use crate::error::UiError;
use crate::pages::{BOOKS_ID, GAMES_ID, HOME_ID, MUSIC_ID, PHOTOS_ID, VIDEO_ID};
use crate::server_settings::ServerSettingsContext;
use crate::theme::Appearance;

/// 应用 ID（文档未定值，暂用反向域名；待裁后与打包配置对齐）。
pub const APP_ID: &str = "cn.hermitix.app";

/// 构建 Application 并进入主循环；Profile 配置由 app 组装层加载并注入。
pub fn launch(
    initial_appearance: Appearance,
    startup_status: Option<String>,
    on_save: impl Fn(Appearance) -> Result<(), String> + 'static,
    server: ServerSettingsContext,
) -> Result<gtk4::glib::ExitCode, UiError> {
    libadwaita::init().map_err(|err| UiError::InitFailed(err.to_string()))?;

    let app = Application::new(Some(APP_ID), Default::default());
    let themes = crate::theme::ThemeController::new();
    let on_save = Rc::new(on_save);
    app.connect_activate(move |app| {
        themes.apply(initial_appearance);
        let shell = crate::shell::UiShell::build(
            app,
            themes.clone(),
            startup_status.clone(),
            on_save.clone(),
            server.clone(),
        );
        shell.show_home();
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

/// 冒烟钩子：`1`=导航与保存，`verify`=只核对启动恢复，`save-error`=核对失败反馈。
fn attach_smoke_hook(app: &Application, shell: &crate::shell::UiShell) {
    let Ok(smoke_mode) = std::env::var("HERMITIX_UI_SMOKE") else {
        return;
    };
    let stack = shell.stack.clone();
    let window = shell.window.clone();
    let themes = shell.theme.clone();
    let preferences_slot = shell.preferences.clone();
    let status = shell.status_label.clone();
    let log = shell.log.clone();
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
        if smoke_mode == "verify" {
            let expected = Appearance {
                theme: std::env::var("HERMITIX_SMOKE_EXPECT_THEME")
                    .ok()
                    .and_then(|value| crate::theme::Theme::parse(&value))
                    .expect("verify 模式须提供合法 HERMITIX_SMOKE_EXPECT_THEME"),
                font_scale: std::env::var("HERMITIX_SMOKE_EXPECT_SCALE")
                    .ok()
                    .and_then(|value| crate::theme::FontScale::parse(&value))
                    .expect("verify 模式须提供合法 HERMITIX_SMOKE_EXPECT_SCALE"),
            };
            assert_eq!(themes.current(), expected, "新进程未恢复上一进程保存的外观");
            if let Ok(expected_status) = std::env::var("HERMITIX_SMOKE_EXPECT_STATUS") {
                assert!(
                    status.text().contains(&expected_status),
                    "启动状态未包含预期内容 {expected_status:?}：{}",
                    status.text()
                );
            }
            // 服务端地址恢复（任务 B-1）：设置页入口须回填上一进程保存的地址。
            if let Ok(expected_server) = std::env::var("HERMITIX_SMOKE_EXPECT_SERVER") {
                gtk4::gio::prelude::ActionGroupExt::activate_action(
                    &window,
                    "preferences",
                    None,
                );
                let preferences = preferences_slot
                    .borrow()
                    .clone()
                    .expect("win.preferences 应构建设置窗");
                assert_eq!(
                    preferences.server.url_text(),
                    expected_server,
                    "服务端地址未从配置恢复到设置页入口"
                );
            }
            println!(
                "smoke-ok: 新进程恢复 {} · 字号 {}",
                expected.theme.label(),
                expected.font_scale.label()
            );
            app.quit();
            return;
        }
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
        if smoke_mode == "save-error" {
            let next = if themes.current().theme == crate::theme::Theme::Light {
                0
            } else {
                1
            };
            preferences.theme_row.set_selected(next);
            assert!(
                status.text().contains("仅本次生效"),
                "保存失败时不得假报成功"
            );
            assert!(status.text().contains("保存失败"), "保存失败必须可见");
            preferences.window.close();
            println!("smoke-ok: 保存失败反馈校验通过，自退");
            app.quit();
            return;
        }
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
        assert!(status.text().contains("已保存"), "外观变更后未确认写盘成功");
        preferences.window.close();
        // 日志面板回归（任务 A）：默认折叠 → win.toggle-log 展开（按钮文字同步）
        // → 再次折叠；全程日志行只增不减，位置记忆不涉断言（拖拽行为随人工验收）。
        assert!(!log.is_expanded(), "日志面板应默认折叠");
        assert!(
            log.toggle_label_text().contains('▾'),
            "折叠态按钮文字未指向展开：{}",
            log.toggle_label_text()
        );
        assert!(log.line_count() > 0, "壳层启动未写任何日志");
        gtk4::gio::prelude::ActionGroupExt::activate_action(&window, "toggle-log", None);
        assert!(log.is_expanded(), "win.toggle-log 未展开日志面板");
        assert!(
            log.toggle_label_text().contains('▴'),
            "展开态按钮文字未切换为收起图标：{}",
            log.toggle_label_text()
        );
        let lines_when_expanded = log.line_count();
        assert!(lines_when_expanded > 1, "交互事件未写日志");
        gtk4::gio::prelude::ActionGroupExt::activate_action(&window, "toggle-log", None);
        assert!(!log.is_expanded(), "win.toggle-log 未再次折叠日志面板");
        assert_eq!(
            lines_when_expanded,
            log.line_count(),
            "折叠不得丢弃已记录日志行"
        );
        // 服务端设置回归（任务 B-1）：入口保存规范化落盘（状态行 + 状态栏双反馈）、
        // 清除回到未配置文案、测试连接落最终结论（环境相关，只断言结论形态）。
        preferences
            .server
            .url_entry
            .set_text("192.168.1.10");
        preferences.server.activate_save();
        assert!(
            preferences
                .server
                .status_text()
                .contains("已保存：http://192.168.1.10:47850"),
            "保存未按规范化口径反馈：{}",
            preferences.server.status_text()
        );
        assert!(
            status.text().contains("服务端地址已保存"),
            "保存未回写状态栏：{}",
            status.text()
        );
        assert_eq!(preferences.server.url_text(), "http://192.168.1.10:47850");
        preferences.server.url_entry.set_text("");
        preferences.server.activate_save();
        assert!(
            preferences.server.status_text().contains("已清除"),
            "清除未反馈：{}",
            preferences.server.status_text()
        );
        preferences.server.url_entry.set_text("127.0.0.1");
        preferences.server.activate_test();
        assert!(
            preferences
                .server
                .status_text()
                .contains("连接失败")
                || preferences.server.status_text().contains("连接成功"),
            "测试连接未落结论：{}",
            preferences.server.status_text()
        );
        // 复位到一个已保存地址：供 verify 模式跨进程恢复断言。
        preferences.server.url_entry.set_text("192.168.1.10");
        preferences.server.activate_save();
        assert!(
            preferences
                .server
                .status_text()
                .contains("已保存：http://192.168.1.10:47850"),
            "复位保存未反馈：{}",
            preferences.server.status_text()
        );
        println!(
            "smoke-ok: 六页导航 + 设置动作 + 三主题四档字号保存 + 日志面板折叠/展开 + 服务端地址设置校验通过，自退"
        );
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
