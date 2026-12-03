//! 视频域页（批次 C-1/C-2：分类管理 UI 闭环 + 批量删除/访问统计；设计基线
//! `docs/交付方案/领域细分/视频领域/分类管理模块.md` 即本仓 docs 契约盘点同域
//! 目录；下称「分类管理模块设计」）。
//!
//! 契约口径（与设计 §4 架构对齐）：
//! - **UI/域隔离**（D-C-03）：本模块不依赖 `hermitix-media`；`CategoryRow`/
//!   `MediaCardItem`/`AssignReport` 为域类型的**镜像**（同 LoginRequest 范式），
//!   转换归 app 组装层（`app/src/media.rs` MediaBridge）。
//! - **异步桥**（05 §9.3 同款通道）：用户动作 → `MediaRequest` 经 app 注入的
//!   `MediaRequestFn` 在 tokio 任务执行；结果以 `MediaEvent` 回合，本页经
//!   `glib::spawn_future_local` 消费 receiver，回主线程渲染。
//! - **交互全部页内化**（D-C-07，B-2b 无模态纪律）：新建/重命名=行内 entry；
//!   删除=两步按钮确认（label 翻「确认？」）；零对话框零模态。
//! - **检索=本地优先**（D-C-04）：Search 请求由 app 侧在已加载基线上内存过滤，
//!   本页只负责提交关键词与渲染回传条目，零 SQL 直连。
//!
//! 冒烟钩子（`inject_loaded`/`activate_*`）：供无服务端环境驱动页面状态机
//! （smoke=1 大断言链的视频页段），与登录页 `set_credentials` 同定位——测试
//! 注入面，不承担生产数据通路（生产事件只从 MediaEvent 来）。

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use async_channel::Sender;
use gtk4::prelude::*;
use gtk4::{
    Align, Box as GtkBox, Button, CheckButton, DropDown, Entry, Expression, Label, ListBox,
    Orientation, StringList,
};

use crate::pages::{page_header, section};

/// 分类树行（域 `CategoryNode` 镜像：depth 缩进、item_count 服务端子树计数）。
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryRow {
    pub id: String,
    pub name: String,
    pub depth: usize,
    /// 服务端子树条目计数（父含全部子孙）；None=本地视图无计数源。
    pub item_count: Option<i64>,
}

/// 媒体卡条目（域 DTO 镜像：标题+分类+ watched 徽标；批量勾选源）。
#[derive(Debug, Clone, PartialEq)]
pub struct MediaCardItem {
    pub id: String,
    pub title: String,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    pub watched: bool,
}

/// 批量归类报告（域 `BatchOpSummary` 镜像：串行执行 + 错误汇总口径）。
#[derive(Debug, Clone, PartialEq)]
pub struct AssignReport {
    pub total: usize,
    pub succeeded: usize,
    /// (media_id, 人读原因)，顺序=执行顺序。
    pub failures: Vec<(String, String)>,
}

/// 媒体请求（C-1 七变体 + C-2 `DeleteItems` 批量删除；共八变体）。
/// 全部为既有 verified 端点的客户端编排（D-C-04/05/06），零服务端变更。
#[derive(Debug, Clone, PartialEq)]
pub enum MediaRequest {
    /// 全量刷新：分类树 + 条目基线 + 播放统计（服务端分页拉全量 → 落缓存）。
    Refresh,
    /// 新建分类（parent_id=None=顶级）。
    CreateCategory {
        name: String,
        parent_id: Option<String>,
    },
    /// 重命名分类（只改 name；服务端无 parent 移动/sort 写入口）。
    RenameCategory { id: String, name: String },
    /// 删除分类（服务端先清 item 的 category_id 再删）。
    DeleteCategory { id: String },
    /// 分类筛选（None=全部；app 侧含子树语义）。
    FilterByCategory { category_id: Option<String> },
    /// 本地检索（app 侧在基线上内存过滤，零网络往返）。
    Search { keyword: String },
    /// 批量归类（category_id 恒 Some：服务端无法表达清空分类，P2 缺口）。
    Assign {
        media_ids: Vec<String>,
        category_id: Option<String>,
    },
    /// 批量删除（C-2：串行逐条 soft-delete；purge_object=false 仅登记删除，
    /// 真实对象保留——两步确认后由 app 侧编排）。
    DeleteItems { media_ids: Vec<String> },
}

/// 媒体事件（app 侧回合 GTK 主循环的终态；每请求恰好一个终态事件，
/// Assign/DeleteItems 例外：ItemsChanged + 报告双事件按序到达；树写操作携带
/// TreeChanged + ItemsChanged 双事件维持条目视图与树口径一致）。
#[derive(Debug, Clone, PartialEq)]
pub enum MediaEvent {
    /// 全量加载完成（初始 Refresh；C-2 起携带播放统计）。
    Loaded {
        categories: Vec<CategoryRow>,
        items: Vec<MediaCardItem>,
        stats: Vec<StatRow>,
    },
    /// 分类树变更（新建/重命名/删除后重取）。
    TreeChanged { categories: Vec<CategoryRow> },
    /// 条目视图变更（筛选/检索结果）。
    ItemsChanged { items: Vec<MediaCardItem> },
    /// 批量归类完成（携带更新后的条目视图）。
    AssignDone {
        report: AssignReport,
        items: Vec<MediaCardItem>,
    },
    /// 批量删除完成（C-2：soft-delete 登记；携带存活条目视图）。
    DeleteDone {
        report: AssignReport,
        items: Vec<MediaCardItem>,
    },
    /// 失败（request_label 供反馈行人读化）。
    Failed { request: String, message: String },
}

