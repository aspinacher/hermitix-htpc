//! 设计令牌单一事实源（05-前端实现详设 §5.1）。
//!
//! 三源合一：壳层 CSS、域页面样式、未来设置面板取值一律回本表；色值与
//! 服务端 web 控制台（05 §5.1 Dark 列）同源，保证两客户端观感一致。
//! 字号六档基值 × font_scale 乘法缩放（GTK4 无全局 font-scale API，经 CSS
//! 生成时计算）；本骨架先落 Dark 默认主题，Light/Ocean 随主题切换批次补齐。

use gtk4::gdk;
use gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION;

/// Dark 主题结构色（§5.1 色彩-结构行）。
pub const BG: &str = "#0b1220";
pub const PANE: &str = "#0e1a33";
pub const SURFACE: &str = "#131d33";
pub const SURFACE_HOVER: &str = "#1a2740";
pub const SEL: &str = "#16283f";
pub const BORDER: &str = "#1e293b";

/// Dark 主题三级文字（正文对比 ≥4.5:1）。
pub const INK: &str = "#ffffff";
pub const INK2: &str = "#e2e8f0";
pub const INK3: &str = "#c3cedd";

/// 强调色（anno 为域专用常量，不随主题）。
pub const PRIMARY: &str = "#0ea5e9";
pub const ACCENT_SOFT: &str = "#7dd3fc";
pub const ANNO: &str = "#ffd27d";

/// 语义色（三主题同值）。
pub const SUCCESS: &str = "#22c55e";
pub const WARNING: &str = "#f59e0b";
pub const ERROR: &str = "#ef4444";

/// 布局常量（§5.1 间距行：pageMargin24 / toolbar48 / sidebar240 / header64 / footer32）。
pub const PAGE_MARGIN: i32 = 24;
pub const SIDEBAR_WIDTH: i32 = 240;
pub const HEADER_HEIGHT: i32 = 64;
pub const STATUSBAR_HEIGHT: i32 = 32;

/// 生成壳层 CSS（font_scale ∈ §5.1 四旋钮 0.9/1.0/1.25/1.5；乘法缩放全字号档）。
pub fn css(font_scale: f32) -> String {
    let scale = |base: f32| format!("{}px", base * font_scale);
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
         button.hermitix-btn {{ background-color: {primary}; color: {ink}; border-radius: 8px; padding: 8px 20px; font-size: {label}; font-weight: 600; }}\n\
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
        bg = BG,
        pane = PANE,
        surface = SURFACE,
        surface_hover = SURFACE_HOVER,
        sel = SEL,
        border = BORDER,
        ink = INK,
        ink2 = INK2,
        ink3 = INK3,
        accent_soft = ACCENT_SOFT,
        anno = ANNO,
        success = SUCCESS,
        warning = WARNING,
        error = ERROR,
        primary = PRIMARY,
        caption = scale(11.0),
        label = scale(13.0),
        body = scale(15.0),
        title = scale(18.0),
        headline = scale(24.0),
        display = scale(40.0),
        page_margin = PAGE_MARGIN,
    )
}

/// 将 CSS 挂到默认 Display（幂等：多次调用以同优先级覆盖，后到者生效）。
pub fn install(font_scale: f32) {
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(&css(font_scale));
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_contains_all_dark_tokens() {
        let sheet = css(1.0);
        for token in [
            BG,
            PANE,
            SURFACE,
            SURFACE_HOVER,
            SEL,
            BORDER,
            INK,
            INK2,
            INK3,
            PRIMARY,
            ACCENT_SOFT,
            ANNO,
            SUCCESS,
            WARNING,
            ERROR,
        ] {
            assert!(sheet.contains(token), "缺少令牌 {token}");
        }
    }

    #[test]
    fn css_font_scale_multiplies_all_six_steps() {
        // §5.1：font_scale 乘法缩放全字号档（六档基值 11/13/15/18/24/40）。
        let sheet = css(1.25);
        for expected in ["13.75px", "16.25px", "18.75px", "22.5px", "30px", "50px"] {
            assert!(
                sheet.contains(expected),
                "font_scale 未缩放字号档 {expected}"
            );
        }
    }

    #[test]
    fn css_uses_css_comments_only() {
        // GTK CSS 解析器不接受 // 注释（冒烟运行曾出现 4 处 Theme parser error）。
        let sheet = css(1.0);
        assert!(!sheet.contains("//"), "生成的 CSS 不得含 // 注释");
        assert!(sheet.contains("/* 焦点环"));
    }

    #[test]
    fn css_focus_ring_uses_primary() {
        assert!(css(1.0).contains(&format!("0 0 0 2px {PRIMARY}")));
    }
}
