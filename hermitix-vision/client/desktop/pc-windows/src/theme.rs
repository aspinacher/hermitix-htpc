//! 皮肤系统（三套）：暗色/亮色/海雾。CSS 由色板生成，切换时重载 GtkCssProvider。
//! 色板字段与设计系统 tokens 对齐（surface/border/ink 三级/accent/批注金色）。

use gtk4 as gtk;
use gtk::gdk;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme { Dark, Light, Ocean }

impl Theme {
    pub fn from_str(s: &str) -> Theme {
        match s { "light" => Theme::Light, "ocean" => Theme::Ocean, _ => Theme::Dark }
    }
    pub fn as_str(&self) -> &'static str {
        match self { Theme::Dark => "dark", Theme::Light => "light", Theme::Ocean => "ocean" }
    }
    pub fn label(&self) -> String {
        match self {
            Theme::Dark => crate::i18n::tr("theme_dark"),
            Theme::Light => crate::i18n::tr("theme_light"),
            Theme::Ocean => crate::i18n::tr("theme_ocean"),
        }
    }
    pub fn next(&self) -> Theme {
        match self { Theme::Dark => Theme::Light, Theme::Light => Theme::Ocean, Theme::Ocean => Theme::Dark }
    }
}

struct Palette { bg: &'static str, pane_bg: &'static str, card: &'static str, hover: &'static str, sel: &'static str,
    border: &'static str, ink: &'static str, ink2: &'static str, ink3: &'static str,
    accent_soft: &'static str, accent: &'static str, accent_btn: &'static str, input_bg: &'static str,
    input_border: &'static str, input_ink: &'static str, cell_bg: &'static str, name_ink: &'static str,
    count_ink: &'static str, key_border: &'static str }

const DARK: Palette = Palette { bg: "#0b1220", pane_bg: "#0e1a33", card: "#131d33", hover: "#1a2740", sel: "#16283f",
    border: "#1e293b", ink: "#ffffff", ink2: "#e2e8f0", ink3: "#c3cedd",
    accent_soft: "#7dd3fc", accent: "#38bdf8", accent_btn: "#0ea5e9", input_bg: "#1a2740",
    input_border: "#26334d", input_ink: "#e8eaf0", cell_bg: "#1a2740", name_ink: "#cbd5e1",
    count_ink: "#94a3b8", key_border: "#26334d" };
const LIGHT: Palette = Palette { bg: "#f6f8fb", pane_bg: "#eef3fa", card: "#ffffff", hover: "#eef2f8", sel: "#dbeafe",
    border: "#d7dee8", ink: "#111827", ink2: "#334155", ink3: "#475569",
    accent_soft: "#0369a1", accent: "#0284c7", accent_btn: "#0284c7", input_bg: "#ffffff",
    input_border: "#cbd5e1", input_ink: "#1a2233", cell_bg: "#eef2f8", name_ink: "#3b4657",
    count_ink: "#64748b", key_border: "#cbd5e1" };
const OCEAN: Palette = Palette { bg: "#0d1b1e", pane_bg: "#12262b", card: "#12262b", hover: "#173339", sel: "#1b4147",
    border: "#1e3a40", ink: "#ffffff", ink2: "#d5eae6", ink3: "#b0cfc9",
    accent_soft: "#7ef0d4", accent: "#2dd4bf", accent_btn: "#14b8a6", input_bg: "#173339",
    input_border: "#254a51", input_ink: "#e2f0ee", cell_bg: "#173339", name_ink: "#bcd8d3",
    count_ink: "#83a8a2", key_border: "#254a51" };

