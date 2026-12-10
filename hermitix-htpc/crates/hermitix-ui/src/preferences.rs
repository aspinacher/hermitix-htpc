//! 设置页（05-前端实现详设 §6.7/§9.1；B-2b 弹窗页内化：模态 PreferencesWindow
//! → 内容栈页）。
//!
//! 结构：页头加外观区（adw PreferencesGroup 两行 ComboRow：主题/字体大小）、
//! 服务端区（ServerSettingsPage 内嵌）、家长控制区（Q9-b：ParentalSettingsPage
//! 内嵌——四旋钮绑定 core ParentalPrefs，PIN 进入门槛随账号管理批次补校验）、
//! 关于区（原 AboutDialog 内容并入，模态对话框整体删除）。adw 行（ComboRow/ActionRow）必须收容于
//! PreferencesGroup（内部 ListBox），禁裸入 Box——Adwaita 告警且样式退化。
//! 选择变化立即写入共享 ThemeController，并通过壳层回调保存到当前 Profile。
//! adw 仅承载设置控件行；主壳仍由 GTK4 与自绘 CSS 构成。

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita::prelude::*;

use crate::feedback_settings::{FeedbackSettingsContext, FeedbackSettingsPage};
use crate::pages::page_header;
use crate::parental::{ParentalSettingsContext, ParentalSettingsPage};
use crate::server_settings::{ServerSettingsContext, ServerSettingsPage};
use crate::storage_status::{StorageStatusContext, StorageStatusSection};
use crate::theme::{Appearance, FontScale, Theme, ThemeController};

/// 设置页（B-2b：内容栈页；壳层令牌）。
#[derive(Clone)]
pub struct SettingsPage {
    /// 页根（入 stack；与域页同一 CSS 页结构）。
    pub(crate) page: gtk4::Box,
    pub(crate) theme_row: libadwaita::ComboRow,
    pub(crate) font_scale_row: libadwaita::ComboRow,
    /// 服务端设置区（任务 B-1：手动地址 + 局域网候选；冒烟经此回归）。
    pub(crate) server: ServerSettingsPage,
    /// 家长控制区（任务 Q9-b：四旋钮 + PIN 进入门槛；冒烟经此回归）。
    pub(crate) parental: ParentalSettingsPage,
    /// 存储与媒体源区（2026-12-04：服务端声明存储后端只读状态）。
    pub(crate) storage: StorageStatusSection,
}

impl SettingsPage {
    /// 设置页装配（分区随设置项增长；参数成束传入壳层）。
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        themes: &ThemeController,
        on_changed: impl Fn(Appearance) + 'static,
        server: &ServerSettingsContext,
        parental: &ParentalSettingsContext,
        // ㊱轮（Q-P51）：意见反馈区块（关于·诊断区；卷F4:80）。
        feedback: &FeedbackSettingsContext,
        // ㊴轮（Q-P50a）：「关于」区上下文（app 版本 + 渠道；由 app 注入）。
        about: &crate::about::AboutContext,
        // ㊺轮（Q-P50d）：诊断报告区上下文（app 注入导出执行器）。
        diagnostic: &crate::diagnostic::DiagnosticContext,
        storage: &StorageStatusContext,
    ) -> Self {
        let (page, _hint) = page_header("设置", "外观与服务端 · 即时生效并保存到当前 Profile", &[]);

        // —— 外观区：主题 + 字体大小（adw PreferencesGroup 两行 ComboRow）——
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

        let appearance_group = libadwaita::PreferencesGroup::builder()
            .title("外观")
            .description("主题与字号即时生效，并保存到当前 Profile")
            .build();
        appearance_group.add(&theme_row);
        appearance_group.add(&font_scale_row);
        page.append(&appearance_group);

        // —— 服务端区：手动地址 + 测试连接 + 局域网候选（B-1 原样内嵌）——
        let server = ServerSettingsPage::build(server);
        page.append(&server.page);

        // —— 家长控制区（Q9-b：四旋钮绑定 ParentalPrefs + PIN 进入门槛）——
        let parental = ParentalSettingsPage::build(parental);
        page.append(&parental.page);

        // —— 存储与媒体源区（2026-12-04：真机反馈「没看到对象存储配置」——
        // 存储配置权在服务端（compose/plugin 节），本区展示服务端声明的真实
        // 后端状态（GET /health 探测），禁在客户端做假编辑器）——
        let storage = StorageStatusSection::build(storage);
        storage.wire();
        page.append(&storage.page);

        // —— 关于区（B-2b：原 AboutDialog 内容并入设置页；模态对话框删除）——
        let about_group = libadwaita::PreferencesGroup::builder()
            .title("关于")
            .build();
        for (title, subtitle) in [
            (
                "Hermitix".to_string(),
                "融合五域媒体中心 · 桌面客户端".to_string(),
            ),
            (
                format!("版本 {}", about.version),
                "GTK4 壳层 · 本地 SQLite 缓存 · 服务端MySQL/S3 事实源".to_string(),
            ),
            // ㊴轮（Q-P50a）：**渠道**行（app feature 组合判定；注入值原样呈现）。
            (
                format!("渠道 {}", about.channel),
                "编译期功能集合（minimal / standard / full）".to_string(),
            ),
        ] {
            let row = libadwaita::ActionRow::builder()
                .title(title)
                .subtitle(subtitle)
                .build();
            about_group.add(&row);
        }
        page.append(&about_group);

        // —— 诊断报告区（㊺轮 / Q-P50d：05 §6.8 诊断报告；导出前过脱敏过滤器）——
        // adw 分组不可嵌套 → 独立 PreferencesGroup（与「关于」「意见反馈」并列）。
        let diagnostic = crate::diagnostic::DiagnosticSection::build(diagnostic);
        page.append(&diagnostic.page);

        // —— 意见反馈区（㊱轮 / Q-P51：卷F4:80「关于·诊断」区 → 04 §4.1 `POST /api/feedback`）——
        // adw 分组不可嵌套 → 独立 PreferencesGroup，紧随关于区（同一「关于·诊断」分区）。
        let feedback = FeedbackSettingsPage::build(feedback);
        page.append(&feedback.page);

        Self {
            page,
            theme_row,
            font_scale_row,
            server,
            parental,
            storage,
        }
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
