//! 学习域页（批次 RT-10：学习页 UI 闭环，**纯 UI 零 app 桥**；范式镜像 C-1
//! MediaPage 与 RT-3 ReaderPage）。
//!
//! 契约口径（与 learn 域契约盘点/RT-7 收官口径对齐）：
//! - **UI/域隔离**（D-C-03 同款）：本模块不依赖 `hermitix-learn`；`DeckItem`/
//!   `CardItem` 为域类型的**镜像**（同 LoginRequest 范式），转换归 app 组装层
//!   （RT-11 `LearnBridge`）。
//! - **异步桥**（05 §9.3 同款通道）：用户动作 → `LearnRequest` 经 app 注入的
//!   `LearnRequestFn` 执行（RT-11 `LearnBridge` 生产执行器；learn/lobby 单渠道
//!   回落 None=桥未接线），刷新/选卡组给**显式未启用反馈**，禁假功能（同 RT-3
//!   书籍页 Option 范式）。
//! - **两级呈现**：卡组清单 → 当前选中卡组的卡片清单。卡片行=服务端可见集投影：
//!   属主隔离由服务端与查询层收口（RT-7 `list_cards_by_deck` 双属主过滤、
//!   T-LEARN-08），**UI 不本地判属主**，只如实呈现回传条目。
//! - **复习入口不预造**：SM-2 调度/复习会话域层已实现（M5-c），UI 入口随后续
//!   批次交付——本页只呈现卡组/卡片，禁占位假按钮。
//! - **冒烟钩子**（`inject_loaded`/`activate_*`）：供无服务端环境驱动页面状态机
//!   （与登录页 `set_credentials`、媒体页 `inject_loaded` 同定位——测试注入面，
//!   不承担生产数据通路；生产事件只从 `LearnEvent` 来）。

use std::cell::RefCell;
use std::rc::Rc;

use async_channel::Sender;
use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Label, ListBox, Orientation};

use crate::pages::{page_header, section};

/// 卡组行（域 `DeckRow` 镜像：服务端 decks GET `listByUser` 按 user_id 过滤口径）。
#[derive(Debug, Clone, PartialEq)]
pub struct DeckItem {
    pub id: String,
    pub name: String,
    /// 卡组内卡片计数（服务端 cards 读口投影；None=计数未同步）。
    pub card_count: Option<i64>,
}

/// 卡片行（域 `CardRow` 镜像：服务端 decks/{id}/cards `requireDeck+listByDeck(deckId,userId)` 双过滤口径）。
#[derive(Debug, Clone, PartialEq)]
pub struct CardItem {
    pub id: String,
    pub deck_id: String,
    pub front: String,
    pub back: String,
    /// 到期时间（ISO-8601 Z 串；None=无到期日/本地未投影）。
    pub due_at: Option<String>,
    /// 遗忘次数（SM-2 lapses；None=未投影）。
    pub lapses: Option<i64>,
}

/// 学习请求（RT-10 两变体；全部为既有 verified 端点的客户端编排，零服务端变更）。
#[derive(Debug, Clone, PartialEq)]
pub enum LearnRequest {
    /// 全量刷新：卡组清单 + 当前选中卡组卡片（服务端拉取 → 落缓存 → 回传）。
    Refresh,
    /// 选中卡组（cards 清单随选随刷新；app 侧走服务端可见集）。
    SelectDeck { id: String },
}

/// 学习事件回合（每请求一个终态；经 `sender` 回传主循环渲染）。
#[derive(Debug, Clone, PartialEq)]
pub enum LearnEvent {
    /// 载入完成：卡组清单 + 当前选中卡组的卡片清单（顺序=服务端返回序）。
    Loaded {
        decks: Vec<DeckItem>,
        cards: Vec<CardItem>,
    },
    /// 失败（未登录/未配置服务端/网络错误）：文案即 hint 行呈现，不透网络细节。
    Failed { message: String },
}

/// 请求执行器（app 注入）：须在**非 GTK 线程**完成（tokio 任务），结果经
/// `sender` 回传主循环；线程上下文不满足时允许同步直接回传失败。
pub type LearnRequestFn = Rc<dyn Fn(LearnRequest, Sender<LearnEvent>) + 'static>;

