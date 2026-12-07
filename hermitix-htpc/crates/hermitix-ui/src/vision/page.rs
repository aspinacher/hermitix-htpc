//! 图片域页 GTK 层（2026-12-07 规则 22 从 vision.rs 拆出）：VisionPage 结构体+控件树/wire/渲柃。
//! 类型与纯函数经 use super::types::* 引入；冒烟钩子在 smoke.rs（impl 跨文件追加）。

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;

use crate::pages::{page_header, section};

use super::types::*;
use super::widgets::*;

/// 浏览控制钮束（wire 成束纪律：防参数超臂展，同 shell PageContexts 范式）。
#[derive(Clone)]
struct BrowseButtons {
    albums_button: gtk4::Button,
    categories_button: gtk4::Button,
    tags_button: gtk4::Button,
    trash_button: gtk4::Button,
    filter_clear: gtk4::Button,
}

/// 图片域页（Clone 为指针级克隆，供壳层持有与冒烟驱动）。
#[derive(Clone)]
pub struct VisionPage {
    pub(crate) page: gtk4::Box,
    pub(crate) grid: gtk4::FlowBox,
    pub(crate) count_label: gtk4::Label,
    pub(crate) hint: gtk4::Label,
    pub(crate) more_button: gtk4::Button,
    /// 上传按钮 + 上传态行（ FileDialog 选路 → 桥上传；态行常驻工具区）。
    pub(crate) upload_button: gtk4::Button,
    pub(crate) upload_status: gtk4::Label,
    /// 浏览列表（相册/分类模式可见；行点击=按该维度筛选）。
    pub(crate) browse_list: gtk4::ListBox,
    /// 浏览标题行（「相册」/「分类」+空态）。
    pub(crate) browse_title: gtk4::Label,
    /// 模式按钮（相册/分类）。
    pub(crate) albums_button: gtk4::Button,
    pub(crate) categories_button: gtk4::Button,
    /// 筛选横幅（None=隐藏；含清除按钮）。
    pub(crate) filter_banner: gtk4::Box,
    pub(crate) filter_label: gtk4::Label,
    /// 回收站按钮 + 行内还原按钮登记（行序与 browse_ids 平行表对齐）。
    /// 查看器删除按钮 + 两步确认武装态（armed=再点一次即删；重开查看器复位）。
    pub(crate) viewer_delete: gtk4::Button,
    pub(crate) delete_armed: Rc<std::cell::Cell<bool>>,
    /// 当前查看器照片 id（删除请求的 id 源；关查看器清空）。
    pub(crate) viewer_id: Rc<RefCell<Option<String>>>,
    /// 当前模式 + 浏览行 id 表（行序与 ListBox 子序一致）。
    pub(crate) mode: Rc<std::cell::Cell<ViewMode>>,
    pub(crate) browse_ids: Rc<RefCell<Vec<(FilterKind, String, String)>>>,
    /// 当前筛选（kind/id/label；None=全量）。
    pub(crate) filter: Rc<RefCell<Option<(FilterKind, String, String)>>>,

    pub(crate) album_name_entry: gtk4::Entry,
    pub(crate) create_album_button: gtk4::Button,
    pub(crate) rename_album_button: gtk4::Button,
    pub(crate) delete_album_button: gtk4::Button,
    /// M7-b membership：查看器照片 ↔ 当前筛选相册（加入/移出）。
    pub(crate) add_to_album_button: gtk4::Button,
    pub(crate) remove_from_album_button: gtk4::Button,
    /// M7-f 放映批：叠加层面板（图片/标题/进度条/五钮）+ tick 运行态。
    pub(crate) slideshow_bar: gtk4::Box,
    pub(crate) slideshow_image: gtk4::Picture,
    pub(crate) slideshow_caption: gtk4::Label,
    pub(crate) slideshow_progress: gtk4::ProgressBar,
    pub(crate) slideshow_toggle_button: gtk4::Button,
    pub(crate) slideshow_prev_button: gtk4::Button,
    pub(crate) slideshow_next_button: gtk4::Button,
    pub(crate) slideshow_stop_button: gtk4::Button,
    pub(crate) slideshow_start_button: gtk4::Button,
    pub(crate) slideshow_ticking: Rc<std::cell::Cell<bool>>,
    /// M7-h 批量批：多选态 + 选中集 + 批量工具条（进/退多选+三操作）。
    pub(crate) selecting: Rc<std::cell::Cell<bool>>,
    pub(crate) selected_ids: Rc<RefCell<Vec<String>>>,
    pub(crate) select_mode_button: gtk4::Button,
    pub(crate) batch_bar: gtk4::Box,
    pub(crate) batch_count_label: gtk4::Label,
    pub(crate) batch_add_button: gtk4::Button,
    pub(crate) batch_remove_button: gtk4::Button,
    pub(crate) batch_delete_button: gtk4::Button,
    pub(crate) batch_cancel_button: gtk4::Button,
    /// M7-g 放映配置（间隔/顺序/循环/解说；变更即提交，下次开始生效）。
    pub(crate) config_interval: gtk4::DropDown,
    pub(crate) config_order: gtk4::DropDown,
    pub(crate) config_loop: gtk4::CheckButton,
    pub(crate) config_captions: gtk4::CheckButton,
    /// M7-e 标签批：标签输入 + 打标签钮（目标=查看器照片）。
    pub(crate) tag_name_entry: gtk4::Entry,
    pub(crate) add_tags_button: gtk4::Button,
    /// M7-d 分类批：名字输入 + 工具行五钮（新建/重命名/删除 + 打标/去标）。
    pub(crate) category_name_entry: gtk4::Entry,
    /// M7-d 分类批：工具行五钮（新建/重命名/删除 + 打标/去标）。
    pub(crate) create_category_button: gtk4::Button,
    pub(crate) rename_category_button: gtk4::Button,
    pub(crate) delete_category_button: gtk4::Button,
    pub(crate) mark_category_button: gtk4::Button,
    pub(crate) unmark_category_button: gtk4::Button,
    /// 磁贴序号 → photo id（换图/点击索引解析；与 FlowBox 子序一致）。
    pub(crate) tile_ids: Rc<RefCell<Vec<String>>>,
    /// 查看器叠层（页内可见性切换，非第二窗）。
    pub(crate) viewer: gtk4::Box,
    pub(crate) viewer_image: gtk4::Picture,
    pub(crate) viewer_detail: gtk4::Label,
    pub(crate) items: Rc<RefCell<Vec<PhotoItem>>>,
    pub(crate) exhausted: Rc<RefCell<bool>>,
    pub(crate) context: VisionPageContext,
}

