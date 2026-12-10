#![allow(unused_imports)]
//! 媒体详情页（`media.detail`，⑭轮 · 原型 P7 · 05 §1.4 页面地图）。
//!
//! 范围：**只做元数据部分**（实体 + 刮削元数据）——
//! - 可做：海报占位 + 播放钮 + 标题 + 分级 tag + 画质 tag + 副标题行 + **剧情简介**卡；
//! - **不渲染**：四 Tab（剧集/版本/章节/书签）+ 收藏/标记 + 分享 ——
//!   **无服务端点或契约基线**（原型 P7:1318 自注；PUT /api/media/{id} 只认 title/category_id，
//!   契约盘点 MEDIA-24）→ **无数据源=假功能，禁渲染**（Q-P17 转服务端）。
//!
//! 纪律：
//! - **UI 零依赖 hermitix-media**：数据用 UI 自持结构 `MediaDetailData`（app 层转换）；
//! - **展示判据落 core 纯函数**（`media_meta_line` / `media_quality_tag` / `media_duration_text`），
//!   禁在 ui 层各写字符串拼装；
//! - 未知即 None → **不渲染该片段**（禁空串/「未知」占位）。

use std::cell::RefCell;
use std::rc::Rc;

use async_channel::Sender;
use gtk4::prelude::*;
use gtk4::{Align, Button, Label, Orientation};

use super::types::{BookmarkData, MediaDetailData, MediaEvent, MediaPageContext, MediaRequest};

/// 媒体详情页（`media.detail`）。
#[derive(Clone)]
pub struct DetailPage {
    /// 页根（入 media 域的域内栈）。
    pub(crate) page: gtk4::Box,
    /// 页头反馈行。
    pub(crate) hint: Label,
    /// 标题标签。
    pub(crate) title_label: Label,
    /// 分级 tag 行（容器；未知 → 空）。
    pub(crate) tags_row: gtk4::Box,
    /// 副标题行（年份 · 类型 · 时长 · 导演 · 主演）。
    pub(crate) meta_label: Label,
    /// 简介卡容器（**无简介 → 不渲染**）。
    pub(crate) overview_card: gtk4::Box,
    /// 简介正文。
    pub(crate) overview_label: Label,
    /// 播放钮。
    pub(crate) play_button: Button,
    /// ㊲轮（Q-P17d）：书签列表容器（位置型书签行）。
    pub(crate) bookmarks_box: gtk4::Box,
    /// 当前条目 id（播放钮用）。
    pub(crate) media_id: Rc<RefCell<Option<String>>>,
    /// 事件通道（app 侧回包）。
    pub(crate) events_sender: Sender<MediaEvent>,
    /// 共享请求通道（app 注入；与媒体库页**同一请求族**）。
    pub(crate) on_request: super::types::MediaRequestFn,
}

