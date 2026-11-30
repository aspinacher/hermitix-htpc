//! 设计令牌单一事实源（05-前端实现详设 §5.1）。
//!
//! 三源合一：壳层 CSS、域页面样式、设置面板取值一律回本表。Dark/Light/Ocean
//! 结构色与三级文字严格对齐 05 §5.1；字号六档基值 × font_scale 乘法缩放。
//! ThemeController 复用同一 CssProvider，切换主题不会累积样式提供者。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::gdk;
use gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION;

/// 应用主题（顺序即设置窗 ComboRow 的选择索引）。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    Ocean,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::Ocean];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "深色",
            Self::Light => "浅色",
            Self::Ocean => "海洋",
        }
    }

    pub const fn palette(self) -> Palette {
        match self {
            Self::Dark => DARK_PALETTE,
            Self::Light => LIGHT_PALETTE,
            Self::Ocean => OCEAN_PALETTE,
        }
    }

    pub const fn from_index(index: u32) -> Self {
        match index {
            1 => Self::Light,
            2 => Self::Ocean,
            _ => Self::Dark,
        }
    }

    fn color_scheme(self) -> libadwaita::ColorScheme {
        match self {
            Self::Dark | Self::Ocean => libadwaita::ColorScheme::ForceDark,
            Self::Light => libadwaita::ColorScheme::ForceLight,
        }
    }
}

/// 四档全局字号（05 §5.1；grandpa Profile 默认 Large 由后续配置批次注入）。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FontScale {
    Small,
    #[default]
    Normal,
    Large,
    ExtraLarge,
}

impl FontScale {
    pub const ALL: [Self; 4] = [Self::Small, Self::Normal, Self::Large, Self::ExtraLarge];

    pub const fn value(self) -> f32 {
        match self {
            Self::Small => 0.9,
            Self::Normal => 1.0,
            Self::Large => 1.25,
            Self::ExtraLarge => 1.5,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Small => "90%",
            Self::Normal => "100%",
            Self::Large => "125%",
            Self::ExtraLarge => "150%",
        }
    }

    pub const fn from_index(index: u32) -> Self {
        match index {
            0 => Self::Small,
            2 => Self::Large,
            3 => Self::ExtraLarge,
            _ => Self::Normal,
        }
    }
}

/// 当前外观状态；本批仅在进程内持有，per-profile 持久化归后续设置配置批次。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Appearance {
    pub theme: Theme,
    pub font_scale: FontScale,
}

impl Appearance {
    pub const fn from_selection(theme_index: u32, font_scale_index: u32) -> Self {
        Self {
            theme: Theme::from_index(theme_index),
            font_scale: FontScale::from_index(font_scale_index),
        }
    }
}

/// 单主题色板。anno 与语义色为三主题共用常量，不放入 Palette。
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: &'static str,
    pub pane: &'static str,
    pub surface: &'static str,
    pub surface_hover: &'static str,
    pub sel: &'static str,
    pub border: &'static str,
    pub ink: &'static str,
    pub ink2: &'static str,
    pub ink3: &'static str,
    pub primary: &'static str,
    pub accent_soft: &'static str,
}

pub const DARK_PALETTE: Palette = Palette {
    bg: "#0b1220",
    pane: "#0e1a33",
    surface: "#131d33",
    surface_hover: "#1a2740",
    sel: "#16283f",
    border: "#1e293b",
    ink: "#ffffff",
    ink2: "#e2e8f0",
    ink3: "#c3cedd",
    primary: "#0ea5e9",
    accent_soft: "#7dd3fc",
};

pub const LIGHT_PALETTE: Palette = Palette {
    bg: "#f6f8fb",
    pane: "#eef3fa",
    surface: "#ffffff",
    surface_hover: "#eef2f8",
    sel: "#dbeafe",
    border: "#d7dee8",
    ink: "#111827",
    ink2: "#334155",
    ink3: "#475569",
    primary: "#0ea5e9",
    accent_soft: "#7dd3fc",
};