impl VisionPage {
    /// 构建（壳层在栈页装配时调用；接线在 build 内完成）。
    pub fn build(context: &VisionPageContext) -> Self {
        let (page, hint) = page_header("图片", "照片时间线 · 缩略图网格（只读首批）", &[]);

        let (card, slot) = section("照片");
        // 工具行：刷新 + 计数（页头动作按钮不可引出——page_header 不回传句柄，
        // 按钮自制同媒体页范式）。
        let tools = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let refresh_button = gtk4::Button::with_label("刷新");
        refresh_button.add_css_class("hermitix-btn");
        // 浏览模式按钮（相册/分类；时间线=取消高亮的默认态）。
        let albums_button = gtk4::Button::with_label("相册");
        albums_button.add_css_class("hermitix-btn-ghost");
        let categories_button = gtk4::Button::with_label("分类");
        categories_button.add_css_class("hermitix-btn-ghost");
        let tags_button = gtk4::Button::with_label("标签");
        tags_button.add_css_class("hermitix-btn-ghost");
        let upload_button = gtk4::Button::with_label("上传");
        upload_button.add_css_class("hermitix-btn");
        let trash_button = gtk4::Button::with_label("回收站");
        trash_button.add_css_class("hermitix-btn-ghost");
        tools.append(&albums_button);
        tools.append(&categories_button);
        tools.append(&tags_button);
        tools.append(&trash_button);
        tools.append(&upload_button);
        let count_label = gtk4::Label::new(Some(&empty_text()));
        count_label.set_halign(gtk4::Align::Start);
        count_label.add_css_class("hermitix-caption");
        count_label.set_hexpand(true);
        tools.append(&refresh_button);
        tools.append(&count_label);
        let upload_status = gtk4::Label::new(None);
        upload_status.set_halign(gtk4::Align::Start);
        upload_status.add_css_class("hermitix-caption");
        upload_status.set_visible(false);
        tools.append(&upload_status);
        // M7-a 相册批工具行（相册名输入 + 新建/重命名/删除；重命名与删除对当前筛选相册）。
        let album_tools = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        album_tools.add_css_class("hermitix-media-card");
        let album_name_entry = gtk4::Entry::new();
        album_name_entry.set_placeholder_text(Some("相册名字"));
        album_name_entry.set_hexpand(true);
        let create_album_button = gtk4::Button::with_label("新建相册");
        create_album_button.add_css_class("hermitix-btn");
        let rename_album_button = gtk4::Button::with_label("重命名");
        rename_album_button.add_css_class("hermitix-btn-ghost");
        let delete_album_button = gtk4::Button::with_label("删除相册");
        delete_album_button.add_css_class("hermitix-btn-ghost");
        album_tools.append(&album_name_entry);
        album_tools.append(&create_album_button);
        album_tools.append(&rename_album_button);
        album_tools.append(&delete_album_button);
        let add_to_album_button = gtk4::Button::with_label("加入相册");
        add_to_album_button.add_css_class("hermitix-btn-ghost");
        let remove_from_album_button = gtk4::Button::with_label("移出相册");
        remove_from_album_button.add_css_class("hermitix-btn-ghost");
        album_tools.append(&add_to_album_button);
        album_tools.append(&remove_from_album_button);
        slot.append(&album_tools);
        // M7-d 分类批工具行（名字输入 + 新建/重命名/删除 + 打标/去标；重命名/删除/打标/去标对当前筛选分类）。
        let category_tools = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        category_tools.add_css_class("hermitix-media-card");
        let category_name_entry = gtk4::Entry::new();
        category_name_entry.set_placeholder_text(Some("分类名字"));
        category_name_entry.set_hexpand(true);
        let create_category_button = gtk4::Button::with_label("新建分类");
        create_category_button.add_css_class("hermitix-btn");
        let rename_category_button = gtk4::Button::with_label("重命名");
        rename_category_button.add_css_class("hermitix-btn-ghost");
        let delete_category_button = gtk4::Button::with_label("删除分类");
        delete_category_button.add_css_class("hermitix-btn-ghost");
        let mark_category_button = gtk4::Button::with_label("打标");
        mark_category_button.add_css_class("hermitix-btn-ghost");
        let unmark_category_button = gtk4::Button::with_label("去标");
        unmark_category_button.add_css_class("hermitix-btn-ghost");
        category_tools.append(&category_name_entry);
        category_tools.append(&create_category_button);
        category_tools.append(&rename_category_button);
        category_tools.append(&delete_category_button);
        category_tools.append(&mark_category_button);
        category_tools.append(&unmark_category_button);
        slot.append(&category_tools);
        // M7-e 标签批工具行（标签输入 + 打标签；目标=查看器照片）。
        let tag_tools = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        tag_tools.add_css_class("hermitix-media-card");
        let tag_name_entry = gtk4::Entry::new();
        tag_name_entry.set_placeholder_text(Some("标签（顿号/逗号分隔，一次最多 10 个）"));
        tag_name_entry.set_hexpand(true);
        let add_tags_button = gtk4::Button::with_label("打标签");
        add_tags_button.add_css_class("hermitix-btn-ghost");
        tag_tools.append(&tag_name_entry);
        tag_tools.append(&add_tags_button);
        slot.append(&tag_tools);
        // M7-h 批量工具条（多选态可见；三项操作+计数+退出）。
        let batch_bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        batch_bar.add_css_class("hermitix-media-card");
        batch_bar.set_visible(false);
        let batch_count_label = gtk4::Label::new(Some("已选 0 张"));
        batch_count_label.add_css_class("hermitix-caption");
        batch_count_label.set_hexpand(true);
        let batch_add_button = gtk4::Button::with_label("批量加入相册");
        batch_add_button.add_css_class("hermitix-btn-ghost");
        let batch_remove_button = gtk4::Button::with_label("批量移出相册");
        batch_remove_button.add_css_class("hermitix-btn-ghost");
        let batch_delete_button = gtk4::Button::with_label("批量删除");
        batch_delete_button.add_css_class("hermitix-btn-ghost");
        let batch_cancel_button = gtk4::Button::with_label("退出多选");
        batch_cancel_button.add_css_class("hermitix-btn-ghost");
        batch_bar.append(&batch_count_label);
        batch_bar.append(&batch_add_button);
        batch_bar.append(&batch_remove_button);
        batch_bar.append(&batch_delete_button);
        batch_bar.append(&batch_cancel_button);
        slot.append(&batch_bar);

        let slideshow_start_button = gtk4::Button::with_label("放映");
        slideshow_start_button.add_css_class("hermitix-btn-ghost");
        tools.append(&slideshow_start_button);
        let select_mode_button = gtk4::Button::with_label("多选");
        select_mode_button.add_css_class("hermitix-btn-ghost");
        tools.append(&select_mode_button);
        let grid = gtk4::FlowBox::new();
        grid.set_max_children_per_line(4);
        grid.set_min_children_per_line(2);
        grid.set_column_spacing(10);
        grid.set_row_spacing(10);
        grid.set_vexpand(true);
        slot.append(&tools);
        // 筛选横幅（默认隐藏；应用筛选后可见 + 清除入口）。
        let filter_banner = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        filter_banner.add_css_class("hermitix-media-card");
        filter_banner.set_visible(false);
        let filter_label = gtk4::Label::new(None);
        filter_label.set_halign(gtk4::Align::Start);
        filter_label.set_hexpand(true);
        filter_label.add_css_class("hermitix-body");
        let filter_clear = gtk4::Button::with_label("清除筛选");
        filter_clear.add_css_class("hermitix-btn-ghost");
        filter_banner.append(&filter_label);
        filter_banner.append(&filter_clear);
        slot.append(&filter_banner);
        slot.append(&grid);
        // 浏览列表（相册/分类模式；默认隐藏）。
        let browse_title = gtk4::Label::new(None);
        browse_title.set_halign(gtk4::Align::Start);
        browse_title.add_css_class("hermitix-caption");
        let browse_list = gtk4::ListBox::new();
        browse_list.add_css_class("hermitix-list");
        browse_list.set_visible(false);
        slot.append(&browse_title);
        slot.append(&browse_list);

        let more_button = gtk4::Button::with_label("加载更多");
        more_button.add_css_class("hermitix-btn-ghost");
        more_button.set_halign(gtk4::Align::Start);
        slot.append(&more_button);
        page.append(&card);

        // —— 查看器叠层（默认隐藏；叠在页面根部之上，返回即隐藏）——
        let viewer = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        viewer.add_css_class("hermitix-reader-panel");
        viewer.set_visible(false);
        let viewer_image = gtk4::Picture::new();
        viewer_image.set_hexpand(true);
        viewer_image.set_vexpand(true);
        viewer_image.set_can_shrink(true);
        let viewer_detail = gtk4::Label::new(None);
        viewer_detail.set_halign(gtk4::Align::Start);
        viewer_detail.set_wrap(true);
        viewer_detail.add_css_class("hermitix-body");
        let back_button = gtk4::Button::with_label("返回网格");
        back_button.add_css_class("hermitix-btn-ghost");
        back_button.set_halign(gtk4::Align::Start);
        // 删除按钮（查看器内；D-VIS-01 服务端硬删不可逆 → 两步确认）。
        let viewer_delete = gtk4::Button::with_label("删除");
        viewer_delete.add_css_class("hermitix-btn-ghost");
        viewer_delete.set_halign(gtk4::Align::Start);
        let viewer_buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        viewer_buttons.append(&viewer_delete);
        viewer_buttons.append(&back_button);
        viewer.append(&viewer_image);
        viewer.append(&viewer_detail);
        viewer.append(&viewer_buttons);
        page.append(&viewer);

        // —— M7-f 放映叠加层（默认隐藏；图片/标题/进度/五钮）——
        let slideshow_bar = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        slideshow_bar.add_css_class("hermitix-reader-panel");
        slideshow_bar.set_visible(false);
        slideshow_bar.set_hexpand(true);
        slideshow_bar.set_vexpand(true);
        let slideshow_image = gtk4::Picture::new();
        slideshow_image.set_hexpand(true);
        slideshow_image.set_vexpand(true);
        slideshow_image.set_can_shrink(true);
        let slideshow_caption = gtk4::Label::new(None);
        slideshow_caption.set_halign(gtk4::Align::Start);
        slideshow_caption.add_css_class("hermitix-body");
        let slideshow_progress = gtk4::ProgressBar::new();
        let slideshow_buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let slideshow_toggle_button = gtk4::Button::with_label("暂停");
        slideshow_toggle_button.add_css_class("hermitix-btn");
        let slideshow_prev_button = gtk4::Button::with_label("上一张");
        slideshow_prev_button.add_css_class("hermitix-btn-ghost");
        let slideshow_next_button = gtk4::Button::with_label("下一张");
        slideshow_next_button.add_css_class("hermitix-btn-ghost");
        let slideshow_stop_button = gtk4::Button::with_label("退出放映");
        slideshow_stop_button.add_css_class("hermitix-btn-ghost");
        slideshow_buttons.append(&slideshow_toggle_button);
        slideshow_buttons.append(&slideshow_prev_button);
        slideshow_buttons.append(&slideshow_next_button);
        slideshow_buttons.append(&slideshow_stop_button);
        // 配置行（间隔/顺序/循环/解说；变更即提交，下次开始放映生效）。
        let config_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let interval_list = gtk4::StringList::new(&["3 秒", "5 秒", "10 秒", "30 秒"]);
        let config_interval = gtk4::DropDown::new(Some(interval_list), None::<gtk4::Expression>);
        config_interval.set_selected(1);
        let order_list = gtk4::StringList::new(&["顺序播放", "乱序播放"]);
        let config_order = gtk4::DropDown::new(Some(order_list), None::<gtk4::Expression>);
        config_order.set_selected(0);
        let config_loop = gtk4::CheckButton::with_label("循环");
        config_loop.set_active(true);
        let config_captions = gtk4::CheckButton::with_label("解说");
        config_captions.set_active(true);
        config_row.append(&config_interval);
        config_row.append(&config_order);
        config_row.append(&config_loop);
        config_row.append(&config_captions);
        slideshow_bar.append(&slideshow_image);
        slideshow_bar.append(&config_row);
        slideshow_bar.append(&slideshow_caption);
        slideshow_bar.append(&slideshow_progress);
        slideshow_bar.append(&slideshow_buttons);
        page.append(&slideshow_bar);

        let page_handle = Self {
            page,
            grid: grid.clone(),
            count_label: count_label.clone(),
            hint: hint.clone(),
            more_button: more_button.clone(),
            upload_button: upload_button.clone(),
            upload_status: upload_status.clone(),
            browse_list: browse_list.clone(),
            browse_title: browse_title.clone(),
            albums_button: albums_button.clone(),
            categories_button: categories_button.clone(),
            filter_banner: filter_banner.clone(),
            filter_label: filter_label.clone(),
            viewer_delete: viewer_delete.clone(),
            delete_armed: Rc::new(std::cell::Cell::new(false)),
            viewer_id: Rc::new(RefCell::new(None)),
            mode: Rc::new(std::cell::Cell::new(ViewMode::Timeline)),
            browse_ids: Rc::new(RefCell::new(Vec::new())),
            filter: Rc::new(RefCell::new(None)),
            album_name_entry: album_name_entry.clone(),
            create_album_button: create_album_button.clone(),
            rename_album_button: rename_album_button.clone(),
            delete_album_button: delete_album_button.clone(),
            add_to_album_button: add_to_album_button.clone(),
            remove_from_album_button: remove_from_album_button.clone(),
            slideshow_bar: slideshow_bar.clone(),
            slideshow_image: slideshow_image.clone(),
            slideshow_caption: slideshow_caption.clone(),
            slideshow_progress: slideshow_progress.clone(),
            slideshow_toggle_button: slideshow_toggle_button.clone(),
            slideshow_prev_button: slideshow_prev_button.clone(),
            slideshow_next_button: slideshow_next_button.clone(),
            slideshow_stop_button: slideshow_stop_button.clone(),
            slideshow_start_button: slideshow_start_button.clone(),
            slideshow_ticking: Rc::new(std::cell::Cell::new(false)),
            selecting: Rc::new(std::cell::Cell::new(false)),
            selected_ids: Rc::new(RefCell::new(Vec::new())),
            select_mode_button: select_mode_button.clone(),
            batch_bar: batch_bar.clone(),
            batch_count_label: batch_count_label.clone(),
            batch_add_button: batch_add_button.clone(),
            batch_remove_button: batch_remove_button.clone(),
            batch_delete_button: batch_delete_button.clone(),
            batch_cancel_button: batch_cancel_button.clone(),
            config_interval: config_interval.clone(),
            config_order: config_order.clone(),
            config_loop: config_loop.clone(),
            config_captions: config_captions.clone(),
            tag_name_entry: tag_name_entry.clone(),
            add_tags_button: add_tags_button.clone(),
            category_name_entry: category_name_entry.clone(),
            create_category_button: create_category_button.clone(),
            rename_category_button: rename_category_button.clone(),
            delete_category_button: delete_category_button.clone(),
            mark_category_button: mark_category_button.clone(),
            unmark_category_button: unmark_category_button.clone(),
            tile_ids: Rc::new(RefCell::new(Vec::new())),
            viewer: viewer.clone(),
            viewer_image: viewer_image.clone(),
            viewer_detail: viewer_detail.clone(),
            items: Rc::new(RefCell::new(Vec::new())),
            exhausted: Rc::new(RefCell::new(false)),
            context: context.clone(),
        };
        page_handle.wire(
            grid,
            refresh_button,
            BrowseButtons {
                albums_button,
                categories_button,
                tags_button,
                trash_button,
                filter_clear,
            },
            more_button,
            back_button,
        );
        page_handle.wire_album_tools();
        page_handle.wire_category_tools();
        page_handle.wire_tag_tools();
        page_handle.wire_slideshow();
        page_handle.wire_batch();
        page_handle
    }

