//! 播放器页 **OSD 顶部控制栏**（⑯轮 · Q-P43；卷F4:36 规格）。
//!
//! 关键口径：
//! - **只落有能力元素 5 个**：返回 / 标题 / 音轨 / 字幕 / 更多；
//! - **无能力元素 3 个**（章节 / 画质 / 影院）→ 进「更多」菜单**置灰 + tooltip**
//!   （沿用卷F4:39 投屏置灰范式；**禁**造「点了没反应」的按钮）；
//! - **3s 自动隐藏** + **暂停/缓冲/错误时强制常显**（判据落 core `osd_topbar_visible`）；
//! - 隐藏时**只切可见性、不卸载控件**（禁丢状态）。

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation, Popover};

use super::types::{MediaPageContext, MediaRequest};

/// 顶部栏部件（供播放器页持有并更新状态）。
#[derive(Clone)]
pub struct PlayerTopbar {
    /// 顶部栏容器（页面内，**不占壳层 HeaderBar**——F5:122「HeaderBar 属壳级」）。
    pub container: GtkBox,
    /// 标题标签（结构化事件 `PlaybackTitle` 驱动；**禁**从 media_id 猜标题）。
    pub title_label: Label,
    /// 最近一次输入时刻（自动隐藏判据用；None=尚无输入）。
    pub last_input_at: Rc<Cell<Option<Instant>>>,
}

impl PlayerTopbar {
    /// ⑯轮（Q-P43）：记一次输入（键/鼠标/按钮）→ 刷新自动隐藏窗口。
    pub fn note_input(&self) {
        self.last_input_at.set(Some(Instant::now()));
    }

    /// ⑯轮（Q-P43）：按 core 判据刷新可见性（暂停/缓冲/错误 → **强制常显**）。
    pub fn refresh_visibility(&self, paused: bool, buffering: bool, error: bool) {
        let since = self.last_input_at.get().map(|at| at.elapsed());
        let visible = hermitix_core::router::osd_topbar_visible(since, paused, buffering, error);
        self.container.set_visible(visible);
    }

    /// ⑯轮（Q-P43）：设置标题（None/空白 → 「未在播放」，**禁**编造标题）。
    pub fn set_title(&self, title: Option<&str>) {
        self.title_label.set_text(&title_text(title));
    }
}

/// 标题回填文案（纯函数；None/空白 → 「未在播放」，**禁**编造标题）。
pub fn title_text(title: Option<&str>) -> String {
    title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("未在播放")
        .to_string()
}

/// 构建顶部控制栏（⑯轮 · Q-P43）。
pub fn build(context: &MediaPageContext) -> PlayerTopbar {
    let container = GtkBox::new(Orientation::Horizontal, 8);
    container.set_halign(Align::Start);

    // 返回（与 Esc 同义：回该域默认页 media.library；F5 §7.7）。
    let back_button = Button::with_label("返回");
    back_button.add_css_class("hermitix-btn-ghost");
    let navigate = context.navigate_slot.clone();
    back_button.connect_clicked(move |_| {
        if let Some(navigate) = navigate.borrow().clone() {
            navigate("media.library");
        }
    });
    container.append(&back_button);

    // 标题（结构化事件驱动）。
    let title_label = Label::new(Some("未在播放"));
    title_label.set_halign(Align::Start);
    title_label.set_hexpand(true);
    title_label.add_css_class("hermitix-caption");
    container.append(&title_label);

    // 音轨（能力已在：mpv `set aid`；与底部控制行同款简化切换）。
    let audio_button = Button::with_label("音轨");
    audio_button.add_css_class("hermitix-btn-ghost");
    let audio_request = context.on_request.clone();
    let audio_sender = context.events_sender.clone();
    audio_button.connect_clicked(move |_| {
        audio_request(MediaRequest::SetAudioTrack { aid: 1 }, audio_sender.clone());
    });
    container.append(&audio_button);

    // 字幕（㉘轮能力：mpv `set sub-visibility` / `cycle sub`）。
    let subtitle_button = Button::with_label("字幕");
    subtitle_button.add_css_class("hermitix-btn-ghost");
    let subtitle_request = context.on_request.clone();
    let subtitle_sender = context.events_sender.clone();
    subtitle_button.connect_clicked(move |_| {
        subtitle_request(MediaRequest::ToggleSubtitle, subtitle_sender.clone());
    });
    container.append(&subtitle_button);

    // 更多（Popover 菜单；无能力项**置灰 + tooltip**）。
    let more_button = Button::with_label("更多");
    more_button.add_css_class("hermitix-btn-ghost");
    let menu_box = GtkBox::new(Orientation::Vertical, 4);
    menu_box.set_margin_top(4);
    menu_box.set_margin_bottom(4);
    menu_box.set_margin_start(4);
    menu_box.set_margin_end(4);
    // 有能力项：跳过片头（mpv seek，能力已在）。
    let skip_button = Button::with_label("跳过片头");
    skip_button.set_halign(Align::Fill);
    let skip_request = context.on_request.clone();
    let skip_sender = context.events_sender.clone();
    skip_button.connect_clicked(move |_| {
        skip_request(MediaRequest::SkipIntro, skip_sender.clone());
    });
    menu_box.append(&skip_button);
    // **无能力项**：章节（服务端 chapters 端点缺失）/ 画质（无 mpv 画质命令面）/
    // 影院（MED-18 未落）→ **置灰 + tooltip**（禁造可点假按钮）。
    for (label, reason) in [
        ("章节", "章节列表待服务端端点（Q-P7）"),
        ("画质", "画质调节能力待落地（Q-P44）"),
        ("影院", "影院模式待落地（MED-18）"),
    ] {
        let item = Button::with_label(label);
        item.set_halign(Align::Fill);
        item.set_sensitive(false);
        item.set_tooltip_text(Some(reason));
        menu_box.append(&item);
    }
    let popover = Popover::builder().child(&menu_box).build();
    popover.set_parent(&more_button);
    more_button.connect_clicked(move |_| {
        popover.popup();
    });
    container.append(&more_button);

    PlayerTopbar {
        container,
        title_label,
        last_input_at: Rc::new(Cell::new(None)),
    }
}

#[cfg(test)]
mod tests {
    use super::title_text;

    /// ⑯轮（Q-P43）：标题回填（正例 + 反例：空白/None → 「未在播放」，禁编造标题）。
    #[test]
    fn title_text_falls_back_to_not_playing() {
        assert_eq!(title_text(Some("沙丘 3")), "沙丘 3");
        assert_eq!(title_text(None), "未在播放");
        assert_eq!(title_text(Some("   ")), "未在播放");
    }
}