pub const OCEAN_PALETTE: Palette = Palette {
    bg: "#0d1b1e",
    pane: "#12262b",
    surface: "#12262b",
    surface_hover: "#173339",
    sel: "#1b4147",
    border: "#1e3a40",
    ink: "#ffffff",
    ink2: "#d5eae6",
    ink3: "#b0cfc9",
    primary: "#0ea5e9",
    accent_soft: "#7dd3fc",
};

/// 域专用与语义色（05 §5.1：三主题同值）。
pub const ANNO: &str = "#ffd27d";
pub const SUCCESS: &str = "#22c55e";
pub const WARNING: &str = "#f59e0b";
pub const ERROR: &str = "#ef4444";

/// 布局常量（§5.1 间距行：pageMargin24 / toolbar48 / sidebar240 / header64 / footer32）。
pub const PAGE_MARGIN: i32 = 24;
pub const SIDEBAR_WIDTH: i32 = 240;
pub const HEADER_HEIGHT: i32 = 64;
pub const STATUSBAR_HEIGHT: i32 = 32;

/// 生成壳层 CSS（六档基值 11/13/15/18/24/40 × 当前 font_scale）。
pub fn css(appearance: Appearance) -> String {
    let scale = |base: f32| format!("{}px", base * appearance.font_scale.value());
    format!(
        // 结构面
        "* {{ outline-width: 0px; }}\n\
         .hermitix-root {{ background-color: {bg}; color: {ink2}; }}\n\
         .hermitix-pane {{ background-color: {pane}; }}\n\
         .hermitix-surface {{ background-color: {surface}; border-radius: 12px; }}\n\
         .hermitix-surface:hover {{ background-color: {surface_hover}; }}\n\
         .hermitix-sel {{ background-color: {sel}; }}\n\
         .hermitix-card {{ background-color: {surface}; border: 1px solid {border}; border-radius: 12px; padding: 16px; }}\n\
         .hermitix-card:hover {{ background-color: {surface_hover}; }}\n\
         /* 侧栏与导航（sidebar240 / 折叠64 预留） */\n\
         .hermitix-sidebar {{ background-color: {pane}; border-right: 1px solid {border}; }}\n\
         .hermitix-nav-item {{ all: unset; padding: 10px 16px; border-radius: 8px; color: {ink3}; font-size: {label}; }}\n\
         .hermitix-nav-item:hover {{ background-color: {surface_hover}; color: {ink2}; }}\n\
         .hermitix-nav-item.active {{ background-color: {sel}; color: {ink}; font-weight: 600; }}\n\
         .hermitix-nav-label {{ color: {ink3}; font-size: {caption}; padding: 8px 16px 4px; }}\n\
         /* 页头与状态栏（header64 / footer32） */\n\
         .hermitix-header {{ background-color: {pane}; border-bottom: 1px solid {border}; min-height: 0; }}\n\
         .hermitix-title {{ color: {ink}; font-size: {title}; font-weight: 700; }}\n\
         .hermitix-statusbar {{ background-color: {pane}; border-top: 1px solid {border}; min-height: 0; }}\n\
         .hermitix-status {{ color: {ink3}; font-size: {caption}; }}\n\
         /* 页面结构与控件 */\n\
         .hermitix-page {{ background-color: {bg}; padding: {page_margin}px; }}\n\
         .hermitix-page-title {{ color: {ink}; font-size: {headline}; font-weight: 700; }}\n\
         .hermitix-body {{ color: {ink2}; font-size: {body}; }}\n\
         .hermitix-caption {{ color: {ink3}; font-size: {caption}; }}\n\
         .hermitix-page-header {{ padding-bottom: 8px; border-bottom: 1px solid {border}; }}\n\
         .hermitix-hint {{ color: {accent_soft}; font-size: {caption}; min-height: 18px; }}\n\
         .hermitix-section {{ background-color: {surface}; border: 1px solid {border}; border-radius: 12px; padding: 16px; }}\n\
         .hermitix-section-title {{ color: {ink2}; font-size: {title}; font-weight: 600; }}\n\
         .hermitix-hero {{ background-color: {sel}; border: 1px solid {border}; border-radius: 16px; padding: 20px; }}\n\
         .hermitix-quick-card, .hermitix-media-card {{ background-color: {surface}; border: 1px solid {border}; border-radius: 12px; padding: 16px; min-width: 150px; }}\n\
         .hermitix-quick-card:hover, .hermitix-media-card:hover {{ background-color: {surface_hover}; }}\n\
         button.hermitix-chip {{ background-color: transparent; color: {ink3}; border: 1px solid {border}; border-radius: 9999px; padding: 6px 16px; font-size: {caption}; }}\n\
         button.hermitix-chip:hover {{ background-color: {surface_hover}; color: {ink2}; }}\n\
         .hermitix-metric-value {{ color: {accent_soft}; font-size: {headline}; font-weight: 700; }}\n\
         .hermitix-display {{ color: {ink}; font-size: {display}; font-weight: 700; }}\n\
         .hermitix-anno {{ color: {anno}; }}\n\
         .hermitix-success {{ color: {success}; }}\n\
         .hermitix-warning {{ color: {warning}; }}\n\
         .hermitix-error {{ color: {error}; }}\n\
         button.hermitix-btn {{ background-color: {primary}; color: #ffffff; border-radius: 8px; padding: 8px 20px; font-size: {label}; font-weight: 600; }}\n\
         button.hermitix-btn:hover {{ filter: brightness(1.1); }}\n\
         button.hermitix-btn:active {{ filter: brightness(0.92); }}\n\
         button.hermitix-btn-ghost {{ background-color: transparent; color: {ink2}; border: 1px solid {border}; border-radius: 8px; padding: 8px 20px; font-size: {label}; }}\n\
         button.hermitix-btn-ghost:hover {{ background-color: {surface_hover}; }}\n\
         entry.hermitix-entry {{ background-color: {surface}; color: {ink2}; border: 1px solid {border}; border-radius: 8px; padding: 8px 12px; font-size: {body}; }}\n\
         entry.hermitix-entry:focus-within {{ border-color: {primary}; }}\n\
         listbox.hermitix-list row {{ background-color: {surface}; border-bottom: 1px solid {border}; padding: 8px 12px; color: {ink2}; font-size: {body}; }}\n\
         listbox.hermitix-list row:selected {{ background-color: {sel}; }}\n\
         /* 焦点环（§5.1 焦点行：2px primary 常显，COM-10 Must 基线） */\n\
         .hermitix-nav-item:focus, button:focus, entry:focus {{ box-shadow: 0 0 0 2px {primary}; }}\n",
        bg = appearance.theme.palette().bg,
        pane = appearance.theme.palette().pane,
        surface = appearance.theme.palette().surface,
        surface_hover = appearance.theme.palette().surface_hover,
        sel = appearance.theme.palette().sel,
        border = appearance.theme.palette().border,
        ink = appearance.theme.palette().ink,
        ink2 = appearance.theme.palette().ink2,
        ink3 = appearance.theme.palette().ink3,
        accent_soft = appearance.theme.palette().accent_soft,
        anno = ANNO,
        success = SUCCESS,
        warning = WARNING,
        error = ERROR,
        primary = appearance.theme.palette().primary,
        caption = scale(11.0),
        label = scale(13.0),
        body = scale(15.0),
        title = scale(18.0),
        headline = scale(24.0),
        display = scale(40.0),
        page_margin = PAGE_MARGIN,
    )
}