/// 学习上下文（app 组装层注入；`on_request=None`=RT-10 桥未接线态）。
#[derive(Clone)]
pub struct LearnPageContext {
    pub on_request: Option<LearnRequestFn>,
}

/// Clone 为指针级克隆（GTK 封装类型 + Rc 状态语义），供壳层持有与冒烟驱动。
#[derive(Clone)]
pub struct LearnPage {
    /// 页根（入 stack；与域页同一 CSS 页结构）。
    pub(crate) page: GtkBox,
    /// 页头反馈行（载入/失败/未接线统一出口）。
    hint: Label,
    /// 工具行刷新按钮（media.rs 同款：字段持存，wire/activate_refresh 复用）。
    refresh_button: Button,
    /// 卡组清单（widget_name 绑卡组 id；选中行文本前缀「▸」）。
    decks_list: ListBox,
    /// 卡片清单（当前选中卡组可见集）。
    cards_list: ListBox,
    /// 卡片计数行（选中卡组名 + 条数）。
    cards_count_label: Label,
    decks: Rc<RefCell<Vec<DeckItem>>>,
    cards: Rc<RefCell<Vec<CardItem>>>,
    /// 当前选中卡组（None=未选/未载入；UI 与 app 两侧同源）。
    selected_deck: Rc<RefCell<Option<String>>>,
    /// 回合通道发送端（app 执行器每次请求克隆一份）。
    events_sender: Sender<LearnEvent>,
    context: LearnPageContext,
}