pub fn css_for_theme(t: Theme) -> String {
    let p = match t { Theme::Dark => DARK, Theme::Light => LIGHT, Theme::Ocean => OCEAN };
    format!(r#"
window {{ background: {bg}; }}
.login-card {{ background: {card}; border-radius: 16px; padding: 32px; }}
/* B1 分栏登录页 */
.brand-pane {{ background: {pane_bg}; }}
.brand-title {{ font-size: 40px; font-weight: 800; color: {accent_soft}; letter-spacing: 4px; }}
.brand-tag {{ font-size: 17px; color: {ink3}; margin-top: 14px; }}
.brand-feat {{ font-size: 15px; color: {ink2}; margin-top: 8px; }}
.form-pane {{ background: {bg}; }}
.form-title {{ font-size: 24px; font-weight: 700; color: {ink2}; }}
.field-label {{ font-size: 15px; color: {ink3}; margin-top: 16px; }}
entry {{ font-size: 16px; padding: 11px 12px; min-height: 40px; }}
.app-title {{ font-size: 28px; font-weight: 700; color: {accent_soft}; letter-spacing: 2px; }}
.app-sub {{ font-size: 13px; color: {ink3}; margin-bottom: 18px; }}
.field-label {{ font-size: 13px; color: {ink3}; margin-top: 10px; }}
.primary-btn {{ background: {accent_btn}; color: #ffffff; padding: 10px 18px; border-radius: 8px; font-weight: 600; }}
button.primary-btn {{ background: {accent_btn}; color: #ffffff; }}
button.primary-btn label {{ color: #ffffff; font-weight: 600; }}
.status-label {{ font-size: 13px; color: {accent_soft}; }}
.list-title {{ font-size: 13px; font-weight: 600; color: {ink3}; margin: 6px 2px; }}
.photo-name {{ font-size: 11px; color: {name_ink}; }}
.photo-anno {{ font-size: 11px; color: #ffd27d; }}
.side-row {{ padding: 4px 8px; color: {ink}; }}
label {{ color: {ink}; font-size: 14px; }}
button label {{ font-size: 14px; }}
.list-title {{ font-size: 14px; }}
.photo-name {{ font-size: 13px; }}
button {{ color: {ink}; background: {card}; }}
button label {{ color: {ink}; }}
button:hover {{ background: {hover}; }}
button.primary-btn {{ color: #ffffff; }}
listbox {{ background-color: {card}; color: {ink}; }}
.hv-side-list {{ background-color: {card}; }}
.hv-side-list row {{ background: {card}; color: {ink}; }}
.hv-side-list row:hover {{ background: {hover}; }}
.hv-side-list row label {{ color: {ink}; font-size: 14px; }}
.hv-side-list row.activatable:hover {{ background: {hover}; }}
scrolledwindow {{ background-color: {card}; color: {ink}; }}
viewport {{ background-color: {card}; }}
scrolledwindow > viewport {{ background-color: {card}; }}
flowbox {{ background-color: {bg}; color: {ink}; }}
flowboxchild {{ background-color: transparent; }}
listboxrow {{ background-color: {card}; color: {ink}; }}
listboxrow label {{ color: {ink}; }}
listboxrow:hover {{ background-color: {hover}; }}
entry {{ color: {input_ink}; }}
headerbar {{ background: {card}; color: {ink}; }}
window {{ color: {ink}; background-color: {bg}; }}
listbox, listboxrow {{ background: {card}; color: {ink}; }}
listboxrow:hover {{ background: {hover}; }}
entry, text {{ color: {input_ink}; background: {input_bg}; caret-color: {accent}; }}
entry:focus {{ border-color: {accent}; }}
topbar, .topbar, .viewer-bar {{ background: {card}; }}
.headerbar {{ background: {card}; color: {ink}; }}
.side-row:hover {{ background: {hover}; }}
.selected-row {{ background: {sel}; }}
.app-title-sm {{ font-size: 14px; font-weight: 700; color: {accent_soft}; letter-spacing: 1px; }}
.hv-status {{ background: {card}; padding: 2px 10px; }}
.hv-status label {{ font-size: 12px; color: {ink3}; }}
.thumb-ph {{ background: {cell_bg}; border: 1px dashed {key_border}; border-radius: 8px; }}
.thumb-ph label {{ font-size: 15px; font-weight: 600; color: {count_ink}; letter-spacing: 1px; }}
.hv-sep {{ background: {border}; min-height: 1px; }}
.hv-count {{ font-size: 12px; color: {count_ink}; }}
.hv-key {{ min-width: 18px; height: 18px; border: 1px solid {key_border}; border-radius: 4px; font-size: 11px; color: {ink3}; }}

.sel-on {{ background: {sel}; }}
.sel-on .sel-badge {{ background: {accent}; color: #ffffff; }}
.tag-chip {{ background: {cell_bg}; border: 1px solid {key_border}; border-radius: 10px; padding: 1px 7px; }}
.tag-chip label {{ font-size: 11px; color: {ink}; }}
.tag-chip:hover {{ background: {hover}; }}
.hv-cell {{ background: {cell_bg}; border-radius: 8px; }}
.hv-cell-name {{ font-size: 11px; color: {name_ink}; }}
.hv-input {{ background: {input_bg}; border: 1px solid {input_border}; border-radius: 8px; padding: 8px 10px; color: {input_ink}; font-size: 14px; }}
.hv-input:focus {{ border-color: {accent}; }}
.hv-input text {{ caret-color: {accent}; }}
.hv-secondary {{ color: {ink2}; }}
.topbar {{ background: {card}; padding: 8px 12px; }}
.viewer-bar {{ background: {card}; padding: 6px 12px; }}
.anno-box {{ background: rgba(255,210,125,0.88); color: #3a2f10; font-size: 11px; padding: 2px 4px; border-radius: 4px; }}
.anno-draft {{ border: 2px solid #ffd27d; background: rgba(255,210,125,0.15); }}
.hv-mark-dot {{ border-radius: 3px; background: {accent}; }}
.hv-search {{ flex: 0 1 240px; background: {input_bg}; border: 1px solid {input_border}; border-radius: 8px; padding: 7px 10px; color: {input_ink}; font-size: 13px; }}
.hv-search:focus {{ border-color: {accent}; }}

/* 弹出菜单（账号/视图/右键/筛选/目标分类）：跟随主题暗底，修复默认白底致菜单文字不可见 */
popover > contents {{ background-color: {card}; border: 1px solid {border}; border-radius: 10px; padding: 4px; box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5); }}
popover > contents arrow {{ background-color: {card}; border: 1px solid {border}; }}
popover > contents label {{ color: {ink}; }}
popover > contents list {{ background: transparent; }}
.hv-menu {{ background: transparent; }}
.hv-menu row {{ background: transparent; border-radius: 6px; }}
.hv-menu row:hover {{ background: {hover}; }}
.hv-menu row:active {{ background: {sel}; }}
.hv-menu row label {{ color: {ink}; font-size: 14px; }}
.hv-menu row:disabled label {{ color: {count_ink}; }}
/* 批量选择：卡片勾选态 + 角标 + 选择栏 */
.photo-card {{ border: 2px solid transparent; border-radius: 10px; padding: 4px; }}
.photo-card.sel-on {{ border-color: {accent}; background: {sel}; }}
.sel-badge {{ min-width: 22px; min-height: 22px; margin: 6px; border-radius: 11px; background: rgba(15, 23, 42, 0.6); border: 2px solid {count_ink}; font-size: 13px; font-weight: 700; }}
.sel-badge.sel-on {{ background: {accent_btn}; border-color: {accent_btn}; color: #ffffff; }}
.sel-bar {{ background: {card}; border-bottom: 1px solid {border}; padding: 6px 10px; }}
.sel-bar label {{ font-size: 13px; }}
.sel-bar button {{ margin-right: 4px; }}
"#, bg = p.bg, pane_bg = p.pane_bg, card = p.card, hover = p.hover, sel = p.sel, border = p.border,
        ink = p.ink, ink2 = p.ink2, ink3 = p.ink3, accent_soft = p.accent_soft,
        accent = p.accent, accent_btn = p.accent_btn, input_bg = p.input_bg,
        input_border = p.input_border, input_ink = p.input_ink, cell_bg = p.cell_bg,
        name_ink = p.name_ink, count_ink = p.count_ink, key_border = p.key_border)
}

/// 应用主题：重载 provider（同一 provider load 新内容即覆盖）
pub fn apply_theme(t: Theme) {
    let css = gtk::CssProvider::new();
    css.load_from_string(&css_for_theme(t));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("no display"),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 100,
    );
    gtk::style_context_remove_provider_for_display(
        &gdk::Display::default().expect("no display"),
        &css,
    );
    // 重新 add：load 后重新注册以触发重绘（remove+add 组合保证覆盖旧样式）
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("no display"),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 100,
    );
}
