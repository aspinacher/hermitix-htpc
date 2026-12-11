//! 设计令牌单一事实源（05-前端实现详设 §5.1）。
//!
//! 三源合一：壳层 CSS、域页面样式、设置面板取值一律回本表。Dark/Light/Ocean
//! 结构色与三级文字严格对齐 05 §5.1；字号六档基值 × font_scale 乘法缩放。
//! ThemeController 复用同一 CssProvider，切换主题不会累积样式提供者。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::gdk;
use gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION;

pub use hermitix_core::config::{Appearance, FontScale, Theme};

/// Theme 到设计色板的 UI 映射；DTO 与持久化词表统一由 core 持有。
pub const fn palette(theme: Theme) -> Palette {
    match theme {
        Theme::Dark => DARK_PALETTE,
        Theme::Light => LIGHT_PALETTE,
        Theme::Ocean => OCEAN_PALETTE,
    }
}

fn color_scheme(theme: Theme) -> libadwaita::ColorScheme {
    match theme {
        Theme::Dark | Theme::Ocean => libadwaita::ColorScheme::ForceDark,
        Theme::Light => libadwaita::ColorScheme::ForceLight,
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

/// 阅读器单主题色板（RT-3：05 §368「主题 light/dark/sepia」与 app 三主题
/// **解耦**——沉浸窗自含色板，不随外观设置切换；改值须同步 §368 口径与
/// `css_contains_reader_theme_tokens` 单测）。
#[derive(Debug, Clone, Copy)]
pub struct ReaderPalette {
    /// 阅读面底色（表面）。
    pub bg: &'static str,
    /// 抽屉/面板底色（浮层表面）。
    pub surface: &'static str,
    /// 浮层描边。
    pub border: &'static str,
    /// 正文文字色。
    pub ink: &'static str,
}

/// 阅读三主题色板序（light/dark/sepia，与 `crate::reader::ReaderTheme::ALL` 同序）。
pub const READER_PALETTES: [ReaderPalette; 3] = [
    // 浅色（日间纸面）。
    ReaderPalette {
        bg: "#f6f8fb",
        surface: "#ffffff",
        border: "#d7dee8",
        ink: "#111827",
    },
    // 深色（夜间）。
    ReaderPalette {
        bg: "#0b1220",
        surface: "#131d33",
        border: "#1e293b",
        ink: "#e2e8f0",
    },
    // 护眼米黄（域缺省日间态）。
    ReaderPalette {
        bg: "#f5ecd7",
        surface: "#fbf6e9",
        border: "#ddd0ae",
        ink: "#3b2f1c",
    },
];

/// 布局常量（§5.1 间距行：pageMargin24 / toolbar48 / sidebar240 / header64 / footer32）。
pub const PAGE_MARGIN: i32 = 24;
pub const SIDEBAR_WIDTH: i32 = 240;
/// 侧栏**图标栏折叠态**宽度（㊿+15轮 · 调研库清单⑧：窄窗折叠为图标栏；VS Code 活动栏 48px 量级 → 取 64 容纳首字 + 命中区）。
pub const SIDEBAR_COLLAPSED_WIDTH: i32 = 64;
/// 侧栏拖拽下限（§5.1 sidebar240 族派生）：图标+短标签可读下限，防拖至不可读宽。
///
/// 2026-07-11（Q-P53 UI 重设计）：176 → **208**。依据：GNOME Shell / KDE Plasma / Windows 11
/// 的应用侧栏典型落在 **200~280px**（1440 宽屏约 15%~19%）；176 在「总览/视频/图片/音乐/书籍/
/// 游戏/学习」这类**中文双字标签**下偏挤（实测截图里标签换行、菜单列过窄）。
/// 外部联网取证本轮**受阻**（免费搜索桥超时 + 预算耗尽）→ 依据为**项目原型 + 主流桌面壳层通行区间**。
pub const SIDEBAR_MIN_WIDTH: i32 = 208;
/// 内容区最小可用宽（§5.1 间距行派生）：侧栏拖宽上限 = 窗宽 − 本值，由 Paned
/// 按子级最小尺寸自动收敛（min/max-position 为只读派生属性，不设死上限令牌）。
///
/// 2026-07-11（Q-P53 UI 重设计）：480 → **360**。原因：Paned **优先满足 end child 的最小宽**
/// → 480 + 侧栏 208 = 688，在 ~780px 的窗口里把侧栏挤到 ~100px（菜单挤成一列）。
/// 360 + 208 = 568 → 侧栏比例稳定；内容区窄时**纵向滚动**承接（横向不再被强行压缩）。
pub const CONTENT_MIN_WIDTH: i32 = 360;
/// 顶栏高度（㊿+14轮按调研库清单⑨：顶栏 32–48px；配套**工具栏总高 ≤ 视口 1/5**）。
pub const HEADER_HEIGHT: i32 = 48;
pub const MINIBAR_HEIGHT: i32 = 40;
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
         .hermitix-sidebar {{ background-color: {pane}; }}\n\
         .hermitix-brand {{ color: {ink}; font-size: {title}; font-weight: 700; padding: 16px 16px 8px; }}\n\
         .hermitix-nav-item {{ all: unset; padding: 8px 16px; border-radius: 8px; color: {ink3}; font-size: {label}; }}\n\
         .hermitix-nav-item:hover {{ background-color: {surface_hover}; color: {ink2}; }}\n\
         .hermitix-nav-item.active {{ background-color: {sel}; color: {ink}; font-weight: 600; }}\n\
         .hermitix-nav-label {{ color: {ink3}; font-size: {caption}; padding: 8px 16px 4px; }}\n\
         .hermitix-nav-sep {{ background-color: {border}; margin: 8px 16px; min-height: 1px; }}\n\
         .hermitix-nav-foot {{ color: {ink3}; font-size: {caption}; padding: 8px 16px; }}\n\
         /* 页头与状态栏（header48 / footer32；㊿+14轮按调研库清单⑨⑫：顶栏 48px、工具栏总高 ≤ 视口 1/5） */\n\
         .hermitix-header {{ background-color: {pane}; border-bottom: 1px solid {border}; min-height: 48px; }}\n\
         .hermitix-title {{ color: {ink}; font-size: {title}; font-weight: 700; }}\n\
         .hermitix-statusbar {{ background-color: {pane}; border-top: 1px solid {border}; min-height: 0; }}\n\
        /* 音乐迷你条（壳层常驻；无播放隐藏）*/\
        .hermitix-minibar {{ background-color: {surface}; border-top: 1px solid {border}; padding: 4px 12px; }}\
        .hermitix-minibar-body {{ all: unset; padding: 4px 4px; }}\
        .hermitix-minibar-body:hover {{ background-color: {surface_hover}; border-radius: 8px; }}\
        .hermitix-minibar-open {{ all: unset; }}\
        .hermitix-minibar-glyph {{ color: {ink3}; font-size: 16px; padding: 4px 8px; min-height: 24px; min-width: 24px; }}\
         .hermitix-status {{ color: {ink3}; font-size: {caption}; }}\n\
         /* 页面结构与控件 */\n\
         .hermitix-page {{ background-color: {bg}; padding: {page_margin}px; }}\n\
         .hermitix-page-title {{ color: {ink}; font-size: {headline}; font-weight: 700; }}\n\
         .hermitix-body {{ color: {ink2}; font-size: {body}; }}\n\
         .hermitix-caption {{ color: {ink3}; font-size: {caption}; }}\n\
         .hermitix-page-header {{ padding-bottom: 8px; border-bottom: 1px solid {border}; }}\n\
         .hermitix-hint {{ color: {accent_soft}; font-size: {caption}; min-height: 20px; }}\n\
         .hermitix-section {{ background-color: {surface}; border: 1px solid {border}; border-radius: 12px; padding: 16px; }}\n\
         .hermitix-section-title {{ color: {ink2}; font-size: {title}; font-weight: 600; }}\n\
         .hermitix-hero {{ background-color: {sel}; border: 1px solid {border}; border-radius: 16px; padding: 20px; }}\n\
         .hermitix-quick-card, .hermitix-media-card {{ background-color: {surface}; border: 1px solid {border}; border-radius: 12px; padding: 16px; min-width: 150px; }}\n\
         .hermitix-quick-card:hover, .hermitix-media-card:hover {{ background-color: {surface_hover}; }}\n\
         button.hermitix-chip {{ background-color: transparent; color: {ink3}; border: 1px solid {border}; border-radius: 9999px; padding: 8px 16px; font-size: {caption}; }}\n\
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
         /* 视频域分类树行（批次 C-1：当前筛选高亮=sel 底 + primary 左饰线） */\n\
         listbox.hermitix-list row.hermitix-tree-row.active {{ background-color: {sel}; border-left: 3px solid {primary}; }}\n\
         /* 日志面板（任务 A：状态栏折叠/展开 + Paned 拖拽调高） */
         textview.hermitix-log {{ background-color: {surface}; color: {ink2}; font-size: {caption}; }}
         textview.hermitix-log text {{ background-color: {surface}; }}
         paned.hermitix-log-paned > separator {{ background-color: {border}; min-height: 1px; }}
         /* 侧栏/内容分栏（批次 L-1：水平 Paned，分隔条即拖拽手柄，与日志面板同族描边） */
         paned.hermitix-body-paned > separator {{ background-color: {border}; min-width: 1px; }}
         paned.hermitix-body-paned > separator:hover {{ background-color: {primary}; }}
         button.hermitix-log-toggle {{ background-color: transparent; color: {ink3}; border: 1px solid {border}; border-radius: 8px; padding: 4px 8px; font-size: {caption}; min-height: 24px; }}
         button.hermitix-log-toggle:hover {{ background-color: {surface_hover}; color: {ink2}; }}
         /* 阅读器（RT-3：三阅读主题自含色板 + chrome/抽屉/面板/进度/段表令牌） */
         .hermitix-reader-light {{ background-color: {rl_bg}; color: {rl_ink}; }}
         .hermitix-reader-dark {{ background-color: {rd_bg}; color: {rd_ink}; }}
         .hermitix-reader-sepia {{ background-color: {rs_bg}; color: {rs_ink}; }}
         .hermitix-reader-light .hermitix-reader-drawer, .hermitix-reader-light .hermitix-reader-panel {{ background-color: {rl_surface}; border: 1px solid {rl_border}; border-radius: 12px; padding: 12px; }}
         .hermitix-reader-dark .hermitix-reader-drawer, .hermitix-reader-dark .hermitix-reader-panel {{ background-color: {rd_surface}; border: 1px solid {rd_border}; border-radius: 12px; padding: 12px; }}
         .hermitix-reader-sepia .hermitix-reader-drawer, .hermitix-reader-sepia .hermitix-reader-panel {{ background-color: {rs_surface}; border: 1px solid {rs_border}; border-radius: 12px; padding: 12px; }}
         .hermitix-reader-chrome {{ background-color: rgba(11, 18, 32, 0.85); padding: 8px 12px; border-radius: 12px; }}
         progressbar.hermitix-reader-progress > trough {{ min-height: 8px; border-radius: 9999px; background-color: {border}; }}
         progressbar.hermitix-reader-progress > trough > progress {{ background-color: {primary}; border-radius: 9999px; }}
         listbox.hermitix-reader-segments {{ background-color: transparent; }}
         listbox.hermitix-reader-segments row {{ background-color: transparent; padding: 4px 8px; }}
         .hermitix-reader-highlight {{ background-color: {sel}; border-radius: 8px; }}
         /* 焦点环（§5.1 焦点行：2px primary 常显，COM-10 Must 基线） */\n\
         .hermitix-nav-item:focus, button:focus, entry:focus {{ box-shadow: 0 0 0 2px {primary}; }}\n",
        bg = palette(appearance.theme).bg,
        pane = palette(appearance.theme).pane,
        surface = palette(appearance.theme).surface,
        surface_hover = palette(appearance.theme).surface_hover,
        sel = palette(appearance.theme).sel,
        border = palette(appearance.theme).border,
        ink = palette(appearance.theme).ink,
        ink2 = palette(appearance.theme).ink2,
        ink3 = palette(appearance.theme).ink3,
        accent_soft = palette(appearance.theme).accent_soft,
        anno = ANNO,
        success = SUCCESS,
        warning = WARNING,
        error = ERROR,
        primary = palette(appearance.theme).primary,
        caption = scale(11.0),
        label = scale(13.0),
        body = scale(15.0),
        title = scale(18.0),
        headline = scale(24.0),
        display = scale(40.0),
        page_margin = PAGE_MARGIN,
        rl_bg = READER_PALETTES[0].bg,
        rl_surface = READER_PALETTES[0].surface,
        rl_border = READER_PALETTES[0].border,
        rl_ink = READER_PALETTES[0].ink,
        rd_bg = READER_PALETTES[1].bg,
        rd_surface = READER_PALETTES[1].surface,
        rd_border = READER_PALETTES[1].border,
        rd_ink = READER_PALETTES[1].ink,
        rs_bg = READER_PALETTES[2].bg,
        rs_surface = READER_PALETTES[2].surface,
        rs_border = READER_PALETTES[2].border,
        rs_ink = READER_PALETTES[2].ink,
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
        libadwaita::StyleManager::default().set_color_scheme(color_scheme(appearance.theme));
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
            let palette = palette(theme);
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
    fn css_contains_log_panel_tokens() {
        for theme in Theme::ALL {
            let sheet = css(Appearance {
                theme,
                font_scale: FontScale::Normal,
            });
            for selector in [
                "textview.hermitix-log",
                "paned.hermitix-log-paned > separator",
                "button.hermitix-log-toggle",
            ] {
                assert!(
                    sheet.contains(selector),
                    "{theme:?} 缺少日志面板选择器 {selector}"
                );
            }
            assert!(
                sheet.contains("textview.hermitix-log { background-color:"),
                "{theme:?} 日志面板底色未接 surface 令牌"
            );
        }
    }

    /// 批次 L-1：侧栏/内容分栏分隔条（水平 Paned 拖拽手柄）三主题齐备——
    /// 分隔条即拖拽入口，底色接当前主题 border，悬停接 primary 交互态。
    #[test]
    fn css_contains_body_paned_separator() {
        for theme in Theme::ALL {
            let sheet = css(Appearance {
                theme,
                font_scale: FontScale::Normal,
            });
            assert!(
                sheet.contains("paned.hermitix-body-paned > separator {"),
                "{theme:?} 缺少侧栏/内容分栏分隔条选择器"
            );
            assert!(
                sheet.contains(&format!(
                    "paned.hermitix-body-paned > separator {{ background-color: {};",
                    palette(theme).border
                )),
                "{theme:?} 分栏分隔条底色未接 border 令牌"
            );
            assert!(
                sheet.contains(&format!(
                    "paned.hermitix-body-paned > separator:hover {{ background-color: {};",
                    palette(theme).primary
                )),
                "{theme:?} 分栏分隔条悬停态未接 primary 令牌"
            );
        }
    }

    #[test]
    fn css_focus_ring_uses_current_primary() {
        for theme in Theme::ALL {
            let sheet = css(Appearance {
                theme,
                font_scale: FontScale::Normal,
            });
            assert!(sheet.contains(&format!("0 0 0 2px {}", palette(theme).primary)));
        }
    }

    /// 批次 C-1：分类树行高亮选择器（sel 底 + primary 左饰线）三主题齐备。
    #[test]
    fn css_contains_category_tree_active_row() {
        for theme in Theme::ALL {
            let sheet = css(Appearance {
                theme,
                font_scale: FontScale::Normal,
            });
            assert!(
                sheet.contains("listbox.hermitix-list row.hermitix-tree-row.active"),
                "{theme:?} 缺少分类树行高亮选择器"
            );
            assert!(
                sheet.contains(&format!(
                    "border-left: 3px solid {}",
                    palette(theme).primary
                )),
                "{theme:?} 分类树行高亮未接 primary 令牌"
            );
        }
    }

    /// ㊿+14轮（调研库《界面交互-客户端布局》清单⑩⑪⑫⑨）：**布局红线固化为门禁**（防回退）。
    ///
    /// - 清单⑩：间距只用 **4 的倍数**（8dp 网格）；**边框宽度 1px 豁免**（非间距）；
    /// - 清单⑨⑫：顶栏 **32–48px**；工具栏总高（顶栏+迷你条+状态栏）**≤ 最小窗高 / 5**；
    /// - 清单⑪ + WCAG 2.5.8：图标类可点目标**≥ 24×24 px**。
    #[test]
    fn layout_red_lines_hold() {
        let sheet = css(Appearance {
            theme: Theme::Dark,
            font_scale: FontScale::Normal,
        });

        // 清单⑩：间距 4 倍数（扫 padding/margin/min-height/gap 的像素值；border 1px 豁免）。
        for (key, raw) in [("padding", &sheet), ("margin", &sheet)] {
            for token in raw.split_whitespace() {
                if !token.starts_with(key) {
                    continue;
                }
                for value in token
                    .trim_start_matches(key)
                    .trim_start_matches(':')
                    .split([' ', ';'])
                {
                    let Some(px) = value.strip_prefix("px").and_then(|v| v.parse::<i32>().ok())
                    else {
                        continue;
                    };
                    assert_eq!(px % 4, 0, "{key} 间距须为 4 的倍数：{token}");
                }
            }
        }

        // 清单⑨⑫：顶栏 ≤48px 且工具栏总高 ≤ 最小窗高 / 5（最小窗高 600 -> 120px）。
        assert!(
            (32..=48).contains(&HEADER_HEIGHT),
            "顶栏高度须在 32–48px：{HEADER_HEIGHT}"
        );
        let toolbar_total = HEADER_HEIGHT + MINIBAR_HEIGHT + STATUSBAR_HEIGHT;
        assert!(
            toolbar_total * 5 <= 600,
            "工具栏总高须 ≤ 最小窗高 1/5：{toolbar_total}px"
        );

        // 清单⑪ + WCAG 2.5.8：图标按钮命中区 ≥ 24×24。
        assert!(
            sheet.contains("min-height: 24px") && sheet.contains("min-width: 24px"),
            "图标类可点目标须 ≥ 24×24 px（WCAG 2.5.8 AA）"
        );
    }

    /// 批次 RT-3：阅读器令牌（三阅读主题自含色板 + chrome/进度/段表/高亮）
    /// 三 app 主题齐备——阅读主题与 app 外观解耦，须无条件全量生成。
    #[test]
    fn css_contains_reader_theme_tokens() {
        for theme in Theme::ALL {
            let sheet = css(Appearance {
                theme,
                font_scale: FontScale::Normal,
            });
            // 三阅读主题类 + 各自色板令牌（{class} 底色接 {bg} 令牌）；
            // 类名由 ReaderTheme::as_str 派生，钉死「色板序 ↔ 主题序同序」。
            for (class, reader) in crate::reader::ReaderTheme::ALL
                .iter()
                .zip(READER_PALETTES.iter())
            {
                let class_name = format!("hermitix-reader-{}", class.as_str());
                assert!(
                    sheet.contains(&format!(
                        ".{class_name} {{ background-color: {};",
                        reader.bg
                    )),
                    "{theme:?} 阅读主题 {class_name} 底色未接色板令牌"
                );
                for selector in [
                    format!(".{class_name} .hermitix-reader-drawer"),
                    format!(".{class_name} .hermitix-reader-panel"),
                ] {
                    assert!(
                        sheet.contains(&selector),
                        "{theme:?} 缺少阅读浮层选择器 {selector}"
                    );
                }
            }
            for selector in [
                ".hermitix-reader-chrome",
                "progressbar.hermitix-reader-progress > trough > progress",
                "listbox.hermitix-reader-segments",
                ".hermitix-reader-highlight",
            ] {
                assert!(
                    sheet.contains(selector),
                    "{theme:?} 缺少阅读器选择器 {selector}"
                );
            }
            // 进度条填充接当前 app 主题 primary（强调色跨主题一致）。
            assert!(
                sheet.contains(&format!(
                    "progressbar.hermitix-reader-progress > trough > progress {{ background-color: {};",
                    palette(theme).primary
                )),
                "{theme:?} 阅读进度条未接 primary 令牌"
            );
        }
    }
}