impl LearnPage {
    pub fn build(context: &LearnPageContext) -> Self {
        let (page, hint) = page_header("学习", "卡组与记忆卡 · 复习调度随后续批次交付", &[]);
        hint.set_wrap(true);

        // —— 左列：卡组卡 ——
        let (decks_card, decks_slot) = section("卡组");
        decks_card.set_width_request(280);
        let decks_list = ListBox::new();
        decks_list.add_css_class("hermitix-list");
        decks_slot.append(&decks_list);

        // —— 右列：工具卡 + 卡片卡 ——
        let (tools_card, tools_slot) = section("工具");
        let tools_row = GtkBox::new(Orientation::Horizontal, 8);
        let refresh_button = Button::with_label("刷新");
        refresh_button.add_css_class("hermitix-btn");
        tools_row.append(&refresh_button);
        tools_slot.append(&tools_row);

        let (cards_card, cards_slot) = section("卡片");
        cards_card.set_vexpand(true);
        cards_card.set_hexpand(true);
        let cards_count_label = Label::new(Some("尚未加载"));
        cards_count_label.set_halign(Align::Start);
        cards_count_label.add_css_class("hermitix-caption");
        let cards_list = ListBox::new();
        cards_list.add_css_class("hermitix-list");
        cards_list.set_vexpand(true);
        cards_slot.append(&cards_count_label);
        cards_slot.append(&cards_list);

        // 左右并列（与媒体页同构：左树右主列）。
        let columns = GtkBox::new(Orientation::Horizontal, 12);
        columns.set_hexpand(true);
        columns.set_vexpand(true);
        columns.append(&decks_card);
        let main = GtkBox::new(Orientation::Vertical, 12);
        main.set_hexpand(true);
        main.append(&tools_card);
        main.append(&cards_card);
        columns.append(&main);
        page.append(&columns);

        // 回合通道：每请求一个终态；RT-11 桥接线后生产事件只经此回传。
        let (sender, receiver) = async_channel::bounded::<LearnEvent>(8);
        let page_value = LearnPage {
            page,
            hint,
            refresh_button,
            decks_list,
            cards_list,
            cards_count_label,
            decks: Rc::new(RefCell::new(Vec::new())),
            cards: Rc::new(RefCell::new(Vec::new())),
            selected_deck: Rc::new(RefCell::new(None)),
            events_sender: sender,
            context: context.clone(),
        };
        Self::wire(&page_value);
        page_value.render_decks();
        page_value.render_cards();

        let page_for_events = page_value.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(event) = receiver.recv().await {
                page_for_events.apply_event(event);
            }
        });
        page_value
    }

    /// 信号接线（build 之后 Self 完整，闭包一律克隆页句柄）。
    fn wire(&self) {
        self.hint
            .set_text("点击「刷新」加载卡组与卡片；未接线渠道下动作给显式未启用反馈。");

        // 刷新：有桥发 Refresh；无桥显式未启用反馈（禁假功能）。
        let for_refresh = self.clone();
        self.refresh_button.connect_clicked(move |_| {
            for_refresh.request(LearnRequest::Refresh);
        });

        // 卡组行选中：本地高亮 + 有桥发 SelectDeck；无桥只本地切换（呈现用）。
        let for_select = self.clone();
        self.decks_list.connect_row_selected(move |_, row| {
            let Some(row) = row else { return };
            let id = row.widget_name().to_string();
            if id.is_empty() {
                return;
            }
            let previous = for_select.selected_deck.borrow().clone();
            if previous.as_deref() == Some(id.as_str()) {
                return;
            }
            for_select.selected_deck.replace(Some(id.clone()));
            for_select.render_decks();
            for_select.render_cards();
            for_select.request(LearnRequest::SelectDeck { id });
        });
    }

    /// 请求分发：无桥=显式未启用 hint（RT-10 恒此路径）；有桥=app 执行器接管。
    fn request(&self, request: LearnRequest) {
        match &self.context.on_request {
            Some(fun) => fun(request, self.events_sender.clone()),
            None => self.hint.set_text(&format!(
                "{}未发送：学习域桥未接线（当前渠道未启用学习接线）",
                request_label(&request)
            )),
        }
    }

    /// 事件回合（主循环消费）：Loaded 载入两级清单，Failed 落 hint 行。
    pub(crate) fn apply_event(&self, event: LearnEvent) {
        match event {
            LearnEvent::Loaded { decks, cards } => {
                self.decks.replace(decks);
                self.cards.replace(cards);
                // 选中态保持：仍在场则留，否则落首个卡组（服务端返回序）。
                let keep = self
                    .selected_deck
                    .borrow()
                    .clone()
                    .filter(|id| self.decks.borrow().iter().any(|d| &d.id == id));
                let next = keep.or_else(|| self.decks.borrow().first().map(|d| d.id.clone()));
                self.selected_deck.replace(next);
                self.hint.set_text("已加载卡组与卡片");
                self.render_decks();
                self.render_cards();
            }
            LearnEvent::Failed { message } => {
                self.hint.set_text(&message);
            }
        }
    }

    // —— 渲染 ——

    fn render_decks(&self) {
        let selected = self.selected_deck.borrow().clone();
        let decks = self.decks.borrow().clone();
        while let Some(row) = self.decks_list.row_at_index(0) {
            self.decks_list.remove(&row);
        }
        if decks.is_empty() {
            let empty = Label::new(Some("尚未加载卡组"));
            empty.set_halign(Align::Start);
            empty.add_css_class("hermitix-caption");
            let row = gtk4::ListBoxRow::new();
            row.set_child(Some(&empty));
            row.set_widget_name("");
            self.decks_list.append(&row);
            return;
        }
        for deck in &decks {
            let marker = if selected.as_deref() == Some(deck.id.as_str()) {
                "▸"
            } else {
                "  "
            };
            let label = Label::new(Some(&format!("{marker} {}", deck_line(deck))));
            label.set_halign(Align::Start);
            label.add_css_class("hermitix-body");
            let row = gtk4::ListBoxRow::new();
            row.set_child(Some(&label));
            row.set_widget_name(&deck.id);
            self.decks_list.append(&row);
        }
    }

    fn render_cards(&self) {
        let selected = self.selected_deck.borrow().clone();
        let deck_name = selected
            .as_ref()
            .and_then(|id| {
                self.decks
                    .borrow()
                    .iter()
                    .find(|d| &d.id == id)
                    .map(|d| d.name.clone())
            })
            .unwrap_or_else(|| "未选择".to_string());
        let cards = self.cards.borrow().clone();
        let visible = visible_cards(&cards, selected.as_deref());
        self.cards_count_label
            .set_text(&cards_count_line(&deck_name, visible.len()));
        while let Some(row) = self.cards_list.row_at_index(0) {
            self.cards_list.remove(&row);
        }
        if visible.is_empty() {
            let empty = Label::new(Some(match selected.as_deref() {
                Some(_) => "该卡组暂无卡片",
                None => "选择卡组后显示卡片",
            }));
            empty.set_halign(Align::Start);
            empty.add_css_class("hermitix-caption");
            self.cards_list.append(&empty);
            return;
        }
        for card in visible {
            let label = Label::new(Some(&card_line(card)));
            label.set_halign(Align::Start);
            label.add_css_class("hermitix-body");
            self.cards_list.append(&label);
        }
    }

    // —— 冒烟钩子（测试/冒烟注入面；生产事件只从 LearnEvent 来）——

    /// 桥接线态（RT-11：true=app 执行器已注入，请求走生产通路；
    /// false=未接线，页内动作给显式未启用反馈）。冒烟分流断言用。
    pub fn bridge_enabled(&self) -> bool {
        self.context.on_request.is_some()
    }

    /// 注入载入态（ decks + cards 全量回填；选中态按 apply_event 同规则收敛）。
    pub fn inject_loaded(&self, decks: Vec<DeckItem>, cards: Vec<CardItem>) {
        self.apply_event(LearnEvent::Loaded { decks, cards });
    }

    /// 触发刷新请求（冒烟断言：无桥→hint 显式未接线；有桥→Refresh 发出；
    /// 与按钮点击同路径 emit_clicked）。
    pub fn activate_refresh(&self) {
        self.refresh_button.emit_clicked();
    }

    /// 选中卡组（冒烟驱动选择态；与点击行的本地切换同路径）。
    pub fn activate_select_deck(&self, id: &str) {
        self.selected_deck.replace(Some(id.to_string()));
        self.render_decks();
        self.render_cards();
        self.request(LearnRequest::SelectDeck { id: id.to_string() });
    }

    /// 当前选中卡组 id（冒烟断言用；None=未选/未载入）。
    pub fn selected_deck(&self) -> Option<String> {
        self.selected_deck.borrow().clone()
    }

    /// hint 行当前文案（冒烟断言用）。
    pub fn hint_text(&self) -> String {
        self.hint.text().to_string()
    }
}