impl DetailPage {
    /// 构建详情页（context 提供共享请求通道）。
    pub fn build(context: &MediaPageContext) -> Self {
        let (page, hint) = crate::pages::page_header(
            "媒体详情",
            "media.detail · 元数据信息（剧集/版本/章节/书签待服务端端点）",
            &[],
        );

        // —— 左列：海报占位 + 播放钮 ——
        let left = gtk4::Box::new(Orientation::Vertical, 12);
        let poster = gtk4::Box::new(Orientation::Vertical, 0);
        poster.set_valign(Align::Center);
        poster.set_hexpand(false);
        poster.set_size_request(240, 360);
        poster.add_css_class("hermitix-player-stage");
        let poster_hint = Label::new(Some("海报占位"));
        poster_hint.add_css_class("hermitix-caption");
        poster.append(&poster_hint);
        let play_button = Button::with_label("播放");
        play_button.add_css_class("hermitix-btn-ghost");
        play_button.set_sensitive(false);
        left.append(&poster);
        left.append(&play_button);

        // —— 右列：标题 + tag + 副标题 + 简介 ——
        let right = gtk4::Box::new(Orientation::Vertical, 10);
        right.set_hexpand(true);
        let title_label = Label::new(Some("未加载"));
        title_label.set_halign(Align::Start);
        title_label.add_css_class("hermitix-body");
        let tags_row = gtk4::Box::new(Orientation::Horizontal, 8);
        let meta_label = Label::new(Some(""));
        meta_label.set_halign(Align::Start);
        meta_label.add_css_class("hermitix-caption");
        let overview_card = gtk4::Box::new(Orientation::Vertical, 8);
        overview_card.add_css_class("hermitix-card");
        let overview_title = Label::new(Some("剧情简介"));
        overview_title.set_halign(Align::Start);
        overview_title.add_css_class("hermitix-body");
        let overview_label = Label::new(Some(""));
        overview_label.set_halign(Align::Start);
        overview_label.set_wrap(true);
        overview_label.add_css_class("hermitix-caption");
        overview_card.append(&overview_title);
        overview_card.append(&overview_label);
        // 无简介 → **不渲染**简介卡（禁空卡）。
        overview_card.set_visible(false);
        right.append(&title_label);
        right.append(&tags_row);
        right.append(&meta_label);
        right.append(&overview_card);

        let columns = gtk4::Box::new(Orientation::Horizontal, 16);
        columns.append(&left);
        columns.append(&right);
        page.append(&columns);

        // —— ㊲轮（Q-P17d）：Tab 条 + 书签区 ——
        // 只渲染**有能力**的那项（书签 = 本地表已就绪）；剧集/版本/章节**置灰 + tooltip**
        // 「待服务端端点」（⑲轮范式：禁造可点假按钮）。
        let tabs_row = gtk4::Box::new(Orientation::Horizontal, 8);
        let bookmark_tab = Button::with_label("书签");
        bookmark_tab.add_css_class("hermitix-chip");
        bookmark_tab.set_sensitive(true);
        tabs_row.append(&bookmark_tab);
        for (label, tip) in [
            ("剧集", "待服务端端点（剧集列表契约与数据源未落）"),
            ("版本", "待服务端端点（版本列契约基线未定）"),
            ("章节", "待服务端端点（服务端章节数据源未落）"),
        ] {
            let tab = Button::with_label(label);
            tab.add_css_class("hermitix-chip");
            tab.set_sensitive(false);
            tab.set_tooltip_text(Some(tip));
            tabs_row.append(&tab);
        }
        page.append(&tabs_row);

        let bookmarks_box = gtk4::Box::new(Orientation::Vertical, 6);
        bookmarks_box.add_css_class("hermitix-card");
        page.append(&bookmarks_box);

        // ⑭轮：事件走 **context 共享通道**（同域多页广播）——详情页需收到
        // **别的页**（媒体库页）发起的 LoadDetail 的回包。
        let events_sender = context.events_sender.clone();
        let detail = Self {
            page,
            hint,
            title_label,
            tags_row,
            meta_label,
            overview_card,
            overview_label,
            play_button,
            bookmarks_box,
            media_id: Rc::new(RefCell::new(None)),
            events_sender,
            on_request: context.on_request.clone(),
        };
        detail.wire_play(context);
        // ⑭轮：订阅**共享事件通道**（同域多页广播；详情页收到媒体库页发起的
        // LoadDetail 回包 → 渲染）。
        detail.spawn_event_loop(context.events_receiver.clone());
        detail
    }