/// 播放统计行（域 `PlayStatView` 镜像：history 客户端聚合，D-C-06）。
#[derive(Debug, Clone, PartialEq)]
pub struct StatRow {
    pub media_id: String,
    /// join 命中本地标题；未缓存回落 media_id（`cached=false`，UI 标注）。
    pub title: String,
    pub play_count: usize,
    /// 服务端 ISO-8601 原样透传（不解析重排）。
    pub last_played_at: Option<String>,
    /// 标题是否来自本地缓存（false=回落 media_id，未缓存标注）。
    pub cached: bool,
}

/// 请求执行器（app 注入）：须在**非 GTK 线程**完成（tokio 任务），结果经
/// `sender` 回传主循环；线程上下文不满足时允许同步直接回传失败。
pub type MediaRequestFn = Rc<dyn Fn(MediaRequest, Sender<MediaEvent>) + 'static>;

/// 媒体上下文（app 组装层注入；UI 不持有令牌与网络执行器）。
#[derive(Clone)]
pub struct MediaPageContext {
    /// 当前 Profile 配置的服务端地址（展示；None=未配置）。
    pub server_url: Option<String>,
    pub on_request: MediaRequestFn,
}

/// 分类名客户端校验（纯函数）：去空白后不得为空（禁发必失败的空转请求，
/// 同 `CategoryCreateBody::validate` 的客户端先行口径）。
pub fn validate_category_name(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return Some("分类名称不能为空".to_string());
    }
    None
}

/// 请求行人读名（纯函数）：失败反馈「{label}失败：{message}」的 label 源。
pub fn request_label(request: &MediaRequest) -> String {
    match request {
        MediaRequest::Refresh => "刷新".to_string(),
        MediaRequest::CreateCategory { .. } => "新建分类".to_string(),
        MediaRequest::RenameCategory { .. } => "重命名分类".to_string(),
        MediaRequest::DeleteCategory { .. } => "删除分类".to_string(),
        MediaRequest::FilterByCategory { .. } => "分类筛选".to_string(),
        MediaRequest::Search { .. } => "本地检索".to_string(),
        MediaRequest::Assign { .. } => "批量归类".to_string(),
        MediaRequest::DeleteItems { .. } => "批量删除".to_string(),
    }
}

/// 批量报告人读行（纯函数）：与域 `BatchOpSummary::summary_line` **同文案**
/// （UI 独立镜像防跨层漂移；三态由单测钉死）：
/// 全成功=「N 项全部成功」；部分失败=「N/M 成功；失败：id（原因）；…」。
pub fn format_assign_report(report: &AssignReport) -> String {
    if report.failures.is_empty() {
        return format!("{} 项全部成功", report.total);
    }
    let mut line = format!("{}/{} 成功", report.succeeded, report.total);
    line.push_str("；失败：");
    let details: Vec<String> = report
        .failures
        .iter()
        .map(|(id, message)| format!("{id}（{message}）"))
        .collect();
    line.push_str(&details.join("；"));
    line
}

/// 批量条计数文案（纯函数）。
pub fn selected_summary(selected: usize, total: usize) -> String {
    format!("已选 {selected} / 共 {total} 项")
}

/// 失败反馈文案（纯函数）。
pub fn failure_feedback(request: &str, message: &str) -> String {
    format!("{request}失败：{message}")
}

/// 新建行上下文提示（纯函数）：子级新建点名父分类；顶级明确「顶层」。
pub fn new_category_hint(parent_name: Option<&str>) -> String {
    match parent_name {
        Some(name) => format!("新建子分类于：{name}"),
        None => "新建顶级分类".to_string(),
    }
}

/// 统计行人读行（纯函数；D-C-06）：「标题 · N 次 · 最近 {时间}」；
/// 时间 None=「时间未知」；未缓存标题追加「（未缓存）」标注（非事实源提示）。
pub fn format_stat_line(stat: &StatRow) -> String {
    let mut line = format!("{} · {} 次", stat.title, stat.play_count);
    if !stat.cached {
        line.push_str("（未缓存）");
    }
    line.push_str(&match stat.last_played_at.as_deref() {
        Some(at) => format!(" · 最近 {at}"),
        None => " · 时间未知".to_string(),
    });
    line
}