    /// 信号接线（刷新/磁贴开查看器/加载更多翻页/查看器返回）。
    /// M7-a 相册批接线（新建/重命名/删除；重命名与删除的目标=当前筛选相册）。
    fn wire_album_tools(&self) {
        let for_create = self.clone();
        let entry_for_create = self.album_name_entry.clone();
        self.create_album_button.connect_clicked(move |_| {
            match album_name_guard(&entry_for_create.text()) {
                Some(name) => for_create.request(VisionRequest::CreateAlbum { name }),
                None => for_create.hint.set_text("相册名字不能为空（未发起请求）"),
            }
        });
        // 重命名/删除对当前筛选相册（相册浏览行点击=筛选，banner 即目标）。
        let for_rename = self.clone();
        let entry_for_rename = self.album_name_entry.clone();
        self.rename_album_button.connect_clicked(move |_| {
            let name = entry_for_rename.text().to_string();
            match (current_album_filter(&for_rename), album_name_guard(&name)) {
                (Some(id), Some(name)) => {
                    for_rename.request(VisionRequest::RenameAlbum { id, name })
                }
                (None, _) => for_rename.hint.set_text("请先点选一个相册（相册列表行）"),
                (_, None) => for_rename.hint.set_text("新相册名不能为空（未发起请求）"),
            }
        });
        let for_delete = self.clone();
        self.delete_album_button.connect_clicked(move |_| {
            match current_album_filter(&for_delete) {
                Some(id) => for_delete.request(VisionRequest::DeleteAlbum { id }),
                None => for_delete.hint.set_text("请先点选一个相册（相册列表行）"),
            }
        });
        // M7-b membership：查看器照片 ↔ 当前筛选相册。
        let for_add = self.clone();
        self.add_to_album_button.connect_clicked(move |_| {
            let album = current_album_filter(&for_add);
            let photo = for_add.viewer_id.borrow().clone();
            match membership_target(album, photo) {
                Some((album_id, photo_id)) => {
                    for_add.request(VisionRequest::AddPhotoToAlbum { album_id, photo_id })
                }
                None => {
                    let msg = membership_hint(
                        current_album_filter(&for_add),
                        for_add.viewer_id.borrow().clone(),
                    );
                    for_add.hint.set_text(&msg);
                }
            }
        });
        let for_remove = self.clone();
        self.remove_from_album_button.connect_clicked(move |_| {
            let album = current_album_filter(&for_remove);
            let photo = for_remove.viewer_id.borrow().clone();
            match membership_target(album, photo) {
                Some((album_id, photo_id)) => {
                    for_remove.request(VisionRequest::RemovePhotoFromAlbum { album_id, photo_id })
                }
                None => {
                    let msg = membership_hint(
                        current_album_filter(&for_remove),
                        for_remove.viewer_id.borrow().clone(),
                    );
                    for_remove.hint.set_text(&msg);
                }
            }
        });
    }