    /// 派发请求（经 context 共享通道；与媒体库页**同一请求族**）。
    pub(crate) fn request(&self, request: MediaRequest) {
        let (sender, receiver) = async_channel::unbounded();
        (self.on_request)(request, sender);
        let target = self.events_sender.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(event) = receiver.recv().await {
                let _ = target.send_blocking(event);
            }
        });
    }

    /// 接线：播放钮 → `Play` 请求（**复用**既有请求族，禁另立）。
    fn wire_play(&self, context: &MediaPageContext) {
        let for_play = self.clone();
        self.play_button.connect_clicked(move |_| {
            let Some(media_id) = for_play.media_id.borrow().clone() else {
                return;
            };
            for_play.request(MediaRequest::Play { media_id });
        });
        let _ = context;
    }

    /// 事件循环（app 回包 → 主线程渲染）。
    fn spawn_event_loop(&self, receiver: async_channel::Receiver<MediaEvent>) {
        let page = self.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(event) = receiver.recv().await {
                page.apply_event(event);
            }
        });
    }

    /// 渲染事件（页面只渲染，不做业务判断）。
    pub(crate) fn apply_event(&self, event: MediaEvent) {
        match event {
            MediaEvent::DetailLoaded { data } => self.render_detail(&data),
            // ㊲轮（Q-P17d）：书签列表（**仅渲染当前详情条目**的；其他条目的事件忽略）。
            MediaEvent::BookmarksLoaded {
                media_id,
                bookmarks,
            } => {
                let current = self.media_id.borrow().clone();
                if current.as_deref() == Some(media_id.as_str()) {
                    self.render_bookmarks(&media_id, &bookmarks);
                }
            }
            MediaEvent::Failed { request, message } => {
                self.hint.set_text(&format!("{request}失败：{message}"));
            }
            _ => {}
        }
    }

    /// 渲染详情（判据全落 core 纯函数；未知 → 不渲染该片段）。
    fn render_detail(&self, data: &MediaDetailData) {
        *self.media_id.borrow_mut() = Some(data.media_id.clone());
        self.title_label
            .set_text(data.title.as_deref().unwrap_or("未命名"));
        // tag 行：分级 + 画质（未知 → 不加 tag，禁「未知」占位）。
        while let Some(child) = self.tags_row.first_child() {
            self.tags_row.remove(&child);
        }
        if let Some(level) = data.rating_level {
            let tag = Label::new(Some(&rating_tag_text(level)));
            tag.add_css_class("hermitix-chip");
            self.tags_row.append(&tag);
        }
        if let Some(quality) = hermitix_core::router::media_quality_tag(data.width, data.height) {
            let tag = Label::new(Some(&quality));
            tag.add_css_class("hermitix-chip");
            self.tags_row.append(&tag);
        }
        // 副标题行：core 判据；全缺 → 空串 → 不渲染该行。
        let meta = hermitix_core::router::media_meta_line(
            data.release_date.as_deref(),
            data.genres.as_deref(),
            data.runtime_minutes,
            data.director.as_deref(),
            data.cast_names.as_deref(),
        );
        self.meta_label.set_text(&meta);
        self.meta_label.set_visible(!meta.is_empty());
        // 简介：无 → **不渲染**简介卡（禁空卡）。
        match data.overview.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(overview) => {
                self.overview_label.set_text(overview);
                self.overview_card.set_visible(true);
            }
            None => self.overview_card.set_visible(false),
        }
        self.play_button.set_sensitive(true);
        // ㊲轮（Q-P17d）：详情就绪 → 取该条目的位置型书签（**纯本地**；不经网络）。
        self.request(MediaRequest::LoadBookmarks {
            media_id: data.media_id.clone(),
        });
    }

    /// ㊲轮（Q-P17d）：渲染位置型书签列表（时间 + 标题 + 删除）。
    ///
    /// 空列表 → **不渲染**空卡（禁「暂无书签」占位块）；删除按钮带**条目 id + 书签 id**
    /// （禁在 app 侧猜「当前条目」）。
    fn render_bookmarks(&self, media_id: &str, bookmarks: &[BookmarkData]) {
        while let Some(child) = self.bookmarks_box.first_child() {
            self.bookmarks_box.remove(&child);
        }
        if bookmarks.is_empty() {
            return;
        }
        for item in bookmarks {
            let row = gtk4::Box::new(Orientation::Horizontal, 8);
            let text = Label::new(Some(&format!(
                "{} · {}",
                hermitix_core::router::bookmark_time_text(item.position_secs),
                hermitix_core::router::bookmark_title_text(item.title.as_deref())
            )));
            text.set_halign(Align::Start);
            text.set_hexpand(true);
            text.add_css_class("hermitix-body");
            let delete_button = Button::with_label("删除");
            delete_button.add_css_class("hermitix-btn-ghost");
            let for_delete = self.clone();
            let delete_media_id = media_id.to_string();
            let delete_id = item.id;
            delete_button.connect_clicked(move |_| {
                for_delete.request(MediaRequest::DeleteBookmark {
                    media_id: delete_media_id.clone(),
                    id: delete_id,
                });
            });
            row.append(&text);
            row.append(&delete_button);
            self.bookmarks_box.append(&row);
        }
    }
}

/// 分级 tag 文案（纯函数，可单测）：1=普通 / 2=青少年 / 3=成人。
/// 未知级别 → None（禁猜分级）。
pub fn rating_tag_text(level: i64) -> String {
    match level {
        1 => "普通".to_string(),
        2 => "青少年".to_string(),
        3 => "成人".to_string(),
        other => format!("分级 {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ⑭轮：分级 tag 文案（正例三档 + 反例：未知级别不编造已知档位）。
    #[test]
    fn rating_tag_text_covers_three_levels() {
        assert_eq!(rating_tag_text(1), "普通");
        assert_eq!(rating_tag_text(2), "青少年");
        assert_eq!(rating_tag_text(3), "成人");
        // 反例：越界级别 → 明示数值（禁编造已知档位）。
        assert_eq!(rating_tag_text(9), "分级 9");
    }
}