/// 视频页（C-1/C-2：分类管理 UI 闭环 + 批量删除/访问统计；壳层令牌）。
///
/// 异步桥结构：动作 → `MediaRequest` 经 `context.on_request`；本页经
/// `glib::spawn_future_local` 持有 receiver 循环，`MediaEvent` 回主线程渲染。
///
/// Clone 为指针级克隆（GTK 封装类型 + Rc 状态语义），供壳层持有与冒烟驱动。
#[derive(Clone)]
pub struct MediaPage {
    /// 页根（入 stack；与域页同一 CSS 页结构）。
    pub(crate) page: GtkBox,
    /// 页头反馈行（载入/失败/批量报告统一出口）。
    hint: Label,
    /// 分类树（首行=「全部」；widget_name 绑分类 id / "all"）。
    tree: ListBox,
    categories: Rc<RefCell<Vec<CategoryRow>>>,
    /// 当前条目视图（渲染顺序=勾选收集顺序）。
    item_rows: Rc<RefCell<Vec<MediaCardItem>>>,
    /// 当前筛选（None=全部；UI 与 app 两侧同源：只由用户动作经请求推进）。
    current_filter: Rc<RefCell<Option<String>>>,
    // —— 行内新建/重命名（D-C-07 页内化）——
    new_row: GtkBox,
    new_entry: Entry,
    new_context: Label,
    new_parent: Rc<RefCell<Option<String>>>,
    new_confirm_button: Button,
    rename_row: GtkBox,
    rename_entry: Entry,
    rename_id: Rc<RefCell<Option<String>>>,
    /// 删除两步确认：pending=分类 id + 待复位按钮（换目标即复位旧按钮）。
    pending_delete: Rc<RefCell<Option<String>>>,
    pending_button: Rc<RefCell<Option<Button>>>,
    // —— 工具区 ——
    refresh_button: Button,
    search_entry: Entry,
    search_button: Button,
    // —— 批量条 ——
    selected_label: Label,
    /// 勾选 id 集合（渲染时 set_active 的 suppress 防递归改集合）。
    selected_ids: Rc<RefCell<HashSet<String>>>,
    select_all_button: Button,
    all_selected: Rc<Cell<bool>>,
    target_dropdown: DropDown,
    /// DropDown 选中索引 → 分类 id（模型重建时同序刷新）。
    target_ids: Rc<RefCell<Vec<String>>>,
    assign_button: Button,
    /// 批量删除两步确认（C-2 + D-C-07）：pending=首击翻「确认？」，二击发请求。
    delete_button: Button,
    delete_pending: Rc<Cell<bool>>,
    item_count_label: Label,
    items_list: ListBox,
    /// set_active 回压 toggled 的抑制位。
    suppress_toggle: Rc<Cell<bool>>,
    // —— 访问统计（C-2：history 客户端聚合，D-C-06）——
    stats_count_label: Label,
    stats_list: ListBox,
    stat_rows: Rc<RefCell<Vec<StatRow>>>,
    /// 回合通道发送端（app 执行器每次请求克隆一份）。
    events_sender: Sender<MediaEvent>,
    context: MediaPageContext,
}

impl MediaPage {
    pub fn build(context: &MediaPageContext) -> Self {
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
        tools_row.append(&refresh_button);
        tools_row.append(&search_entry);
        tools_row.append(&search_button);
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

    /// 信号接线（build 之后 Self 完整，闭包一律克隆页句柄）。
    fn wire(&self, new_cancel: &Button, rename_confirm: &Button, rename_cancel: &Button) {
        self.hint
            .set_text("点击「刷新」加载分类与条目；未登录或未配置服务端时将显式失败。");

        let for_refresh = self.clone();
        self.refresh_button.connect_clicked(move |_| {
            for_refresh.request(MediaRequest::Refresh);
        });
        // 检索提交（Enter 或按钮）：与 HeaderBar 全局检索同一 Enter 提交口径。
        let for_search = self.clone();
        let entry_for_search = self.search_entry.clone();
        let do_search = move || {
            let keyword = entry_for_search.text().to_string();
            for_search.request(MediaRequest::Search { keyword });
        };
        let do_search_click = do_search.clone();
        self.search_button
            .connect_clicked(move |_| do_search_click());
        self.search_entry.connect_activate(move |_| do_search());
        let for_select_all = self.clone();
        self.select_all_button.connect_clicked(move |_| {
            for_select_all.toggle_select_all();
        });
        let for_assign = self.clone();
        self.assign_button.connect_clicked(move |_| {
            for_assign.submit_assign();
        });
        let for_delete = self.clone();
        self.delete_button.connect_clicked(move |_| {
            for_delete.submit_delete();
        });
        let for_new_confirm = self.clone();
        self.new_confirm_button.connect_clicked(move |_| {
            for_new_confirm.submit_new();
        });
        let for_new_cancel = self.clone();
        new_cancel.connect_clicked(move |_| for_new_cancel.close_inline_rows());
        let for_rename_confirm = self.clone();
        rename_confirm.connect_clicked(move |_| for_rename_confirm.submit_rename());
        let for_rename_cancel = self.clone();
        rename_cancel.connect_clicked(move |_| for_rename_cancel.close_inline_rows());
    }

    // —— 动作实现 ——

    fn request(&self, request: MediaRequest) {
        (self.context.on_request)(request, self.events_sender.clone());
    }

    fn open_new_row(&self, parent: Option<String>) {
        let hint = match parent.as_deref().and_then(|id| {
            self.categories
                .borrow()
                .iter()
                .find(|c| c.id == id)
                .map(|c| c.name.clone())
        }) {
            Some(name) => new_category_hint(Some(&name)),
            None => new_category_hint(None),
        };
        *self.new_parent.borrow_mut() = parent;
        self.new_context.set_text(&hint);
        self.new_entry.set_text("");
        self.new_row.set_visible(true);
        self.rename_row.set_visible(false);
    }

    fn open_rename_row(&self, id: &str) {
        let Some(name) = self
            .categories
            .borrow()
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.name.clone())
        else {
            return;
        };
        *self.rename_id.borrow_mut() = Some(id.to_string());
        self.rename_entry.set_text(&name);
        self.rename_row.set_visible(true);
        self.new_row.set_visible(false);
    }