// —— 纯函数（格式化/校验/可见集；UI 与域层同口径，禁止写死业务数据）——

/// 卡组名校验（空白拒收；同 deck 创建 name 必填口径的 UI 预检镜像）。
pub fn validate_deck_name(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        Some("卡组名称不能为空".to_string())
    } else {
        None
    }
}

/// 卡组行文案（「▸ 名称 · N 张卡」；None=计数未同步如实呈现）。
pub fn deck_line(deck: &DeckItem) -> String {
    match deck.card_count {
        Some(n) => format!("{} · {} 张卡", deck.name, n),
        None => format!("{} · 计数未同步", deck.name),
    }
}

/// 卡片行文案（正面摘要 + 到期态 + 遗忘次数；禁截断假数据——back 全量不显示，
/// 详情随 RT-11 复习会话呈现）。
pub fn card_line(card: &CardItem) -> String {
    let due = due_label(card.due_at.as_deref());
    let lapses = match card.lapses {
        Some(n) if n > 0 => format!(" · 遗忘 {n} 次"),
        _ => String::new(),
    };
    format!("{}（{due}）{lapses}", card.front)
}

/// 到期态三态文案（ISO-8601 Z 串字典序=时间序；None=无到期日）。
pub fn due_label(due_at: Option<&str>) -> &'static str {
    match due_at {
        None | Some("") => "无到期日",
        Some(_) => "待复习",
    }
}

/// 当前选中卡组的可见卡片（None=全部不显示——UI 只呈现选中卡组投影）。
pub fn visible_cards<'a>(cards: &'a [CardItem], deck_id: Option<&str>) -> Vec<&'a CardItem> {
    let Some(deck_id) = deck_id else {
        return Vec::new();
    };
    cards.iter().filter(|c| c.deck_id == deck_id).collect()
}

/// 卡片计数行（「卡组名 · N 张」；未选=「选择卡组后显示卡片」由调用方落空态）。
pub fn cards_count_line(deck_name: &str, count: usize) -> String {
    format!("{deck_name} · {count} 张")
}

/// 请求中文标签（日志/hint 单一定义处，防多处漂移）。
pub fn request_label(request: &LearnRequest) -> &'static str {
    match request {
        LearnRequest::Refresh => "刷新",
        LearnRequest::SelectDeck { .. } => "选择卡组",
    }
}