/// 运行时主题控制器：状态与 GTK 样式同步，窗口与设置窗共享同一实例。
#[derive(Clone)]
pub struct ThemeController {
    provider: gtk4::CssProvider,
    installed: Rc<Cell<bool>>,
    appearance: Rc<RefCell<Appearance>>,
}

impl ThemeController {
    pub fn new() -> Self {
        Self {
            provider: gtk4::CssProvider::new(),
            installed: Rc::new(Cell::new(false)),
            appearance: Rc::new(RefCell::new(Appearance::default())),
        }
    }

    /// 应用外观并同步 adw 明暗模式；Display 尚未就绪时保留下次安装机会。
    pub fn apply(&self, appearance: Appearance) {
        self.provider.load_from_string(&css(appearance));
        if !self.installed.get() {
            if let Some(display) = gdk::Display::default() {
                gtk4::style_context_add_provider_for_display(
                    &display,
                    &self.provider,
                    STYLE_PROVIDER_PRIORITY_APPLICATION,
                );
                self.installed.set(true);
            }
        }
        libadwaita::StyleManager::default().set_color_scheme(appearance.theme.color_scheme());
        *self.appearance.borrow_mut() = appearance;
    }

    pub fn current(&self) -> Appearance {
        *self.appearance.borrow()
    }
}