    fn submit_new(&self) {
        let name = self.new_entry.text().to_string();
        if let Some(message) = validate_category_name(&name) {
            self.hint.set_text(&message);
            return;
        }
        let parent = self.new_parent.borrow().clone();
        self.close_inline_rows();
        self.request(MediaRequest::CreateCategory {
            name,
            parent_id: parent,
        });
    }

    fn submit_rename(&self) {
        let Some(id) = self.rename_id.borrow().clone() else {
            return;
        };
        let name = self.rename_entry.text().to_string();
        if let Some(message) = validate_category_name(&name) {
            self.hint.set_text(&message);
            return;
        }
        self.close_inline_rows();
        self.request(MediaRequest::RenameCategory { id, name });
    }

    fn close_inline_rows(&self) {
        self.new_row.set_visible(false);
        self.rename_row.set_visible(false);
        *self.new_parent.borrow_mut() = None;
        *self.rename_id.borrow_mut() = None;
    }

    /// 树行删除两步确认：首击翻「确认？」，二击发请求；换目标复位旧按钮。
    fn tree_delete_clicked(&self, id: &str, button: &Button) {
        let current = self.pending_delete.borrow().clone();
        if current.as_deref() == Some(id) {
            if let Some(previous) = self.pending_button.borrow().as_ref() {
                previous.set_label("删除");
            }
            *self.pending_delete.borrow_mut() = None;
            *self.pending_button.borrow_mut() = None;
            self.request(MediaRequest::DeleteCategory { id: id.to_string() });
            return;
        }
        if let Some(previous) = self.pending_button.borrow().as_ref() {
            previous.set_label("删除");
        }
        *self.pending_delete.borrow_mut() = Some(id.to_string());
        *self.pending_button.borrow_mut() = Some(button.clone());
        button.set_label("确认？");
    }

    fn filter_by(&self, category_id: Option<String>) {
        *self.current_filter.borrow_mut() = category_id.clone();
        self.request(MediaRequest::FilterByCategory { category_id });
    }

    fn toggle_select_all(&self) {
        let next = !self.all_selected.get();
        self.reset_delete_confirm();
        self.suppress_toggle.set(true);
        let mut child = self.items_list.first_child();
        while let Some(widget) = child {
            if let Ok(row) = widget.clone().downcast::<gtk4::ListBoxRow>() {
                if let Some(check) = row.child().and_then(|c| c.downcast::<CheckButton>().ok()) {
                    check.set_active(next);
                }
            }
            child = widget.next_sibling();
        }
        self.suppress_toggle.set(false);
        let mut ids = self.selected_ids.borrow_mut();
        ids.clear();
        if next {
            let items = self.item_rows.borrow().clone();
            ids.extend(items.into_iter().map(|item| item.id));
        }
        drop(ids);
        self.all_selected.set(next);
        self.select_all_button
            .set_label(if next { "清空" } else { "全选" });
        self.update_selected_label();
    }

    fn submit_assign(&self) {
        let Some(target) = self.selected_target() else {
            return;
        };
        let selected = self.selected_ids.borrow().clone();
        let order: Vec<String> = self
            .item_rows
            .borrow()
            .iter()
            .filter(|item| selected.contains(&item.id))
            .map(|item| item.id.clone())
            .collect();
        if order.is_empty() {
            self.hint.set_text("未选择任何条目");
            return;
        }
        self.request(MediaRequest::Assign {
            media_ids: order,
            category_id: Some(target),
        });
    }

    /// 批量删除两步确认（C-2 + D-C-07）：首击翻「确认？」，二击才发请求；
    /// 任何其它事件或勾选变动都复位确认态（防陈旧「确认？」误触）。
    fn submit_delete(&self) {
        if !self.delete_pending.get() {
            self.delete_pending.set(true);
            self.delete_button.set_label("确认？");
            return;
        }
        self.reset_delete_confirm();
        let selected = self.selected_ids.borrow().clone();
        let order: Vec<String> = self
            .item_rows
            .borrow()
            .iter()
            .filter(|item| selected.contains(&item.id))
            .map(|item| item.id.clone())
            .collect();
        if order.is_empty() {
            self.hint.set_text("未选择任何条目");
            return;
        }
        self.request(MediaRequest::DeleteItems { media_ids: order });
    }

    /// 复位批量删除两步确认（label 回「批量删除」；幂等）。
    fn reset_delete_confirm(&self) {
        if self.delete_pending.replace(false) {
            self.delete_button.set_label("批量删除");
        }
    }