/// 事件中文标签（日志/hint 单一定义处）。
pub fn event_label(event: &LearnEvent) -> &'static str {
    match event {
        LearnEvent::Loaded { .. } => "已加载",
        LearnEvent::Failed { .. } => "加载失败",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(id: &str, name: &str, count: Option<i64>) -> DeckItem {
        DeckItem {
            id: id.into(),
            name: name.into(),
            card_count: count,
        }
    }

    fn card(id: &str, deck_id: &str, due: Option<&str>, lapses: Option<i64>) -> CardItem {
        CardItem {
            id: id.into(),
            deck_id: deck_id.into(),
            front: format!("正面-{id}"),
            back: format!("背面-{id}"),
            due_at: due.map(str::to_string),
            lapses,
        }
    }

    #[test]
    fn validate_deck_name_rejects_blank_only() {
        assert_eq!(
            validate_deck_name("  "),
            Some("卡组名称不能为空".to_string())
        );
        assert_eq!(validate_deck_name("英语单词"), None);
    }

    #[test]
    fn deck_line_formats_count_and_unsynced() {
        assert_eq!(deck_line(&deck("d1", "英语", Some(12))), "英语 · 12 张卡");
        assert_eq!(
            deck_line(&deck("d2", "未同步", None)),
            "未同步 · 计数未同步"
        );
    }

    #[test]
    fn card_line_covers_due_and_lapses() {
        assert_eq!(
            card_line(&card("k1", "d1", Some("2026-12-01T00:00:00.000Z"), None)),
            "正面-k1（待复习）"
        );
        assert_eq!(
            card_line(&card("k2", "d1", Some("2026-12-09T00:00:00.000Z"), Some(3))),
            "正面-k2（待复习） · 遗忘 3 次"
        );
        assert_eq!(
            card_line(&card("k3", "d1", None, Some(0))),
            "正面-k3（无到期日）"
        );
    }

    #[test]
    fn due_label_three_states() {
        assert_eq!(due_label(None), "无到期日");
        assert_eq!(due_label(Some("")), "无到期日");
        assert_eq!(due_label(Some("2026-12-01T00:00:00.000Z")), "待复习");
    }

    #[test]
    fn visible_cards_scopes_selected_deck_only() {
        let cards = vec![
            card("k1", "d1", None, None),
            card("k2", "d1", None, None),
            card("k3", "d2", None, None),
        ];
        assert_eq!(visible_cards(&cards, Some("d1")).len(), 2);
        assert_eq!(visible_cards(&cards, Some("d2")).len(), 1);
        assert!(
            visible_cards(&cards, None).is_empty(),
            "未选卡组不显示任何卡片"
        );
        assert!(visible_cards(&cards, Some("dX")).is_empty());
    }

    #[test]
    fn cards_count_line_joins_name_and_count() {
        assert_eq!(cards_count_line("英语", 12), "英语 · 12 张");
    }

    #[test]
    fn request_and_event_labels_cover_variants() {
        assert_eq!(request_label(&LearnRequest::Refresh), "刷新");
        assert_eq!(
            request_label(&LearnRequest::SelectDeck { id: "d1".into() }),
            "选择卡组"
        );
        assert_eq!(
            event_label(&LearnEvent::Loaded {
                decks: vec![],
                cards: vec![]
            }),
            "已加载"
        );
        assert_eq!(
            event_label(&LearnEvent::Failed {
                message: "x".into()
            }),
            "加载失败"
        );
    }

    #[test]
    fn loaded_defaults_select_first_deck() {
        // apply_event 的选中收敛规则以纯逻辑镜像断言（deck 在场保持/否则落首个）。
        let decks = [deck("d1", "英语", Some(2)), deck("d2", "日语", Some(1))];
        let keep = Some("d2".to_string()).filter(|id| decks.iter().any(|d| &d.id == id));
        assert_eq!(keep, Some("d2".to_string()));
        let fallback = decks.first().map(|d| d.id.clone());
        assert_eq!(fallback, Some("d1".to_string()));
        let missing = Some("dX".to_string()).filter(|id| decks.iter().any(|d| &d.id == id));
        assert_eq!(missing.or(fallback), Some("d1".to_string()));
    }
}
