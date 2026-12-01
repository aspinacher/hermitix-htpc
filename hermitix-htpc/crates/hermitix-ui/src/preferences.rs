//! 外观设置窗（05-前端实现详设 §6.7/§9.1）。
//!
//! adw 仅承载 PreferencesWindow/ComboRow 设置控件；主壳仍由 GTK4 + 自绘 CSS
//! 构成。选择变化立即写入共享 ThemeController，并通过壳层回调保存到当前 Profile。

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita::prelude::*;

use crate::server_settings::{ServerSettingsContext, ServerSettingsPage};
use crate::theme::{Appearance, FontScale, Theme, ThemeController};

#[derive(Clone)]
pub struct PreferencesWindow {
    pub(crate) window: libadwaita::PreferencesWindow,
    pub(crate) theme_row: libadwaita::ComboRow,
    pub(crate) font_scale_row: libadwaita::ComboRow,
    /// 服务端设置页（任务 B-1：手动地址 + 局域网候选；冒烟经此回归）。
    pub(crate) server: ServerSettingsPage,
}

impl PreferencesWindow {
    pub fn build(
        parent: &impl IsA<gtk4::Window>,
        themes: &ThemeController,
        on_changed: impl Fn(Appearance) + 'static,
        server: &ServerSettingsContext,
    ) -> Self {
        let window = libadwaita::PreferencesWindow::builder()
            .transient_for(parent)
            .modal(true)
            .hide_on_close(true)
            .title("设置")
            .default_width(560)
            .default_height(640)
            .build();

        let page = libadwaita::PreferencesPage::builder().title("外观").build();
        let group = libadwaita::PreferencesGroup::builder()
            .title("外观")
            .description("主题与字体大小立即生效，并保存到当前 Profile")
            .build();

        let theme_labels: Vec<&str> = Theme::ALL.iter().map(|theme| theme.label()).collect();
        let theme_model = gtk4::StringList::new(&theme_labels);
        let theme_row = libadwaita::ComboRow::builder()
            .title("主题")
            .subtitle("深色、浅色与海洋共用同一套设计令牌")
            .model(&theme_model)
            .build();

        let font_scale_labels: Vec<&str> = FontScale::ALL
            .iter()
            .map(|font_scale| font_scale.label())
            .collect();
        let font_scale_model = gtk4::StringList::new(&font_scale_labels);
        let font_scale_row = libadwaita::ComboRow::builder()
            .title("字体大小")
            .subtitle("缩放壳层六档字号，支持 90%～150%")
            .model(&font_scale_model)
            .build();

        let current = themes.current();
        theme_row.set_selected(theme_index(current.theme));
        font_scale_row.set_selected(font_scale_index(current.font_scale));

        let callback = Rc::new(on_changed);
        let themes_for_theme = themes.clone();
        let callback_for_theme = callback.clone();
        theme_row.connect_selected_notify(move |row| {
            let appearance = with_theme(themes_for_theme.current(), row.selected());
            themes_for_theme.apply(appearance);
            callback_for_theme(appearance);
        });

        let themes_for_scale = themes.clone();
        font_scale_row.connect_selected_notify(move |row| {
            let appearance = with_font_scale(themes_for_scale.current(), row.selected());
            themes_for_scale.apply(appearance);
            callback(appearance);
        });

        group.add(&theme_row);
        group.add(&font_scale_row);
        page.add(&group);
        window.add(&page);

        // 服务端设置页（任务 B-1）：手动地址 + 测试连接 + 局域网候选。
        let server = ServerSettingsPage::build(server);
        window.add(&server.page);

        Self {
            window,
            theme_row,
            font_scale_row,
            server,
        }
    }

    pub fn present(&self) {
        self.window.present();
    }
}

fn theme_index(theme: Theme) -> u32 {
    Theme::ALL
        .iter()
        .position(|candidate| *candidate == theme)
        .unwrap_or_default() as u32
}

fn font_scale_index(font_scale: FontScale) -> u32 {
    FontScale::ALL
        .iter()
        .position(|candidate| *candidate == font_scale)
        .unwrap_or_default() as u32
}

fn with_theme(current: Appearance, index: u32) -> Appearance {
    Appearance {
        theme: Theme::from_index(index),
        ..current
    }
}

fn with_font_scale(current: Appearance, index: u32) -> Appearance {
    Appearance {
        font_scale: FontScale::from_index(index),
        ..current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_indices_round_trip() {
        for (index, theme) in Theme::ALL.into_iter().enumerate() {
            assert_eq!(theme_index(theme) as usize, index);
            assert_eq!(Theme::from_index(index as u32), theme);
        }
        for (index, font_scale) in FontScale::ALL.into_iter().enumerate() {
            assert_eq!(font_scale_index(font_scale) as usize, index);
            assert_eq!(FontScale::from_index(index as u32), font_scale);
        }
    }

    #[test]
    fn changing_one_axis_preserves_the_other() {
        let current = Appearance {
            theme: Theme::Ocean,
            font_scale: FontScale::Large,
        };
        assert_eq!(
            with_theme(current, 1),
            Appearance {
                theme: Theme::Light,
                font_scale: FontScale::Large,
            }
        );
        assert_eq!(
            with_font_scale(current, 3),
            Appearance {
                theme: Theme::Ocean,
                font_scale: FontScale::ExtraLarge,
            }
        );
    }
}