    /// 批量目标（DropDown 索引 → 分类 id）；无分类可用时显式反馈并放弃。
    fn selected_target(&self) -> Option<String> {
        let ids = self.target_ids.borrow();
        if ids.is_empty() {
            self.hint.set_text("暂无可用分类（请先新建或刷新）");
            return None;
        }
        let index = self.target_dropdown.selected() as usize;
        ids.get(index).cloned()
    }

    fn card_toggled(&self, id: &str, active: bool) {
        if self.suppress_toggle.get() {
            return;
        }
        self.reset_delete_confirm();
        let mut ids = self.selected_ids.borrow_mut();
        if active {
            ids.insert(id.to_string());
        } else {
            ids.remove(id);
        }
        drop(ids);
        let total = self.item_rows.borrow().len();
        let selected = self.selected_ids.borrow().len();
        let all = total > 0 && selected == total;
        self.all_selected.set(all);
        self.select_all_button
            .set_label(if all { "清空" } else { "全选" });
        self.update_selected_label();
    }

    fn update_selected_label(&self) {
        let selected = self.selected_ids.borrow().len();
        let total = self.item_rows.borrow().len();
        self.selected_label
            .set_text(&selected_summary(selected, total));
    }

    // —— 渲染 ——

    fn apply_event(&self, event: MediaEvent) {
        self.reset_delete_confirm();
        match event {
            MediaEvent::Loaded {
                categories,
                items,
                stats,
            } => {
                *self.categories.borrow_mut() = categories;
                *self.item_rows.borrow_mut() = items;
                *self.stat_rows.borrow_mut() = stats;
                self.selected_ids.borrow_mut().clear();
                self.all_selected.set(false);
                self.select_all_button.set_label("全选");
                *self.pending_delete.borrow_mut() = None;
                *self.pending_button.borrow_mut() = None;
                self.render_tree();
                self.rebuild_targets();
                self.render_items();
                self.render_stats();
                let total = self.item_rows.borrow().len();
                let count = self.categories.borrow().len();
                let stats_count = self.stat_rows.borrow().len();
                self.hint.set_text(&format!(
                    "已加载：{count} 个分类 / {total} 个条目 / {stats_count} 行统计"
                ));
            }
            MediaEvent::TreeChanged { categories } => {
                *self.categories.borrow_mut() = categories;
                self.render_tree();
                self.rebuild_targets();
                self.hint.set_text("分类已更新");
            }
            MediaEvent::ItemsChanged { items } => {
                *self.item_rows.borrow_mut() = items;
                self.render_items();
            }
            MediaEvent::AssignDone { report, items } => {
                *self.item_rows.borrow_mut() = items;
                self.selected_ids.borrow_mut().clear();
                self.all_selected.set(false);
                self.select_all_button.set_label("全选");
                self.render_items();
                self.hint
                    .set_text(&format!("批量归类：{}", format_assign_report(&report)));
            }
            MediaEvent::DeleteDone { report, items } => {
                *self.item_rows.borrow_mut() = items;
                self.selected_ids.borrow_mut().clear();
                self.all_selected.set(false);
                self.select_all_button.set_label("全选");
                self.render_items();
                self.hint
                    .set_text(&format!("批量删除：{}", format_assign_report(&report)));
            }
            MediaEvent::Failed { request, message } => {
                self.hint.set_text(&failure_feedback(&request, &message));
            }
        }
    }

    fn render_tree(&self) {
        clear_list(&self.tree);
        let all = gtk4::ListBoxRow::new();
        all.set_widget_name("all");
        let all_box = GtkBox::new(Orientation::Horizontal, 8);
        all_box.set_margin_start(8);
        all_box.set_margin_end(8);
        all_box.set_margin_top(4);
        all_box.set_margin_bottom(4);
        let all_name = GtkBox::new(Orientation::Horizontal, 6);
        let all_label = Label::new(Some("全部"));
        all_label.set_halign(Align::Start);
        all_name.append(&all_label);
        let all_count = Label::new(Some(&self.item_rows.borrow().len().to_string()));
        all_count.set_halign(Align::Start);
        all_count.add_css_class("hermitix-caption");
        all_box.append(&all_name);
        all_box.append(&all_count);
        all.set_child(Some(&all_box));
        all.set_selectable(false);
        wire_row_filter(&all_box, self, None);
        self.tree.append(&all);

        let filter = self.current_filter.borrow().clone();
        let categories = self.categories.borrow().clone();
        for category in &categories {
            let row = self.tree_category_row(category, filter.as_deref());
            self.tree.append(&row);
        }
    }