    /// M7-f 放映批接线（开始/切换/步进/退出 + 500ms tick；UI 不识放映语义）。
    fn wire_slideshow(&self) {
        let for_start = self.clone();
        self.slideshow_start_button.connect_clicked(move |_| {
            for_start.slideshow_ticking.set(true);
            for_start.request(VisionRequest::StartSlideshow);
        });
        let for_toggle = self.clone();
        self.slideshow_toggle_button.connect_clicked(move |_| {
            for_toggle.request(VisionRequest::SlideshowToggle);
        });
        let for_prev = self.clone();
        self.slideshow_prev_button.connect_clicked(move |_| {
            for_prev.request(VisionRequest::SlideshowStep { forward: false });
        });
        let for_next = self.clone();
        self.slideshow_next_button.connect_clicked(move |_| {
            for_next.request(VisionRequest::SlideshowStep { forward: true });
        });
        let for_stop = self.clone();
        self.slideshow_stop_button.connect_clicked(move |_| {
            for_stop.slideshow_ticking.set(false);
            for_stop.request(VisionRequest::SlideshowStop);
        });
        // 配置变更即提交（共用一个提交动作；v1 下次开始放映生效）。
        let for_cfg = self.clone();
        let interval_for_cfg = self.config_interval.clone();
        let order_for_cfg = self.config_order.clone();
        let loop_for_cfg = self.config_loop.clone();
        let captions_for_cfg = self.config_captions.clone();
        let submit_cfg = move || {
            for_cfg.request(VisionRequest::SlideshowConfig {
                interval_secs: interval_secs_at(interval_for_cfg.selected()),
                shuffle: order_for_cfg.selected() == 1,
                loop_on: loop_for_cfg.is_active(),
                captions_on: captions_for_cfg.is_active(),
                fade: true,
            });
        };
        let submit_for_interval = submit_cfg.clone();
        self.config_interval
            .connect_selected_item_notify(move |_| submit_for_interval());
        let submit_for_order = submit_cfg.clone();
        self.config_order
            .connect_selected_item_notify(move |_| submit_for_order());
        let submit_for_loop = submit_cfg.clone();
        self.config_loop.connect_toggled(move |_| submit_for_loop());
        let submit_for_captions = submit_cfg;
        self.config_captions
            .connect_toggled(move |_| submit_for_captions());
        // tick：放映态且 ticking=Continue；否则一次性 Break（防僵尸计时器）。
        let ticker = self.clone();
        gtk4::glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
            if ticker.slideshow_ticking.get() {
                ticker.request(VisionRequest::SlideshowTick { delta_ms: 500 });
                gtk4::glib::ControlFlow::Continue
            } else {
                gtk4::glib::ControlFlow::Break
            }
        });
    }

    /// 选中/取消选中（同步计数与磁贴勾标）。
    pub(crate) fn toggle_selected(&self, id: &str) {
        let mut selected = self.selected_ids.borrow_mut();
        let now_selected = if let Some(pos) = selected.iter().position(|item| item == id) {
            selected.remove(pos);
            false
        } else {
            selected.push(id.to_string());
            true
        };
        drop(selected);
        let count = self.selected_ids.borrow().len();
        self.batch_count_label.set_text(&batch_count_line(count));
        self.set_tile_selected_mark(id, now_selected);
    }

    /// 磁贴勾标（caption 前缀 ✓ ；复用磁贴内层 Label）。
    fn set_tile_selected_mark(&self, id: &str, selected: bool) {
        let index = {
            let ids = self.tile_ids.borrow();
            ids.iter().position(|tile| tile == id)
        };
        let Some(index) = index else { return };
        let Some(child) = self.grid.child_at_index(index as i32) else {
            return;
        };
        let Some(tile) = child
            .child()
            .and_then(|inner| inner.downcast::<gtk4::Box>().ok())
        else {
            return;
        };
        let Some(first) = tile.first_child() else {
            return;
        };
        let Ok(label) = first.downcast::<gtk4::Label>() else {
            return;
        };
        let item = {
            let items = self.items.borrow();
            items.iter().find(|item| item.id == id).cloned()
        };
        if let Some(item) = item {
            let prefix = if selected { "✓ " } else { "" };
            label.set_text(&format!("{prefix}{}", tile_caption(&item)));
        }
    }

    /// M7-h 批量批接线（多选态切换 + 三项批量操作 + 退出；目标=当前筛选相册）。
    fn wire_batch(&self) {
        let for_mode = self.clone();
        self.select_mode_button.connect_clicked(move |_| {
            let on = !for_mode.selecting.get();
            for_mode.selecting.set(on);
            for_mode.sync_select_mode();
        });
        let for_add = self.clone();
        self.batch_add_button.connect_clicked(move |_| {
            match (current_album_filter(&for_add), for_add.selected_snapshot()) {
                (Some(_), Some(photo_ids)) if !photo_ids.is_empty() => {
                    for_add.request(VisionRequest::BatchAddToAlbum { photo_ids })
                }
                (None, _) => for_add.hint.set_text("请先点选一个相册（相册列表行）"),
                _ => for_add.hint.set_text("选中集为空（先在网格点多选照片）"),
            }
        });
        let for_remove = self.clone();
        self.batch_remove_button.connect_clicked(move |_| {
            match (
                current_album_filter(&for_remove),
                for_remove.selected_snapshot(),
            ) {
                (Some(_), Some(photo_ids)) if !photo_ids.is_empty() => {
                    for_remove.request(VisionRequest::BatchRemoveFromAlbum { photo_ids })
                }
                (None, _) => for_remove.hint.set_text("请先点选一个相册（相册列表行）"),
                _ => for_remove.hint.set_text("选中集为空（先在网格点多选照片）"),
            }
        });
        let for_del = self.clone();
        self.batch_delete_button.connect_clicked(move |_| {
            match for_del.selected_snapshot() {
                Some(photo_ids) if !photo_ids.is_empty() => {
                    // D-VIS-01：服务端硬删不可逆 → 两步确认（再点一次即删）。
                    if for_del.delete_armed.get() {
                        for_del.request(VisionRequest::BatchDeletePhotos { photo_ids });
                        for_del.delete_armed.set(false);
                        for_del.batch_delete_button.set_label("批量删除");
                    } else {
                        for_del.delete_armed.set(true);
                        for_del.batch_delete_button.set_label("再点一次确认删除");
                    }
                }
                _ => for_del.hint.set_text("选中集为空（先在网格点多选照片）"),
            }
        });
        let for_cancel = self.clone();
        let cancel_button = self.batch_cancel_button.clone();
        cancel_button.connect_clicked(move |_| {
            for_cancel.selecting.set(false);
            for_cancel.sync_select_mode();
        });
    }

    /// 多选态同步（批量条显隐 + 选中集清空 + 计数行 + 按钮文案复位）。
    fn sync_select_mode(&self) {
        let on = self.selecting.get();
        self.batch_bar.set_visible(on);
        if !on {
            self.selected_ids.borrow_mut().clear();
            self.delete_armed.set(false);
            self.batch_delete_button.set_label("批量删除");
        }
        let count = self.selected_ids.borrow().len();
        self.batch_count_label.set_text(&batch_count_line(count));
    }

    /// 选中集快照（多选态外=None；调用方负责空集引导）。
    pub(crate) fn selected_snapshot(&self) -> Option<Vec<String>> {
        self.selecting
            .get()
            .then(|| self.selected_ids.borrow().clone())
    }

    /// 放映叠加层显隐（显=盖网格；隐=回网格）。
    fn show_slideshow(&self) {
        self.mode.set(ViewMode::Slideshow);
        self.slideshow_bar.set_visible(true);
    }

    fn hide_slideshow(&self) {
        self.slideshow_bar.set_visible(false);
        if self.mode.get() == ViewMode::Slideshow {
            self.mode.set(ViewMode::Timeline);
        }
    }

    /// M7-e 标签批接线（打标签；目标=查看器照片；空解析=不发起请求）。
    fn wire_tag_tools(&self) {
        let for_tags = self.clone();
        let entry_for_tags = self.tag_name_entry.clone();
        self.add_tags_button.connect_clicked(move |_| {
            let tags = parse_tag_list(&entry_for_tags.text());
            let photo = for_tags.viewer_id.borrow().clone();
            match (photo, tags.is_empty()) {
                (Some(photo_id), false) => {
                    for_tags.request(VisionRequest::AddPhotoTags { photo_id, tags })
                }
                (None, _) => for_tags.hint.set_text("请先打开一张照片（查看器）"),
                (Some(_), true) => for_tags.hint.set_text("标签输入不能为空（未发起请求）"),
            }
        });
    }

    /// M7-d 分类批接线（新建/重命名/删除/打标/去标）。
    fn wire_category_tools(&self) {
        let for_create = self.clone();
        let entry_for_create = self.category_name_entry.clone();
        self.create_category_button.connect_clicked(move |_| {
            match album_name_guard(&entry_for_create.text()) {
                Some(name) => for_create.request(VisionRequest::CreateCategory { name }),
                None => for_create.hint.set_text("分类名字不能为空（未发起请求）"),
            }
        });
        let for_rename = self.clone();
        let entry_for_rename = self.category_name_entry.clone();
        self.rename_category_button.connect_clicked(move |_| {
            let name = entry_for_rename.text().to_string();
            match (
                current_category_filter(&for_rename),
                album_name_guard(&name),
            ) {
                (Some(id), Some(name)) => {
                    for_rename.request(VisionRequest::RenameCategory { id, name })
                }
                (None, _) => for_rename.hint.set_text("请先点选一个分类（分类列表行）"),
                (_, None) => for_rename.hint.set_text("新分类名不能为空（未发起请求）"),
            }
        });
        let for_delete = self.clone();
        self.delete_category_button.connect_clicked(move |_| {
            match current_category_filter(&for_delete) {
                Some(id) => for_delete.request(VisionRequest::DeleteCategory { id }),
                None => for_delete.hint.set_text("请先点选一个分类（分类列表行）"),
            }
        });
        // 打标/去标：目标=当前筛选分类 + 查看器照片（同 membership 语义）。
        let for_mark = self.clone();
        self.mark_category_button.connect_clicked(move |_| {
            let category = current_category_filter(&for_mark);
            let photo = for_mark.viewer_id.borrow().clone();
            match membership_target(category, photo) {
                Some((category_id, photo_id)) => {
                    for_mark.request(VisionRequest::MarkPhotoCategory {
                        category_id,
                        photo_id,
                    })
                }
                None => {
                    let msg = membership_hint(
                        current_category_filter(&for_mark),
                        for_mark.viewer_id.borrow().clone(),
                    );
                    for_mark.hint.set_text(&msg);
                }
            }
        });
        let for_unmark = self.clone();
        self.unmark_category_button.connect_clicked(move |_| {
            let category = current_category_filter(&for_unmark);
            let photo = for_unmark.viewer_id.borrow().clone();
            match membership_target(category, photo) {
                Some((category_id, photo_id)) => {
                    for_unmark.request(VisionRequest::UnmarkPhotoCategory {
                        category_id,
                        photo_id,
                    })
                }
                None => {
                    let msg = membership_hint(
                        current_category_filter(&for_unmark),
                        for_unmark.viewer_id.borrow().clone(),
                    );
                    for_unmark.hint.set_text(&msg);
                }
            }
        });
    }

    fn wire(
        &self,
        grid: gtk4::FlowBox,
        refresh_button: gtk4::Button,
        browse: BrowseButtons,
        more_button: gtk4::Button,
        back_button: gtk4::Button,
    ) {
        self.hint.set_text(&empty_text());
        let for_refresh = self.clone();
        refresh_button.connect_clicked(move |_| {
            for_refresh.request(VisionRequest::Refresh);
        });
        // 浏览模式按钮（重复点击=幂等重取）。
        let for_trash = self.clone();
        browse.trash_button.connect_clicked(move |_| {
            for_trash.request(VisionRequest::BrowseTrash);
        });
        let for_albums = self.clone();
        let albums_button = browse.albums_button.clone();
        albums_button.connect_clicked(move |_| {
            for_albums.request(VisionRequest::BrowseAlbums);
        });
        let for_categories = self.clone();
        let categories_button = browse.categories_button.clone();
        categories_button.connect_clicked(move |_| {
            for_categories.request(VisionRequest::BrowseCategories);
        });
        let for_tags = self.clone();
        let tags_button = browse.tags_button.clone();
        tags_button.connect_clicked(move |_| {
            // 标签按图库归属：当前筛选相册的 id 即 gallery_id（时间线筛选同源）；
            // 无筛选=无图库上下文，显式提示先选相册（禁瞎传空 id 让桥猜）。
            let picked = for_tags
                .filter
                .borrow()
                .clone()
                .filter(|(kind, id, _)| *kind == FilterKind::Album && !id.trim().is_empty())
                .map(|(_, id, _)| id);
            match picked {
                Some(gallery_id) => for_tags.request(VisionRequest::LoadGalleryTags { gallery_id }),
                None => for_tags
                    .hint
                    .set_text("请先点选相册行（标签按图库归属；无筛选=无图库上下文）"),
            }
        });
        let for_clear = self.clone();
        let filter_clear = browse.filter_clear.clone();
        filter_clear.connect_clicked(move |_| {
            for_clear.request(VisionRequest::ClearFilter);
        });
        // 上传入口：FileDialog（GTK 4.10+ 非 deprecated 文件选择；异步 future）
        // 选路 → UploadFile 请求。OS 级选择器不可省（应用内无自造文件树）。
        let for_upload = self.clone();
        let page_root = self.page.clone();
        self.upload_button.connect_clicked(move |_| {
            let dialog = gtk4::FileDialog::new();
            dialog.set_title("选择要上传的图片");
            dialog.set_modal(true);
            let page_for_pick = for_upload.clone();
            let page_root_for_pick = page_root.clone();
            // 父窗=运行时 toplevel（壳层 ApplicationWindow；root() 挂树后才非空）。
            let parent = page_root_for_pick.root().and_downcast::<gtk4::Window>();
            gtk4::glib::spawn_future_local(async move {
                match dialog.open_future(parent.as_ref()).await {
                    Ok(file) => {
                        if let Some(path) = file.path() {
                            page_for_pick.request(VisionRequest::UploadFile {
                                path: path.to_string_lossy().to_string(),
                            });
                        }
                    }
                    Err(error) => {
                        // 用户取消=Error::is_cancelled()？GTK 落 GLibError 取消族；
                        // 一律按「未选择」处理，不进态行噪音。
                        // 取消/关闭（GTK DialogError 取消族）= 未选择，不进态行噪音。
                        let dismissed = error.matches(gtk4::DialogError::Cancelled)
                            || error.matches(gtk4::DialogError::Dismissed);
                        if !dismissed {
                            page_for_pick
                                .upload_status
                                .set_text(&format!("选择文件失败：{error}"));
                            page_for_pick.upload_status.set_visible(true);
                        }
                    }
                }
            });
        });
        // 查看器删除：两步确认（armed 态仅存活于当前查看器会话）。
        let for_delete = self.clone();
        let delete_arm = self.delete_armed.clone();
        let delete_btn = self.viewer_delete.clone();
        self.viewer_delete.connect_clicked(move |_| {
            if !delete_arm.get() {
                delete_arm.set(true);
                delete_btn.set_label(delete_confirm_label(true));
                for_delete
                    .hint
                    .set_text("删除不可撤销（服务端硬删）：再点一次确认");
                return;
            }
            delete_arm.set(false);
            delete_btn.set_label(delete_confirm_label(false));
            let Some(id) = for_delete.viewer_photo_id() else {
                for_delete
                    .hint
                    .set_text("当前查看器无照片 id（异常态，禁删除）");
                return;
            };
            for_delete.request(VisionRequest::DeletePhoto { id });
        });
        // 磁贴点击：child-activated 带 flowbox child → 序号解析 id。
        let page_for_tile = self.clone();
        let tile_ids_for_tile = self.tile_ids.clone();
        grid.connect_child_activated(move |_, child| {
            let index = child.index();
            let ids = tile_ids_for_tile.borrow();
            if let Some(id) = ids.get(index as usize) {
                if page_for_tile.selecting.get() {
                    page_for_tile.toggle_selected(id.as_str());
                } else {
                    page_for_tile.request(VisionRequest::OpenPhoto { id: id.clone() });
                }
            }
        });
        // 浏览行点击：设筛选并回时间线模式（桥负责 تطبيق 筛选重取）。
        let page_for_browse = self.clone();
        let browse_ids_for_row = self.browse_ids.clone();
        self.browse_list.connect_row_activated(move |_, row| {
            let rows = browse_ids_for_row.borrow();
            if let Some((kind, id, label)) = rows.get(row.index() as usize) {
                page_for_browse.request(VisionRequest::SetFilter {
                    kind: *kind,
                    id: id.clone(),
                    label: label.clone(),
                });
            }
        });
        let page_for_more = self.clone();
        more_button.connect_clicked(move |_| {
            if !*page_for_more.exhausted.borrow() {
                page_for_more.request(VisionRequest::LoadMore);
            }
        });
        let page_for_back = self.clone();
        let back_armed = self.delete_armed.clone();
        let back_delete = self.viewer_delete.clone();
        back_button.connect_clicked(move |_| {
            page_for_back.viewer.set_visible(false);
            // 关查看器即复位两步确认（禁留跨照片的已武装态）。
            back_armed.set(false);
            back_delete.set_label(delete_confirm_label(false));
        });
    }

    /// 请求投递（闭包每次产新 sender；app 桥回合主循环）。
    pub(crate) fn request(&self, request: VisionRequest) {
        let (tx, rx) = async_channel::bounded::<VisionEvent>(1);
        (self.context.on_request)(request, tx);
        let page = self.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(event) = rx.recv().await {
                page.apply_event(event);
            }
        });
    }

    /// 事件回合（生产事件只从 VisionEvent 来；冒烟注入同入口）。
    pub fn apply_event(&self, event: VisionEvent) {
        match event {
            VisionEvent::PageLoaded { items, appended } => {
                if !appended {
                    self.show_timeline();
                    self.tile_ids.borrow_mut().clear();
                    self.items.borrow_mut().clear();
                    clear_flowbox(&self.grid);
                    *self.exhausted.borrow_mut() = false;
                }
                let last_len = items.len();
                for item in &items {
                    let tile = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
                    tile.add_css_class("hermitix-media-card");
                    tile.set_size_request(140, 100);
                    let caption = gtk4::Label::new(Some(&tile_caption(item)));
                    caption.set_halign(gtk4::Align::Start);
                    caption.add_css_class("hermitix-caption");
                    tile.append(&caption);
                    self.grid.append(&tile);
                    self.tile_ids.borrow_mut().push(item.id.clone());
                    self.items.borrow_mut().push(item.clone());
                }
                let total = self.items.borrow().len();
                self.count_label.set_text(&loaded_count_line(total));
                if appended {
                    *self.exhausted.borrow_mut() = !can_load_more(last_len, DEFAULT_PAGE_LIMIT);
                    if *self.exhausted.borrow() {
                        self.hint.set_text(&exhausted_text());
                        self.more_button.set_sensitive(false);
                    }
                }
            }
            VisionEvent::ThumbReady { id, path } => {
                self.set_tile_image(&id, &path);
            }
            VisionEvent::FilterApplied { kind, id, label } => {
                *self.filter.borrow_mut() = Some((kind, id, label));
                self.sync_filter_banner();
            }
            VisionEvent::FilterCleared => {
                *self.filter.borrow_mut() = None;
                self.sync_filter_banner();
            }
            VisionEvent::AlbumsLoaded { rows } => {
                self.show_browse(ViewMode::Albums, rows);
            }
            VisionEvent::CategoriesLoaded { rows } => {
                self.show_browse(ViewMode::Categories, rows);
            }
            VisionEvent::AlbumMembershipChanged {
                album_id,
                photo_id,
                added,
            } => {
                let _ = (album_id.as_str(), photo_id.as_str());
                self.hint.set_text(if added {
                    "已加入相册（本地累积先行，在线 ack 尽力）"
                } else {
                    "已移出相册（本地累积先行，在线 ack 尽力）"
                });
                // 相册筛选态下回刷时间线（成员变化即时反映）。
                if current_album_filter(self).is_some() {
                    self.request(VisionRequest::Refresh);
                }
            }
            VisionEvent::AlbumMutated { op } => {
                // 写后回刷相册清单（本地累积态即时反映；空名守卫失败不进此臂）。
                self.hint.set_text(&format!("{op}完成"));
                self.request(VisionRequest::BrowseAlbums);
            }
            VisionEvent::CategoryMutated { op } => {
                self.hint.set_text(&format!("{op}完成"));
                self.request(VisionRequest::BrowseCategories);
            }
            VisionEvent::SlideshowState {
                playing,
                index,
                total,
                caption,
                progress,
                photo_id: _,
                thumb_path,
            } => {
                self.show_slideshow();
                self.slideshow_toggle_button
                    .set_label(if playing { "暂停" } else { "播放" });
                self.slideshow_caption
                    .set_text(&slideshow_caption_line(index, total, caption));
                self.slideshow_progress.set_fraction(progress as f64);
                // 当前张图片：桥给的缩略图路径（原图加载归查看器路径，v1 用缩略图）。
                if let Some(path) = thumb_path.as_deref() {
                    self.slideshow_image
                        .set_filename(Some(std::path::Path::new(path)));
                }
            }
            VisionEvent::BatchDone {
                op,
                count,
                failed,
                details,
            } => {
                let line = if failed == 0 {
                    format!("{op}完成（{count} 张成功）")
                } else {
                    format!("{op}完成（{count} 张成功 / {failed} 张失败：{details}）")
                };
                self.hint.set_text(&line);
                self.selecting.set(false);
                self.sync_select_mode();
                self.request(VisionRequest::Refresh);
            }
            VisionEvent::SlideshowConfigSaved { interval_secs } => {
                self.hint.set_text(&format!(
                    "放映配置已保存（每张 {interval_secs} 秒；下次开始放映生效）"
                ));
            }
            VisionEvent::SlideshowStopped => {
                self.slideshow_ticking.set(false);
                self.hide_slideshow();
            }
            VisionEvent::GalleryTagsLoaded { rows } => {
                self.show_browse(ViewMode::Tags, rows);
            }
            VisionEvent::TagMutated { op } => {
                self.hint.set_text(&format!("{op}完成（已回刷标签清单）"));
                // 回刷带当前筛选图库 id（无=不刷，禁传空让桥猜）。
                let picked = self
                    .filter
                    .borrow()
                    .clone()
                    .filter(|(kind, id, _)| *kind == FilterKind::Album && !id.trim().is_empty())
                    .map(|(_, id, _)| id);
                if let Some(gallery_id) = picked {
                    self.request(VisionRequest::LoadGalleryTags { gallery_id });
                }
            }
            VisionEvent::PhotoTagsChanged { photo_id, tags } => {
                let _ = photo_id;
                self.hint
                    .set_text(&format!("已打标签：{}", tags.join("、")));
            }
            VisionEvent::PhotoCategoryChanged {
                category_id,
                photo_id,
                marked,
            } => {
                let _ = (category_id.as_str(), photo_id.as_str());
                self.hint.set_text(if marked {
                    "已打上分类（本地累积先行，在线 ack 尽力）"
                } else {
                    "已去掉分类（本地累积先行，在线 ack 尽力）"
                });
                if current_category_filter(self).is_some() {
                    self.request(VisionRequest::Refresh);
                }
            }
            VisionEvent::UploadStarted { name } => {
                self.upload_status.set_text(&upload_status(&name, None));
                self.upload_status.set_visible(true);
            }
            VisionEvent::UploadDone { name, photo_id } => {
                let _ = photo_id;
                self.upload_status
                    .set_text(&upload_status(&name, Some(Ok(()))));
                // 上传成功后自动回刷时间线（新照片即刻可见；桥侧回一页）。
                self.request(VisionRequest::Refresh);
            }
            VisionEvent::UploadFailed { name, message } => {
                self.upload_status
                    .set_text(&upload_status(&name, Some(Err(&message))));
                self.upload_status.set_visible(true);
            }
            VisionEvent::PhotoDeleted { id } => {
                self.viewer.set_visible(false);
                *self.viewer_id.borrow_mut() = None;
                self.delete_armed.set(false);
                self.viewer_delete.set_label(delete_confirm_label(false));
                self.hint.set_text(&format!(
                    "已删除照片 {id}（服务端已销毁；镜像进回收站 30 天）"
                ));
                self.request(VisionRequest::Refresh);
            }
            VisionEvent::TrashLoaded { rows } => {
                self.show_trash(rows);
            }
            VisionEvent::PhotoRestored { id, notice } => {
                self.hint.set_text(&format!("已还原 {id}：{notice}"));
                self.request(VisionRequest::Refresh);
            }
            VisionEvent::PurgeDone { count } => {
                self.hint.set_text(&purge_done_line(count));
                self.request(VisionRequest::BrowseTrash);
            }
            VisionEvent::DetailReady { detail } => {
                self.viewer_detail.set_text(&detail_line(&detail));
            }
            VisionEvent::OriginalReady { path } => {
                // 解码成功才展开查看器（禁假开图：裂图/缺失时留网格 + hint 显式失败）。
                if set_picture_from_file(&self.viewer_image, &path) {
                    self.viewer.set_visible(true);
                } else {
                    self.hint
                        .set_text(&format!("原图解码失败（{path}）：请重试或查看缩略图"));
                }
            }
            VisionEvent::Failed { request, message } => {
                self.hint.set_text(&format!("{request}失败：{message}"));
            }
        }
    }

    /// 回收站渲染（行=镜像信息 + 行内还原按钮；删除态无查看器）。
    fn show_trash(&self, rows: Vec<TrashRowView>) {
        self.mode.set(ViewMode::Trash);
        self.grid.set_visible(false);
        self.more_button.set_visible(false);
        self.browse_list.set_visible(true);
        self.browse_title.set_visible(true);
        self.browse_title
            .set_text("回收站 · 本地镜像（还原仅元数据级，D-VIS-01）");
        clear_listbox(&self.browse_list);
        self.browse_ids.borrow_mut().clear();
        if rows.is_empty() {
            self.browse_title
                .set_text(&browse_empty_text(ViewMode::Trash));
            return;
        }
        for row in &rows {
            let item = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            item.set_margin_start(8);
            item.set_margin_end(8);
            item.set_margin_top(4);
            item.set_margin_bottom(4);
            let label = gtk4::Label::new(Some(&trash_row_line(row)));
            label.set_halign(gtk4::Align::Start);
            label.set_hexpand(true);
            label.add_css_class("hermitix-body");
            item.append(&label);
            let restore = gtk4::Button::with_label("还原");
            restore.add_css_class("hermitix-btn-ghost");
            let page_for_restore = self.clone();
            let restore_id = row.id.clone();
            restore.connect_clicked(move |_| {
                page_for_restore.request(VisionRequest::RestorePhoto {
                    id: restore_id.clone(),
                });
            });
            item.append(&restore);
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(false);
            list_row.set_child(Some(&item));
            self.browse_list.append(&list_row);
            // 回收站行无点击语义（不能查看已删原图）：browse_ids 登记 kind=Album 仅供索引对齐。
            self.browse_ids
                .borrow_mut()
                .push((FilterKind::Album, row.id.clone(), String::new()));
        }
        // 清理过期入口（列表尾部单列）。
        let purge_row = gtk4::ListBoxRow::new();
        purge_row.set_selectable(false);
        let purge_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        purge_box.set_margin_start(8);
        purge_box.set_margin_end(8);
        purge_box.set_margin_top(4);
        purge_box.set_margin_bottom(4);
        let purge_btn = gtk4::Button::with_label("清理已到期镜像");
        purge_btn.add_css_class("hermitix-btn-ghost");
        let page_for_purge = self.clone();
        purge_btn.connect_clicked(move |_| {
            page_for_purge.request(VisionRequest::PurgeExpired);
        });
        purge_box.append(&purge_btn);
        purge_row.set_child(Some(&purge_box));
        self.browse_list.append(&purge_row);
    }

    /// 浏览模式渲染（标题 + 行清单；重oading 前清空旧行）。
    fn show_browse(&self, mode: ViewMode, rows: Vec<BrowseRow>) {
        self.mode.set(mode);
        self.grid.set_visible(false);
        self.more_button.set_visible(false);
        self.browse_list.set_visible(true);
        self.browse_title.set_visible(true);
        self.browse_title.set_text(match mode {
            ViewMode::Albums => "相册（点击按相册筛选）",
            ViewMode::Tags => "标签（删除走行内按钮；照片打标签在查看器）",
            ViewMode::Categories => "分类（点击按分类筛选）",
            ViewMode::Timeline | ViewMode::Trash => "",
            ViewMode::Slideshow => "",
        });
        clear_listbox(&self.browse_list);
        self.browse_ids.borrow_mut().clear();
        if rows.is_empty() {
            self.browse_title.set_text(&browse_empty_text(mode));
            return;
        }
        for row in &rows {
            let item = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            item.set_margin_start(8);
            item.set_margin_end(8);
            item.set_margin_top(4);
            item.set_margin_bottom(4);
            let label = gtk4::Label::new(Some(&match mode {
                ViewMode::Tags => tag_line(row),
                ViewMode::Categories => category_line(row),
                _ => album_line(row),
            }));
            label.set_halign(gtk4::Align::Start);
            label.set_hexpand(true);
            label.add_css_class("hermitix-body");
            item.append(&label);
            // 标签行内删除钮（域 delete_tag；行序即 browse_ids 序，取 id 免选择态）。
            if mode == ViewMode::Tags {
                let tag_id = row.id.clone();
                let for_del = self.clone();
                let del = gtk4::Button::with_label("删除");
                del.add_css_class("hermitix-btn-ghost");
                del.connect_clicked(move |_| {
                    for_del.request(VisionRequest::DeleteGalleryTag {
                        tag_id: tag_id.clone(),
                    });
                });
                item.append(&del);
            }
            let list_row = gtk4::ListBoxRow::new();
            list_row.set_selectable(false);
            list_row.set_child(Some(&item));
            self.browse_list.append(&list_row);
            let kind = match mode {
                ViewMode::Categories => FilterKind::Category,
                ViewMode::Tags => FilterKind::Tag,
                _ => FilterKind::Album,
            };
            self.browse_ids
                .borrow_mut()
                .push((kind, row.id.clone(), row.name.clone()));
        }
    }

    /// 回时间线模式（筛选应用/清除/刷新后；横幅与清除由 filter 状态驱动）。
    fn show_timeline(&self) {
        self.mode.set(ViewMode::Timeline);
        self.grid.set_visible(true);
        self.more_button.set_visible(true);
        self.browse_list.set_visible(false);
        self.browse_title.set_visible(false);
    }

    /// 筛选横幅刷新（None=隐藏）。
    fn sync_filter_banner(&self) {
        let filter = self.filter.borrow();
        match filter_banner(filter.as_ref().map(|(_, _, label)| label.as_str())) {
            Some(text) => {
                self.filter_label.set_text(&text);
                self.filter_banner.set_visible(true);
            }
            None => self.filter_banner.set_visible(false),
        }
    }

    /// 磁贴换图（序号解析 → Picture 替换占位 caption；解码失败显式反馈）。
    fn set_tile_image(&self, id: &str, path: &str) {
        let index = {
            let ids = self.tile_ids.borrow();
            ids.iter().position(|tile| tile == id)
        };
        let Some(index) = index else { return };
        let Some(child) = self.grid.child_at_index(index as i32) else {
            return;
        };
        // FlowBox 子件是 FlowBoxChild 包装：取内层 widget 才是磁贴 Box。
        let Some(tile) = child
            .child()
            .and_then(|inner| inner.downcast::<gtk4::Box>().ok())
        else {
            return;
        };
        let picture = gtk4::Picture::new();
        picture.set_hexpand(true);
        picture.set_vexpand(true);
        picture.set_can_shrink(true);
        picture.add_css_class("hermitix-photo-thumb");
        if set_picture_from_file(&picture, path) {
            // 保留 caption（首子），图插到最前。
            if let Some(first) = tile.first_child() {
                tile.remove(&first);
                tile.append(&first);
            }
            tile.prepend(&picture);
        } else {
            self.hint
                .set_text(&format!("缩略图解码失败（{id}）：原图仍可查看"));
        }
    }

    // —— 冒烟/测试钩子（无服务端环境驱动页面状态机；生产事件只从 VisionEvent 来）——
}

/// 当前筛选相册 id（kind=Album 的 filter 即目标；None=未选相册）。
pub(crate) fn current_album_filter(page: &VisionPage) -> Option<String> {
    page.filter
        .borrow()
        .as_ref()
        .filter(|(kind, _, _)| *kind == FilterKind::Album)
        .map(|(_, id, _)| id.clone())
}

/// 当前筛选分类 id（kind=Category 的 filter 即目标；None=未选分分类）。
pub(crate) fn current_category_filter(page: &VisionPage) -> Option<String> {
    page.filter
        .borrow()
        .as_ref()
        .filter(|(kind, _, _)| *kind == FilterKind::Category)
        .map(|(_, id, _)| id.clone())
}
