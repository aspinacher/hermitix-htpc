//! 皮肤系统（三套）：暗色/亮色/海雾。CSS 由色板生成，切换时重载 GtkCssProvider。
//! 类集合与 media 页面（分栏登录页 + 媒体库列表）对齐。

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

#[allow(dead_code)]  // input_border 预留（CSS 未引用）
struct Palette { bg: &'static str, pane: &'static str, card: &'static str, hover: &'static str,
    border: &'static str, ink: &'static str, ink2: &'static str, ink3: &'static str,
    accent_soft: &'static str, accent_btn: &'static str,
    input_bg: &'static str, input_border: &'static str, input_ink: &'static str }
const DARK: Palette = Palette { bg: "#0b1220", pane: "#0e1a33", card: "#131d33", hover: "#1a2740",
    border: "#1e293b", ink: "#ffffff", ink2: "#e2e8f0", ink3: "#c3cedd",
    accent_soft: "#7dd3fc", accent_btn: "#0ea5e9", input_bg: "#1a2740",
    input_border: "#26334d", input_ink: "#e8eaf0" };
const LIGHT: Palette = Palette { bg: "#f6f8fb", pane: "#eef3fa", card: "#ffffff", hover: "#eef2f8",
    border: "#d7dee8", ink: "#111827", ink2: "#334155", ink3: "#475569",
    accent_soft: "#0369a1", accent_btn: "#0284c7", input_bg: "#ffffff",
    input_border: "#cbd5e1", input_ink: "#1a2233" };
const OCEAN: Palette = Palette { bg: "#0d1b1e", pane: "#12262b", card: "#12262b", hover: "#173339",
    border: "#1e3a40", ink: "#ffffff", ink2: "#d5eae6", ink3: "#b0cfc9",
    accent_soft: "#7ef0d4", accent_btn: "#14b8a6", input_bg: "#173339",
    input_border: "#254a51", input_ink: "#e2f0ee" };

pub fn css_for_theme(t: Theme) -> String {
    let p = match t { Theme::Dark => DARK, Theme::Light => LIGHT, Theme::Ocean => OCEAN };
    format!(r#"
window {{ background: {bg}; color: {ink}; }}
label {{ color: {ink}; font-size: 14px; }}
button {{ color: {ink}; background: {card}; font-size: 15px; }}
button label {{ color: {ink}; }}
button:hover {{ background: {hover}; }}
entry {{ color: {input_ink}; font-size: 16px; padding: 11px 12px; min-height: 40px; background: {input_bg}; caret-color: {accent_btn}; }}
entry:focus {{ border-color: {accent_btn}; }}
headerbar {{ background: {card}; color: {ink}; }}
/* GTK4 节点名：GtkListBox=list，行=row（listbox/listboxrow 匹配不到节点，白底白字根因） */
list, row {{ background: {card}; color: {ink}; }}
row:hover {{ background: {hover}; }}
row:selected {{ background: {accent_btn}; color: #ffffff; }}
row:selected label {{ color: #ffffff; }}
row:selected .item-meta {{ color: rgba(255, 255, 255, 0.85); }}
flowbox {{ background: {card}; }}
flowboxchild {{ background: transparent; }}
.cover-placeholder {{ background: {input_bg}; border: 1px solid {border}; border-radius: 6px; }}
.cover-icon {{ font-size: 28px; opacity: 0.6; }}
.item-title {{ font-weight: 700; font-size: 15px; }}
.item-meta {{ font-size: 13px; color: {ink3}; }}
scrolledwindow, viewport {{ background-color: {card}; color: {ink}; }}
/* 登录页：全窗口左右分栏 */
.brand-pane {{ background: {pane}; }}
.brand-title {{ font-size: 40px; font-weight: 800; color: {accent_soft}; letter-spacing: 4px; }}
.brand-tag {{ font-size: 17px; color: {ink3}; margin-top: 14px; }}
.brand-feat {{ font-size: 15px; color: {ink2}; margin-top: 8px; }}
.form-pane {{ background: {bg}; }}
.form-title {{ font-size: 24px; font-weight: 700; color: {ink2}; }}
.field-label {{ font-size: 15px; color: {ink3}; margin-top: 16px; }}
.primary-btn {{ background: {accent_btn}; color: #ffffff; padding: 12px 20px; border-radius: 8px; font-size: 16px; font-weight: 700; margin-top: 20px; }}
button.primary-btn {{ background: {accent_btn}; color: #ffffff; }}
button.primary-btn label {{ color: #ffffff; font-weight: 700; }}
.status-label {{ font-size: 14px; color: {accent_soft}; margin-top: 12px; }}
.hint-label {{ font-size: 13px; color: {ink3}; }}
.app-title {{ font-size: 26px; font-weight: 700; color: {accent_soft}; }}
/* 弹出菜单（账号）：跟随主题 */
popover > contents {{ background-color: {card}; border: 1px solid {border}; border-radius: 10px; padding: 4px; }}
popover > contents label {{ color: {ink}; }}
popover > contents list {{ background: transparent; }}
.hv-menu {{ background: transparent; }}
.hv-menu row {{ background: transparent; border-radius: 6px; }}
.hv-menu row:hover {{ background: {hover}; }}
.hv-menu row label {{ color: {ink}; font-size: 14px; }}
"#, bg = p.bg, pane = p.pane, card = p.card, hover = p.hover,
        ink = p.ink, ink2 = p.ink2, ink3 = p.ink3, accent_soft = p.accent_soft,
        accent_btn = p.accent_btn, input_bg = p.input_bg,
        input_ink = p.input_ink, border = p.border)
}

/// 应用主题：重载 provider（remove+add 组合保证覆盖旧样式）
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
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("no display"),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 100,
    );
}