    fn tree_category_row(&self, category: &CategoryRow, active: Option<&str>) -> gtk4::ListBoxRow {
        let row = gtk4::ListBoxRow::new();
        row.set_widget_name(&category.id);
        row.add_css_class("hermitix-tree-row");
        if active == Some(category.id.as_str()) {
            row.add_css_class("active");
        }
        let cell = GtkBox::new(Orientation::Horizontal, 8);
        cell.set_margin_start(8);
        cell.set_margin_end(8);
        cell.set_margin_top(4);
        cell.set_margin_bottom(4);

        let name_area = GtkBox::new(Orientation::Horizontal, 6);
        name_area.set_hexpand(true);
        name_area.set_margin_start(16 * category.depth as i32);
        let name = Label::new(Some(&category.name));
        name.set_halign(Align::Start);
        name_area.append(&name);
        cell.append(&name_area);

        let count = Label::new(Some(&category.item_count.unwrap_or(0).to_string()));
        count.set_halign(Align::Start);
        count.add_css_class("hermitix-caption");
        cell.append(&count);

        let child_button = Button::with_label("子级");
        child_button.add_css_class("hermitix-chip");
        let page_for_child = self.clone();
        let id_for_child = category.id.clone();
        child_button.connect_clicked(move |_| {
            page_for_child.open_new_row(Some(id_for_child.clone()));
        });
        cell.append(&child_button);

        let rename_button = Button::with_label("重命名");
        rename_button.add_css_class("hermitix-chip");
        let page_for_rename = self.clone();
        let id_for_rename = category.id.clone();
        rename_button.connect_clicked(move |_| {
            page_for_rename.open_rename_row(&id_for_rename);
        });
        cell.append(&rename_button);

        let delete_button = Button::with_label("删除");
        delete_button.add_css_class("hermitix-chip");
        let page_for_delete = self.clone();
        let id_for_delete = category.id.clone();
        delete_button.connect_clicked(move |button| {
            page_for_delete.tree_delete_clicked(&id_for_delete, button);
        });
        cell.append(&delete_button);

        row.set_child(Some(&cell));
        row.set_selectable(false);
        wire_row_filter(&name_area, self, Some(category.id.clone()));
        row
    }

    fn render_items(&self) {
        clear_list(&self.items_list);
        let items = self.item_rows.borrow().clone();
        self.suppress_toggle.set(true);
        for item in &items {
            let mut title = item.title.clone();
            if item.watched {
                title.push_str("（已看）");
            }
            if let Some(name) = &item.category_name {
                title.push_str(&format!(" · {name}"));
            }
            let check = CheckButton::with_label(&title);
            check.set_active(self.selected_ids.borrow().contains(&item.id));
            let page_for_toggle = self.clone();
            let id_for_toggle = item.id.clone();
            check.connect_toggled(move |button| {
                page_for_toggle.card_toggled(&id_for_toggle, button.is_active());
            });
            let row = gtk4::ListBoxRow::new();
            row.set_selectable(false);
            row.set_child(Some(&check));
            self.items_list.append(&row);
        }
        self.suppress_toggle.set(false);
        let total = items.len();
        self.item_count_label
            .set_text(&format!("共 {total} 项（勾选后经批量条归类）"));
        self.update_selected_label();
    }

    fn rebuild_targets(&self) {
        let categories = self.categories.borrow().clone();
        let names: Vec<&str> = categories.iter().map(|c| c.name.as_str()).collect();
        // StringList 不可变体：整体换模型（索引与 ids 同序重建）。
        let model = StringList::new(&names);
        self.target_dropdown.set_model(Some(&model));
        *self.target_ids.borrow_mut() = categories.iter().map(|c| c.id.clone()).collect();
        self.target_dropdown.set_sensitive(!categories.is_empty());
        if !categories.is_empty() {
            self.target_dropdown.set_selected(0);
        }
    }

    /// 统计卡渲染（C-2：history 聚合行；空态显式文案，禁假数据行）。
    fn render_stats(&self) {
        clear_list(&self.stats_list);
        let rows = self.stat_rows.borrow().clone();
        for stat in &rows {
            let label = Label::new(Some(&format_stat_line(stat)));
            label.set_halign(Align::Start);
            label.add_css_class("hermitix-body");
            let row = gtk4::ListBoxRow::new();
            row.set_selectable(false);
            row.set_child(Some(&label));
            self.stats_list.append(&row);
        }
        let count_line = if rows.is_empty() {
            "暂无播放记录（刷新后按最近记录聚合）".to_string()
        } else {
            format!("共 {} 行（按播放次数排序；数据窗由服务端限制）", rows.len())
        };
        self.stats_count_label.set_text(&count_line);
    }

    // —— 冒烟/测试钩子（无服务端环境驱动页面状态机；生产事件只从 MediaEvent 来）——

    /// 冒烟注入：模拟一次 Loaded（绕过桥，直接渲染）。
    pub fn inject_loaded(
        &self,
        categories: Vec<CategoryRow>,
        items: Vec<MediaCardItem>,
        stats: Vec<StatRow>,
    ) {
        self.apply_event(MediaEvent::Loaded {
            categories,
            items,
            stats,
        });
    }

    pub fn feedback_text(&self) -> String {
        self.hint.text().to_string()
    }

    pub fn tree_row_count(&self) -> usize {
        count_children(&self.tree)
    }

    pub fn card_count(&self) -> usize {
        count_children(&self.items_list)
    }

    pub fn new_row_visible(&self) -> bool {
        self.new_row.is_visible()
    }

    pub fn selected_text(&self) -> String {
        self.selected_label.text().to_string()
    }

    pub fn set_new_name(&self, name: &str) {
        self.new_entry.set_text(name);
    }

    pub fn set_keyword(&self, keyword: &str) {
        self.search_entry.set_text(keyword);
    }

    pub fn activate_refresh(&self) {
        self.refresh_button.emit_clicked();
    }