impl Default for ThemeController {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_contains_every_theme_palette() {
        for theme in Theme::ALL {
            let palette = theme.palette();
            let sheet = css(Appearance {
                theme,
                font_scale: FontScale::Normal,
            });
            for token in [
                palette.bg,
                palette.pane,
                palette.surface,
                palette.surface_hover,
                palette.sel,
                palette.border,
                palette.ink,
                palette.ink2,
                palette.ink3,
                palette.primary,
                palette.accent_soft,
                ANNO,
                SUCCESS,
                WARNING,
                ERROR,
            ] {
                assert!(sheet.contains(token), "{theme:?} 缺少令牌 {token}");
            }
        }
    }

    #[test]
    fn palette_values_match_frontend_spec() {
        assert_eq!(LIGHT_PALETTE.bg, "#f6f8fb");
        assert_eq!(LIGHT_PALETTE.ink, "#111827");
        assert_eq!(LIGHT_PALETTE.ink3, "#475569");
        assert_eq!(OCEAN_PALETTE.bg, "#0d1b1e");
        assert_eq!(OCEAN_PALETTE.surface, "#12262b");
        assert_eq!(OCEAN_PALETTE.ink2, "#d5eae6");
        assert_eq!(OCEAN_PALETTE.ink3, "#b0cfc9");
    }

    #[test]
    fn css_font_scale_multiplies_all_six_steps() {
        let sheet = css(Appearance {
            theme: Theme::Dark,
            font_scale: FontScale::Large,
        });
        for expected in ["13.75px", "16.25px", "18.75px", "22.5px", "30px", "50px"] {
            assert!(
                sheet.contains(expected),
                "font_scale 未缩放字号档 {expected}"
            );
        }
    }

    #[test]
    fn selection_mapping_is_closed_and_defaults_safe() {
        assert_eq!(FontScale::ALL.map(FontScale::value), [0.9, 1.0, 1.25, 1.5]);
        assert_eq!(
            FontScale::ALL.map(FontScale::label),
            ["90%", "100%", "125%", "150%"]
        );
        assert_eq!(Theme::ALL.map(Theme::label), ["深色", "浅色", "海洋"]);
        assert_eq!(
            Appearance::from_selection(2, 2),
            Appearance {
                theme: Theme::Ocean,
                font_scale: FontScale::Large
            }
        );
        assert_eq!(
            Appearance::from_selection(u32::MAX, u32::MAX),
            Appearance::default()
        );
    }

    #[test]
    fn css_uses_css_comments_only() {
        let sheet = css(Appearance::default());
        assert!(!sheet.contains("//"), "生成的 CSS 不得含 // 注释");
        assert!(sheet.contains("/* 焦点环"));
    }

    #[test]
    fn css_focus_ring_uses_current_primary() {
        for theme in Theme::ALL {
            let sheet = css(Appearance {
                theme,
                font_scale: FontScale::Normal,
            });
            assert!(sheet.contains(&format!("0 0 0 2px {}", theme.palette().primary)));
        }
    }
}
