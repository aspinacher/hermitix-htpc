// media submodule rule-22 split 2026-12-08
#[allow(unused_imports)]
use std::cell::{Cell, RefCell};
#[allow(unused_imports)]
use std::collections::HashSet;
#[allow(unused_imports)]
use std::rc::Rc;

#[allow(unused_imports)]
use async_channel::Sender;
#[allow(unused_imports)]
use gtk4::prelude::*;
#[allow(unused_imports)]
use gtk4::{
    Align, Box as GtkBox, Button, CheckButton, DropDown, Entry, Expression, Label, ListBox,
    Orientation, StringList,
};

#[allow(unused_imports)]
use super::types::*;
#[allow(unused_imports)]
use crate::media::widgets::{clear_list, count_children};
#[allow(unused_imports)]
use crate::pages::{page_header, section};

impl MediaPage {
    pub(crate) fn build(context: &MediaPageContext) -> Self {
        let (page, hint) = page_header("视频", "媒体库 · 分类管理与批量操作", &[]);
        hint.set_wrap(true);

        let server = Label::new(Some(&match context.server_url.as_deref() {
            Some(url) => format!("服务端：{url}"),
            None => "服务端：未配置（请先在设置页配置地址）".to_string(),
        }));
        server.set_halign(Align::Start);
        server.add_css_class("hermitix-caption");

        // —— 左列：分类树卡 ——
        let (tree_card, tree_slot) = section("分类");
        tree_card.set_width_request(280);
        let tree = ListBox::new();
        tree.add_css_class("hermitix-list");
        tree_slot.append(&tree);

        // 行内新建（hidden；子级/顶级共用一行）。
        let new_context = Label::new(None);
        new_context.set_halign(Align::Start);
        new_context.add_css_class("hermitix-caption");
        let new_row = GtkBox::new(Orientation::Horizontal, 8);
        let new_entry = Entry::new();
        new_entry.set_placeholder_text(Some("新分类名称"));
        new_entry.set_hexpand(true);
        new_entry.add_css_class("hermitix-entry");
        let new_confirm_button = Button::with_label("确认");
        new_confirm_button.add_css_class("hermitix-btn");
        let new_cancel = Button::with_label("取消");
        new_cancel.add_css_class("hermitix-btn-ghost");
        new_row.append(&new_entry);
        new_row.append(&new_confirm_button);
        new_row.append(&new_cancel);
        new_row.set_visible(false);
        tree_slot.append(&new_context);
        tree_slot.append(&new_row);

        // 行内重命名（hidden）。
        let rename_row = GtkBox::new(Orientation::Horizontal, 8);
        let rename_entry = Entry::new();
        rename_entry.set_placeholder_text(Some("新名称"));
        rename_entry.set_hexpand(true);
        rename_entry.add_css_class("hermitix-entry");
        let rename_confirm = Button::with_label("确认");
        rename_confirm.add_css_class("hermitix-btn");
        let rename_cancel = Button::with_label("取消");
        rename_cancel.add_css_class("hermitix-btn-ghost");
        rename_row.append(&rename_entry);
        rename_row.append(&rename_confirm);
        rename_row.append(&rename_cancel);
        rename_row.set_visible(false);
        tree_slot.append(&rename_row);

        // —— 右键上下文菜单（2026-12-04 改版）：分类区右键 → popover「新建分类」——
        // 常驻「新建顶级分类」按钮移除（闲置占位，用户反馈）；菜单项复用
        // open_new_row(None) 行内流程：确认=创建（成功后重取分类树），
        // 取消=关闭行内编辑不改任何状态。
        let ctx_box = GtkBox::new(Orientation::Vertical, 4);
        ctx_box.set_margin_top(4);
        ctx_box.set_margin_bottom(4);
        ctx_box.set_margin_start(4);
        ctx_box.set_margin_end(4);
        let ctx_new_button = Button::with_label("新建分类");
        ctx_new_button.add_css_class("hermitix-btn-ghost");
        ctx_new_button.set_halign(Align::Fill);
        ctx_box.append(&ctx_new_button);
        let ctx_popover = gtk4::Popover::builder().child(&ctx_box).build();
        ctx_popover.set_parent(&tree_card);
        let card_for_menu = tree_card.clone();
        let popover_for_press = ctx_popover.clone();
        let menu_gesture = gtk4::GestureClick::new();
        menu_gesture.set_button(3); // 右键独占
        menu_gesture.connect_pressed(move |_, _, x, y| {
            let rect = gtk4::gdk::Rectangle::new(x as i32, y as i32, 1, 1);
            popover_for_press.set_pointing_to(Some(&rect));
            popover_for_press.popup();
        });
        card_for_menu.add_controller(menu_gesture);

        // —— 右列：工具卡 + 条目卡 ——
        let main = GtkBox::new(Orientation::Vertical, 12);
        main.set_hexpand(true);

        let (tools_card, tools_slot) = section("工具");
        let tools_row = GtkBox::new(Orientation::Horizontal, 8);
        let refresh_button = Button::with_label("刷新");
        refresh_button.add_css_class("hermitix-btn");
        // 2026-12-04 改版：常驻「新建顶级分类」按钮移除（闲置占位，用户反馈）；
        // 新建入口收敛为分类区右键上下文菜单（分类卡右键 → 「新建分类」）。
        let search_entry = Entry::new();
        search_entry.set_placeholder_text(Some("本地检索：标题 / 文件名 / 对象键"));
        search_entry.set_hexpand(true);
        search_entry.add_css_class("hermitix-entry");
        let search_button = Button::with_label("检索");
        search_button.add_css_class("hermitix-btn-ghost");
        // 停止播放（M7-播放入口批①）：与「播放」行级 chip 配对，清 mpv 会话。
        let stop_playback_button = Button::with_label("停止");
        stop_playback_button.add_css_class("hermitix-btn-ghost");
        tools_row.append(&refresh_button);
        tools_row.append(&search_entry);
        tools_row.append(&search_button);
        tools_row.append(&stop_playback_button);
        // —— 播放控制行（③步：倍速 / 音轨 / 跳过片头）——
        // 控件文案沿用原型 P8 语义（index.html:1409-1415：倍速 chip / 音轨 chip /
        // 跳过片头状态）。速档与轨索引的合法性判据在域层（禁 UI 自造阈值）。
        let control_row = GtkBox::new(Orientation::Horizontal, 8);
        let speed_button = Button::with_label("速度");
        speed_button.add_css_class("hermitix-btn-ghost");
        let audio_track_button = Button::with_label("音轨");
        audio_track_button.add_css_class("hermitix-btn-ghost");
        let skip_intro_button = Button::with_label("跳过片头");
        skip_intro_button.add_css_class("hermitix-btn-ghost");
        // 暂停/继续（⑤步：F4 底部控制栏「播放暂停」；文案沿用音乐域既有词汇）。
        // 两钮互斥置灰：未播放时都不可用（禁对空会话发暂停）。
        let pause_button = Button::with_label("暂停");
        pause_button.add_css_class("hermitix-btn-ghost");
        let resume_button = Button::with_label("继续");
        resume_button.add_css_class("hermitix-btn-ghost");
        pause_button.set_sensitive(false);
        resume_button.set_sensitive(false);
        // ±10s 相对跳转（⑧步：F4 §6.2 底部栏 -10s/+10s）+ 播放时间标签。
        let seek_back_button = Button::with_label("-10s");
        seek_back_button.add_css_class("hermitix-btn-ghost");
        let seek_forward_button = Button::with_label("+10s");
        seek_forward_button.add_css_class("hermitix-btn-ghost");
        let time_label = Label::new(Some("--:-- / --:--"));
        time_label.add_css_class("hermitix-caption");
        let control_hint = Label::new(Some("倍速 1.0×"));
        control_hint.set_halign(Align::Start);
        control_hint.set_hexpand(true);
        control_hint.add_css_class("hermitix-caption");
        control_row.append(&speed_button);
        control_row.append(&audio_track_button);
        control_row.append(&skip_intro_button);
        control_row.append(&pause_button);
        control_row.append(&resume_button);
        control_row.append(&seek_back_button);
        control_row.append(&seek_forward_button);
        control_row.append(&time_label);
        control_row.append(&control_hint);
        tools_slot.append(&control_row);
        tools_slot.append(&tools_row);

        let batch_row = GtkBox::new(Orientation::Horizontal, 8);
        let selected_label = Label::new(Some(&selected_summary(0, 0)));
        selected_label.set_halign(Align::Start);
        selected_label.add_css_class("hermitix-body");
        let select_all_button = Button::with_label("全选");
        select_all_button.add_css_class("hermitix-btn-ghost");
        let target_dropdown =
            DropDown::new(Some(StringList::new(&[] as &[&str])), None::<Expression>);
        target_dropdown.set_sensitive(false);
        target_dropdown.set_hexpand(true);
        let assign_button = Button::with_label("批量归类");
        assign_button.add_css_class("hermitix-btn");
        // 批量删除（C-2 + D-C-07）：两步确认（label 翻「确认？」），destructive 类。
        let delete_button = Button::with_label("批量删除");
        delete_button.add_css_class("hermitix-btn-ghost");
        batch_row.append(&selected_label);
        batch_row.append(&select_all_button);
        batch_row.append(&target_dropdown);
        batch_row.append(&assign_button);
        batch_row.append(&delete_button);
        tools_slot.append(&batch_row);
        main.append(&tools_card);

        let (items_card, items_slot) = section("媒体条目");
        items_card.set_vexpand(true);
        items_card.set_hexpand(true);
        let item_count_label = Label::new(Some("尚未加载"));
        item_count_label.set_halign(Align::Start);
        item_count_label.add_css_class("hermitix-caption");
        let items_list = ListBox::new();
        items_list.add_css_class("hermitix-list");
        items_list.set_vexpand(true);
        items_slot.append(&item_count_label);
        items_slot.append(&items_list);
        main.append(&items_card);

        // —— 访问统计卡（C-2：history 客户端聚合；D-C-06）——
        let (stats_card, stats_slot) = section("访问统计");
        let stats_count_label = Label::new(Some("尚未加载"));
        stats_count_label.set_halign(Align::Start);
        stats_count_label.add_css_class("hermitix-caption");
        let stats_list = ListBox::new();
        stats_list.add_css_class("hermitix-list");
        stats_list.set_vexpand(true);
        stats_slot.append(&stats_count_label);
        stats_slot.append(&stats_list);
        main.append(&stats_card);

        let body = GtkBox::new(Orientation::Horizontal, 12);
        body.set_vexpand(true);
        body.append(&tree_card);
        body.append(&main);
        page.append(&server);
        page.append(&body);

        // —— 异步桥通道：sender 存档于页（每请求克隆）；receiver 回合主循环 ——
        let (events_sender, receiver) = async_channel::bounded::<MediaEvent>(1);

        let media = Self {
            page,
            hint,
            tree,
            categories: Rc::new(RefCell::new(Vec::new())),
            item_rows: Rc::new(RefCell::new(Vec::new())),
            current_filter: Rc::new(RefCell::new(None)),
            new_row,
            new_entry,
            new_context,
            new_parent: Rc::new(RefCell::new(None)),
            new_confirm_button,
            rename_row,
            rename_entry,
            rename_id: Rc::new(RefCell::new(None)),
            pending_delete: Rc::new(RefCell::new(None)),
            pending_button: Rc::new(RefCell::new(None)),
            refresh_button,
            search_entry,
            search_button,
            stop_playback_button,
            speed_button,
            audio_track_button,
            skip_intro_button,
            pause_button,
            resume_button,
            seek_back_button,
            seek_forward_button,
            time_label,
            playing: Rc::new(Cell::new(false)),
            paused: Rc::new(Cell::new(false)),
            control_hint,
            audio_track_index: Rc::new(Cell::new(0)),
            selected_label,
            selected_ids: Rc::new(RefCell::new(HashSet::new())),
            select_all_button,
            all_selected: Rc::new(Cell::new(false)),
            target_dropdown,
            target_ids: Rc::new(RefCell::new(Vec::new())),
            assign_button,
            delete_button,
            delete_pending: Rc::new(Cell::new(false)),
            item_count_label,
            items_list,
            suppress_toggle: Rc::new(Cell::new(false)),
            stats_count_label,
            stats_list,
            stat_rows: Rc::new(RefCell::new(Vec::new())),
            events_sender,
            context: context.clone(),
        };
        Self::wire(&media, &new_cancel, &rename_confirm, &rename_cancel);
        // 右键菜单项接线（改版 2026-12-04）：复用 open_new_row(None) 行内流程。
        let for_ctx_new = media.clone();
        ctx_new_button.connect_clicked(move |_| {
            for_ctx_new.open_new_row(None);
        });
        media.render_tree();
        media.render_stats();

        // 事件回合：每请求一个终态；Assign 双事件（ItemsChanged/AssignDone）按序。
        let page_for_events = media.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(event) = receiver.recv().await {
                page_for_events.apply_event(event);
            }
        });
        media
    }
}