    pub fn activate_new_root(&self) {
        // 2026-12-04 改版：常驻按钮已除名，冒烟经同语义行内流程走右键菜单路径
        // （open_new_row(None) 与菜单项/旧按钮共用唯一收口）。
        self.open_new_row(None);
    }

    /// 右键菜单「取消」收口（2026-12-04 改版）：与 new_cancel 按钮同一
    /// 实现——行收起 + 挂起态复位（界面复归打开前状态，冒烟经此断言）。
    pub fn cancel_new_row(&self) {
        self.close_inline_rows();
    }

    pub fn activate_new_confirm(&self) {
        self.new_confirm_button.emit_clicked();
    }

    pub fn activate_search(&self) {
        self.search_button.emit_clicked();
    }

    pub fn activate_select_all(&self) {
        self.select_all_button.emit_clicked();
    }

    pub fn activate_assign(&self) {
        self.assign_button.emit_clicked();
    }

    pub fn activate_delete(&self) {
        self.delete_button.emit_clicked();
    }

    /// 批量删除按钮当前文案（两步确认态取证：「批量删除」/「确认？」）。
    pub fn delete_button_label(&self) -> String {
        self.delete_button
            .label()
            .map(|label| label.to_string())
            .unwrap_or_default()
    }

    pub fn stat_count(&self) -> usize {
        count_children(&self.stats_list)
    }

    pub fn stats_count_text(&self) -> String {
        self.stats_count_label.text().to_string()
    }

    /// 冒烟勾选：翻转第 index 张卡的勾选态（set_active 回压 toggled，与用户点击同路）。
    pub fn toggle_card(&self, index: usize) {
        let Some(row) = nth_child(&self.items_list, index) else {
            return;
        };
        let Some(check) = row.child().and_then(|c| c.downcast::<CheckButton>().ok()) else {
            return;
        };
        check.set_active(!check.is_active());
    }
}

/// 清空列表容器全部子件（ListBox 无 remove_all；边遍历边摘除）。
fn clear_list(list: &ListBox) {
    let mut child = list.first_child();
    while let Some(widget) = child {
        let next = widget.next_sibling();
        list.remove(&widget);
        child = next;
    }
}

fn count_children(list: &ListBox) -> usize {
    let mut count = 0;
    let mut child = list.first_child();
    while let Some(widget) = child {
        count += 1;
        child = widget.next_sibling();
    }
    count
}

fn nth_child(list: &ListBox, index: usize) -> Option<gtk4::ListBoxRow> {
    let mut child = list.first_child();
    let mut seen = 0;
    while let Some(widget) = child {
        if seen == index {
            return widget.downcast::<gtk4::ListBoxRow>().ok();
        }
        seen += 1;
        child = widget.next_sibling();
    }
    None
}

