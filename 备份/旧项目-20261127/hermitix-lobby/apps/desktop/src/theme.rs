//! 皮肤系统（三套）：暗色/亮色/海雾。对齐 media 参考实现的 Palette 色板；
//! lobby 为 adw 原生样式——实现=StyleManager 强制明暗 + 应用级色板 CSS 叠加。
//! 主题偏好持久化：%APPDATA%/hermitix-lobby/theme.txt（与 hermit.db 同目录）。
use gtk::gdk;
use libadwaita as adw;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme { Dark, Light, Ocean }

impl Theme {
    pub fn from_str(s: &str) -> Theme {
        match s { "light" => Theme::Light, "ocean" => Theme::Ocean, _ => Theme::Dark }
    }
    pub fn as_str(&self) -> &'static str {
        match self { Theme::Dark => "dark", Theme::Light => "light", Theme::Ocean => "ocean" }
    }
    pub fn label(&self) -> &'static str {
        match self { Theme::Dark => "暗色", Theme::Light => "亮色", Theme::Ocean => "海雾" }
    }
    pub fn next(&self) -> Theme {
        match self { Theme::Dark => Theme::Light, Theme::Light => Theme::Ocean, Theme::Ocean => Theme::Dark }
    }
}

#[allow(dead_code)]
struct Palette { bg: &'static str, pane: &'static str, card: &'static str, hover: &'static str,
    border: &'static str, ink: &'static str, ink2: &'static str, ink3: &'static str,
    accent_soft: &'static str, accent_btn: &'static str,
    input_bg: &'static str, input_border: &'static str, input_ink: &'static str }
// 色板与 media/theme.rs 完全一致（B5 拉齐口径）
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

/// 应用皮肤：StyleManager 强制明暗（adw 内建组件跟随）+ 应用级色板 CSS 叠加。
pub fn apply_theme(t: Theme) {
    let sm = adw::StyleManager::default();
    match t {
        Theme::Dark | Theme::Ocean => sm.set_color_scheme(adw::ColorScheme::ForceDark),
        Theme::Light => sm.set_color_scheme(adw::ColorScheme::ForceLight),
    }
    let p = match t { Theme::Dark => DARK, Theme::Light => LIGHT, Theme::Ocean => OCEAN };
    let css = gtk::CssProvider::new();
    css.load_from_data(&css_for_theme(p));
    if let Some(d) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &d,
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 100,
        );
    }
}

fn css_for_theme(p: Palette) -> String {
    let base = r##"
/* B5 palette overlay - aligned with media reference */
window { background: @bg@; color: @ink@; }
entry { background: @input_bg@; color: @input_ink@; caret-color: @accent_btn@; }
entry:focus { border-color: @accent_btn@; }
textview text { background: @input_bg@; color: @input_ink@; }
link { color: @accent_soft@; }
.accent-ink { color: @accent_soft@; }
"##;
    base
        .replace("@bg@", p.bg)
        .replace("@ink@", p.ink)
        .replace("@input_bg@", p.input_bg)
        .replace("@input_ink@", p.input_ink)
        .replace("@accent_btn@", p.accent_btn)
        .replace("@accent_soft@", p.accent_soft)
}

/// 主题偏好持久化：%APPDATA%/hermitix-lobby/theme.txt（与 hermit.db/client.log 同目录）。
fn theme_path() -> std::path::PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| String::from("."));
    std::path::Path::new(&base).join("hermitix-lobby").join("theme.txt")
}

pub fn load_theme() -> Theme {
    std::fs::read_to_string(theme_path()).ok()
        .map(|s| Theme::from_str(s.trim()))
        .unwrap_or(Theme::Dark)
}

pub fn save_theme(t: Theme) {
    let p = theme_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&p, t.as_str());
}
