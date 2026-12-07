//! 音乐迷你条（壳层常驻底栏；跨域不中断的播放态呈现 + 简易控制）。
//!
//! 设计纪律：
//! - 数据镜像只读：壳层 500ms 轮询音乐页 getter（now_playing_title/is_playing/last_position_text），
//!   不劫持音乐域事件流；无播放=整条隐藏，不占内容高度。
//! - 控制最小集：暂停/继续（按当前态切标签）+ 停止。上/下一曲未建域请求（MusicRequest 无
//!   Next/Prev 变体）——不造不存在的端点，红线遵守。
//! - 纯函数独立成节（状态文字/进度文字）供单测，不依赖 GTK。

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, Orientation};
use std::rc::Rc;

use crate::music::MusicRequest;

/// 迷你条状态（壳层轮询投影；无播放态=None 隐藏整条）。
#[derive(Debug, Clone, PartialEq)]
pub struct MiniBarState {
    /// 曲目标题（未解析回落 id；None=无播放）。
    pub title: Option<String>,
    /// 是否在播。
    pub playing: bool,
    /// 播放位置（ms）。
    pub position_ms: i64,
}

impl MiniBarState {
    /// 空态（无播放=隐藏）。
    pub fn idle() -> Self {
        Self {
            title: None,
            playing: false,
            position_ms: 0,
        }
    }

    /// 是否应显示（有曲目才显示；停止后 title=None 即隐藏）。
    pub fn visible(&self) -> bool {
        self.title.is_some()
    }
}

/// 状态文字（标题 + 播放/暂停标志；None=空态文案——调用方一般不渲染）。
pub fn mini_status_text(state: &MiniBarState) -> String {
    match (&state.title, state.playing) {
        (Some(title), true) => format!("{title} · 播放中"),
        (Some(title), false) => format!("{title} · 已暂停"),
        (None, _) => "未播放".to_string(),
    }
}

/// 进度文字（ms→ m:ss；负数按 0 兜底）。
pub fn mini_position_text(position_ms: i64) -> String {
    let total = if position_ms < 0 {
        0
    } else {
        position_ms / 1000
    };
    format!("{}:{:02}", total / 60, total % 60)
}

/// 迷你条控件（壳层常驻；无播放隐藏）。
#[derive(Clone)]
pub struct MiniBar {
    root: GtkBox,
    status: Label,
    position: Label,
    toggle: Button,
    stop: Button,
    /// 最近一次状态（防抖重渲；单测经 apply 后读回）。
    last: Rc<std::cell::RefCell<MiniBarState>>,
}

impl MiniBar {
    /// 构造（on_request=音乐域请求出口；on_open=点击条体导航到音乐页）。
    pub fn build(on_request: Rc<dyn Fn(MusicRequest)>, on_open: Rc<dyn Fn()>) -> Self {
        let root = GtkBox::new(Orientation::Horizontal, 8);
        root.add_css_class("hermitix-minibar");
        root.set_height_request(40);
        root.set_visible(false);

        // 条体（图标占位 + 状态文字 + 进度）：整体点击=跳到音乐页。
        let body = GtkBox::new(Orientation::Horizontal, 8);
        body.set_hexpand(true);
        body.add_css_class("hermitix-minibar-body");
        let glyph = Label::new(Some("♪"));
        glyph.add_css_class("hermitix-minibar-glyph");
        let status = Label::new(None);
        status.set_halign(Align::Start);
        status.add_css_class("hermitix-body");
        let position = Label::new(None);
        position.set_halign(Align::End);
        position.add_css_class("hermitix-caption");
        body.append(&glyph);
        body.append(&status);
        body.append(&position);
        let body_click = Button::new();
        body_click.set_child(Some(&body));
        body_click.add_css_class("hermitix-minibar-open");
        {
            let on_open = on_open.clone();
            body_click.connect_clicked(move |_| on_open());
        }
        root.append(&body_click);

        // 控制：暂停/继续 + 停止（最小集；无上一曲/下一曲域请求）。
        let toggle = Button::with_label("暂停");
        toggle.add_css_class("hermitix-btn-ghost");
        {
            let on_request = on_request.clone();
            {
                let on_request = on_request.clone();
                let toggle_for_label = toggle.clone();
                toggle.connect_clicked(move |_| {
                    // 标签即当前态（apply 随状态刷新）：暂停→PausePlayback；继续→ResumePlayback。
                    let label = toggle_for_label
                        .label()
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    if label == "暂停" {
                        on_request(MusicRequest::PausePlayback);
                    } else {
                        on_request(MusicRequest::ResumePlayback);
                    }
                });
            }
        }
        root.append(&toggle);

        let stop = Button::with_label("停止");
        stop.add_css_class("hermitix-btn-ghost");
        {
            let on_request = on_request.clone();
            stop.connect_clicked(move |_| on_request(MusicRequest::StopPlayback));
        }
        root.append(&stop);

        Self {
            root,
            status,
            position,
            toggle,
            stop,
            last: Rc::new(std::cell::RefCell::new(MiniBarState::idle())),
        }
    }

    /// 根控件（壳层装配用）。
    pub fn root(&self) -> &GtkBox {
        &self.root
    }

    /// 状态投影（供单测读回；生产由壳层轮询驱动）。
    pub fn state(&self) -> MiniBarState {
        self.last.borrow().clone()
    }

    /// 应用新状态（显隐 + 文案 + 按钮标签；同态不重渲）。
    pub fn apply(&self, state: &MiniBarState) {
        if *self.last.borrow() == *state {
            return;
        }
        *self.last.borrow_mut() = state.clone();
        self.root.set_visible(state.visible());
        self.status.set_text(&mini_status_text(state));
        self.position
            .set_text(&mini_position_text(state.position_ms));
        self.toggle
            .set_label(if state.playing { "暂停" } else { "继续" });
        self.stop.set_sensitive(state.visible());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_state_hidden() {
        let state = MiniBarState::idle();
        assert!(!state.visible());
    }

    #[test]
    fn playing_state_visible_with_title() {
        let state = MiniBarState {
            title: Some("夜曲".to_string()),
            playing: true,
            position_ms: 65_000,
        };
        assert!(state.visible());
        assert_eq!(mini_status_text(&state), "夜曲 · 播放中");
        assert_eq!(mini_position_text(state.position_ms), "1:05");
    }

    #[test]
    fn paused_state_label_and_negative_position_clamped() {
        let state = MiniBarState {
            title: Some("稻香".to_string()),
            playing: false,
            position_ms: -5,
        };
        assert_eq!(mini_status_text(&state), "稻香 · 已暂停");
        assert_eq!(mini_position_text(state.position_ms), "0:00");
    }
}