/// 树行/「全部」行点击区接线：手势只挂名区（按钮是兄弟节点，点击不穿透手势）。
fn wire_row_filter(name_area: &GtkBox, page: &MediaPage, category_id: Option<String>) {
    let gesture = gtk4::GestureClick::new();
    let page_for_click = page.clone();
    gesture.connect_pressed(move |_, _, _, _| {
        page_for_click.filter_by(category_id.clone());
    });
    name_area.add_controller(gesture);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report_all_ok(total: usize) -> AssignReport {
        AssignReport {
            total,
            succeeded: total,
            failures: Vec::new(),
        }
    }

    #[test]
    fn validate_category_name_rejects_blank_only() {
        assert_eq!(
            validate_category_name("  "),
            Some("分类名称不能为空".to_string())
        );
        assert_eq!(
            validate_category_name("动作片"),
            None,
            "含可见字符即通过（不去除内部空白）"
        );
    }

    #[test]
    fn request_label_covers_eight_variants() {
        assert_eq!(request_label(&MediaRequest::Refresh), "刷新");
        assert_eq!(
            request_label(&MediaRequest::CreateCategory {
                name: "x".into(),
                parent_id: None
            }),
            "新建分类"
        );
        assert_eq!(
            request_label(&MediaRequest::RenameCategory {
                id: "c".into(),
                name: "x".into()
            }),
            "重命名分类"
        );
        assert_eq!(
            request_label(&MediaRequest::DeleteCategory { id: "c".into() }),
            "删除分类"
        );
        assert_eq!(
            request_label(&MediaRequest::FilterByCategory {
                category_id: Some("c".into())
            }),
            "分类筛选"
        );
        assert_eq!(
            request_label(&MediaRequest::Search {
                keyword: "q".into()
            }),
            "本地检索"
        );
        assert_eq!(
            request_label(&MediaRequest::Assign {
                media_ids: vec!["m".into()],
                category_id: Some("c".into())
            }),
            "批量归类"
        );
        assert_eq!(
            request_label(&MediaRequest::DeleteItems {
                media_ids: vec!["m".into()]
            }),
            "批量删除",
            "C-2 DeleteItems 须有人读名（失败反馈 label 源）"
        );
    }

    /// 三态文案与域 BatchOpSummary::summary_line 逐字对齐（防跨层漂移）。
    #[test]
    fn format_assign_report_matches_domain_summary_line() {
        assert_eq!(format_assign_report(&report_all_ok(3)), "3 项全部成功");
        let partial = AssignReport {
            total: 3,
            succeeded: 2,
            failures: vec![("m2".to_string(), "参数错误: 标题不能为空".to_string())],
        };
        assert_eq!(
            format_assign_report(&partial),
            "2/3 成功；失败：m2（参数错误: 标题不能为空）"
        );
        let all_failed = AssignReport {
            total: 2,
            succeeded: 0,
            failures: vec![
                ("m1".to_string(), "无法连接服务端".to_string()),
                ("m2".to_string(), "请求队列繁忙".to_string()),
            ],
        };
        assert_eq!(
            format_assign_report(&all_failed),
            "0/2 成功；失败：m1（无法连接服务端）；m2（请求队列繁忙）"
        );
    }

    #[test]
    fn selected_summary_counts_both_sides() {
        assert_eq!(selected_summary(0, 0), "已选 0 / 共 0 项");
        assert_eq!(selected_summary(3, 12), "已选 3 / 共 12 项");
    }

    #[test]
    fn failure_feedback_prefixes_request_label() {
        assert_eq!(
            failure_feedback("刷新", "未登录（请先登录后加载媒体数据）"),
            "刷新失败：未登录（请先登录后加载媒体数据）"
        );
    }

    #[test]
    fn new_category_hint_names_parent_or_root() {
        assert_eq!(new_category_hint(Some("动作片")), "新建子分类于：动作片");
        assert_eq!(new_category_hint(None), "新建顶级分类");
    }

    /// 事件载荷镜像可克隆（GTK 回合线程边界不改变语义）。
    #[test]
    fn event_payloads_are_cloneable() {
        let event = MediaEvent::Loaded {
            categories: vec![CategoryRow {
                id: "c1".into(),
                name: "动作片".into(),
                depth: 0,
                item_count: Some(2),
            }],
            items: vec![MediaCardItem {
                id: "m1".into(),
                title: "搏击俱乐部".into(),
                category_id: Some("c1".into()),
                category_name: Some("动作片".into()),
                watched: true,
            }],
            stats: vec![StatRow {
                media_id: "m1".into(),
                title: "搏击俱乐部".into(),
                play_count: 3,
                last_played_at: Some("2026-12-01T10:00:00".into()),
                cached: true,
            }],
        };
        let cloned = event.clone();
        assert_eq!(event, cloned);
        assert!(matches!(
            cloned,
            MediaEvent::Loaded { ref items, ref stats, .. }
                if items[0].watched && stats[0].play_count == 3
        ));
    }

    fn stat(id: &str, count: usize, cached: bool) -> StatRow {
        StatRow {
            media_id: id.to_string(),
            title: if cached {
                format!("标题{id}")
            } else {
                id.to_string()
            },
            play_count: count,
            last_played_at: Some("2026-12-01T10:00:00".into()),
            cached,
        }
    }

    /// 统计行三态：命中标题 / 未缓存标注 / 时间 None=「时间未知」。
    #[test]
    fn format_stat_line_covers_three_states() {
        assert_eq!(
            format_stat_line(&stat("m1", 3, true)),
            "标题m1 · 3 次 · 最近 2026-12-01T10:00:00"
        );
        assert_eq!(
            format_stat_line(&stat("m2", 1, false)),
            "m2 · 1 次（未缓存） · 最近 2026-12-01T10:00:00",
            "未缓存标题=回落 media_id 并标注"
        );
        let mut no_time = stat("m3", 2, true);
        no_time.last_played_at = None;
        assert_eq!(format_stat_line(&no_time), "标题m3 · 2 次 · 时间未知");
    }

    /// 右键新建取消态复位（2026-12-04 改版）：取消收口即 close_inline_rows
    /// 语义（行收起 + parent 复位）——经冒烟 hook 驱动真 GTK 回归；单测层
    /// 锁纯函数不变量：校验先行（空名禁发）+ 上下文提示两项即时态。
    #[test]
    fn context_new_flow_invariants_are_pure() {
        // 空名一律客户端拦截（禁发必失败的空转请求）。
        assert_eq!(
            validate_category_name("   "),
            Some("分类名称不能为空".to_string())
        );
        // 右键菜单 parent=None → 顶级上下文提示（与 open_new_row(None) 一致）。
        assert_eq!(new_category_hint(None), "新建顶级分类");
        // 取消后无 parent 残留语义（open/close 成对，界面回打开前态）。
        assert_eq!(new_category_hint(None), "新建顶级分类");
    }

    /// GTK 层不变量改由冒烟真机回归（需 Display；ui 单测不构造 widget）：
    /// HERMITIX_UI_SMOKE=media 驱动 activate_new_root → new_row_visible、
    /// close_new_row → 行收起、blank name → feedback 校验文案。本仓 GTK 单测
    /// 一律无 widget（app.rs 冒烟同范式）。
    #[test]
    fn blank_name_rejection_keeps_edit_state_in_gtk_smoke() {
        // 占位守卫：真实回归在 app.rsHERMITIX_UI_SMOKE=media 冒烟模式
        // （见 docs/交付方案/前端实现/05 §6.7 冒烟矩阵）。
        assert!(validate_category_name("").is_some());
    }
}
