//! 状态栏日志面板（用户任务 A：状态栏 + 折叠/展开日志区 + 拖拽调高）。
//!
//! 结构契约（壳层布局改版，root = Paned[body, Revealer[log]] + statusbar）：
//! - 日志区以 `Revealer(SlideDown)` 挂在纵向 `Paned` 的 end 子位；GTK4 实证：
//!   Revealer 未展开时 measure 报 0（最小与自然皆 0），故折叠态日志区高度为 0，
//!   Paned 分隔条贴状态栏上沿如消失；展开时随动画滑出（transition 200ms）。
//! - 拖拽调高走 Paned 分隔条（GTK4 Paned 手势，天然支持）；`position` 语义为
//!   起始子（body）高度、从上沿计量，展开时以「记忆的日志高度」换算恢复位置。
//! - `resize-start-child` 默认 TRUE：窗口缩放由 body 吸收，日志面板保持拖拽高度。
//! - 触发唯一收口：窗口级 `win.toggle-log` action（状态栏按钮与 F12 共用同一入口，
//!   与 win.navigate/win.preferences 同范式）；按钮文字随展开态在「日志 ▾/▴」切换。
//!
//! 纯逻辑与 GTK 部件分层（既有 UI 测试风格：不构造控件，无显示环境可跑单测）：
//! - `LogBuffer`/`format_line`/`toggle_label`/`position_for_log_height` 等纯函数可测；
//! - `LogPanel` 只组装部件与状态；联动断言走 app.rs 冒烟钩子（HERMITIX_UI_SMOKE）。

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Button, Paned, Revealer, RevealerTransitionType, ScrolledWindow, TextView, WrapMode};

use crate::theme::{ERROR, WARNING};

/// 日志环形缓冲容量（超出丢最旧；500 行足够一次会话的运行期事件回放）。
pub const LOG_CAPACITY: usize = 500;

/// 日志面板默认展开高度（像素；用户拖拽后以记忆位置为准）。
pub const LOG_DEFAULT_HEIGHT: i32 = 200;

/// 日志面板最小可见高度（像素；记忆位置的下限，防止恢复到近乎 0 的高度）。
pub const LOG_MIN_HEIGHT: i32 = 80;

/// 展开/收起动画时长（毫秒；与 Revealer transition 对齐，保状态切换流畅）。
pub const LOG_TRANSITION_MS: u32 = 200;

/// 折叠态按钮文字（点击展开，箭头朝下指示日志区在下方滑出）。
pub const TOGGLE_LABEL_COLLAPSED: &str = "日志 ▾";

/// 展开态按钮文字（点击收起，箭头朝上指示日志区向上收起）。
pub const TOGGLE_LABEL_EXPANDED: &str = "日志 ▴";

/// 按钮文字随展开态切换（纯函数，单测不构造控件）。
pub const fn toggle_label(expanded: bool) -> &'static str {
    if expanded {
        TOGGLE_LABEL_EXPANDED
    } else {
        TOGGLE_LABEL_COLLAPSED
    }
}

/// 由「期望的日志高度 + Paned 总高」换算 body 起始位置（position 从上沿计量）。
///
/// 纯函数：与 GTK 解耦；`total <= 0`（未分配）时调用方应跳过 set_position，
/// 交由 GTK 按 requisition 分配（可达性说明见 `LogPanel::set_expanded`）。
pub fn position_for_log_height(total: i32, log_height: i32) -> i32 {
    (total - log_height).max(LOG_MIN_HEIGHT)
}

/// 是否值得记忆当前日志高度（纯函数；过矮的高度不记忆，保下次展开可用）。
pub const fn should_remember_log_height(log_height: i32) -> bool {
    log_height > LOG_MIN_HEIGHT
}

/// 日志级别（决定行首前缀与行着色 tag；纯数据）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    /// 全级别枚举（纯数据表，与 Theme::ALL 同范式，供对账断言遍历）。
    pub const ALL: [LogLevel; 3] = [LogLevel::Info, LogLevel::Warn, LogLevel::Error];

    /// 行首级别前缀。
    pub const fn prefix(self) -> &'static str {
        match self {
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        }
    }

    /// 着色 tag 名（None = 跟随主题默认色；tag 仅在缓冲区创建时注册一次）。
    ///
    /// 语义色 SUCCESS/WARNING/ERROR 为三主题同值常量（theme.rs），不随主题
    /// 切换失效；Info 不着色，避免把主题相关的 ink2 写死进 tag。
    pub const fn tag(self) -> Option<&'static str> {
        match self {
            LogLevel::Info => None,
            LogLevel::Warn => Some("log-warn"),
            LogLevel::Error => Some("log-error"),
        }
    }
}

/// 日志环形缓冲（纯逻辑，无 GTK 依赖；FIFO 定容，丢最旧）。
#[derive(Debug, Default)]
pub struct LogBuffer {
    lines: VecDeque<String>,
    capacity: usize,
}

impl LogBuffer {
    pub fn new() -> Self {
        Self::with_capacity(LOG_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            lines: VecDeque::with_capacity(capacity.min(64)),
            capacity,
        }
    }

    /// 追加一行；满载时丢弃最旧一行。
    pub fn push(&mut self, line: String) {
        if self.lines.len() >= self.capacity {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn clear(&mut self) {
        self.lines.clear();
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// 全量文本（换行拼接；供测试与调试核对，UI 侧不渲染本产物）。
    pub fn render_all(&self) -> String {
        self.lines.iter().cloned().collect::<Vec<_>>().join("\n")
    }
}

/// 本地时区时间戳（glib GDateTime，HH:MM:SS；取不到时钟时回落占位不 panic）。
fn timestamp() -> String {
    glib::DateTime::now_local()
        .ok()
        .and_then(|now| now.format("%H:%M:%S").ok())
        .map(|text| text.to_string())
        .unwrap_or_else(|| "--:--:--".to_string())
}

/// 拼一行日志（纯函数：时间戳由参数注入，单测不依赖时钟）。
pub fn format_line(level: LogLevel, stamp: &str, message: &str) -> String {
    format!("[{stamp}] {} {message}", level.prefix())
}

/// 日志面板：Revealer(SlideDown) 包裹 ScrolledWindow + 只读等宽 TextView。
///
/// 状态：展开开关、记忆的日志高度、宿主 Paned（attach 注入）。按钮/快捷键只经
/// shell.rs 的 `win.toggle-log` action 改状态，单一收口避免重复触发互相抵消。
/// 日志导出**执行器**类型（㊾轮 · Q-P50c）：入参 = 日志行；返回 = 落盘路径（成功）或错误原因（失败）。
///
/// 类型别名（禁在多处重复写复杂类型 → clippy `type_complexity`）。
pub type LogExportFn = dyn Fn(Vec<String>) -> Result<String, String>;

pub struct LogPanel {
    revealer: Revealer,
    view: TextView,
    toggle: Button,
    /// ㊾轮（Q-P50c）：日志缓冲（**Rc 共享** → 导出按钮回调可捕获克隆句柄；
    /// `self.buffer.borrow()` 用法不变（Deref 到 `RefCell`））。
    buffer: Rc<RefCell<LogBuffer>>,
    expanded: Rc<Cell<bool>>,
    last_log_height: Rc<Cell<i32>>,
    paned: RefCell<Option<Paned>>,
    /// ㊾轮（Q-P50c）：**导出**执行器（app 注入写文件能力；None=未注入 → 按钮禁用）。
    ///
    /// 签名：入参 = 当前日志行；返回 = 落盘路径（成功）或错误原因（失败）。
    export_handler: Rc<RefCell<Option<Rc<LogExportFn>>>>,
    /// ㊾轮（Q-P50c）：导出按钮（**未注入执行器时禁用**；禁造点了没反应的假控件）。
    export_button: Button,
}

impl Default for LogPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl LogPanel {
    /// 构建默认折叠的日志面板（不挂宿主；`widget`/`toggle_button` 交壳层装配）。
    pub fn new() -> Self {
        let view = TextView::new();
        view.set_editable(false);
        view.set_cursor_visible(false);
        view.set_monospace(true);
        view.set_wrap_mode(WrapMode::WordChar);
        view.set_left_margin(10);
        view.set_right_margin(10);
        view.set_top_margin(6);
        view.set_bottom_margin(6);
        view.add_css_class("hermitix-log");

        // 行着色 tag：创建时按语义色注册一次；Info 不着色（跟随主题默认前景）。
        let buffer = view.buffer();
        buffer.create_tag(Some("log-warn"), &[("foreground", &WARNING)]);
        buffer.create_tag(Some("log-error"), &[("foreground", &ERROR)]);

        let scroll = ScrolledWindow::new();
        scroll.set_hscrollbar_policy(gtk4::PolicyType::Never);
        scroll.set_vscrollbar_policy(gtk4::PolicyType::Automatic);
        // 自然高度不传播 + 内容最小高度：500 行文本不得撑爆 Paned 的
        // requisition 分配（不传播为 GTK4 默认，此处显式固化意图）。
        scroll.set_propagate_natural_height(false);
        scroll.set_min_content_height(LOG_MIN_HEIGHT);
        scroll.set_child(Some(&view));

        let revealer = Revealer::new();
        revealer.set_transition_type(RevealerTransitionType::SlideDown);
        revealer.set_transition_duration(LOG_TRANSITION_MS);
        revealer.set_reveal_child(false);
        revealer.set_child(Some(&scroll));

        let toggle = Button::with_label(TOGGLE_LABEL_COLLAPSED);
        toggle.add_css_class("hermitix-log-toggle");
        toggle.set_tooltip_text(Some("显示 / 隐藏日志面板（F12；拖拽分隔条调整高度）"));

        // ㊾轮（Q-P50c）：导出日志按钮（**纯写文件 + 回显路径**；客户端**不代开**）。
        let export_button = Button::with_label("导出日志");
        export_button.add_css_class("hermitix-btn-ghost");
        export_button.set_tooltip_text(Some(
            "把当前日志导出到 Profile 数据目录的 logs/（不代开文件）",
        ));
        export_button.set_sensitive(false);

        Self {
            revealer,
            view,
            toggle,
            buffer: Rc::new(RefCell::new(LogBuffer::new())),
            expanded: Rc::new(Cell::new(false)),
            last_log_height: Rc::new(Cell::new(LOG_DEFAULT_HEIGHT)),
            paned: RefCell::new(None),
            export_handler: Rc::new(RefCell::new(None)),
            export_button,
        }
    }

    /// ㊾轮（Q-P50c）：注入**导出执行器**（app 实现写文件）；并启用导出按钮。
    ///
    /// 口径：注入前按钮**禁用**（禁假控件）；点击 → 取当前日志行 → 调执行器 →
    /// 结果**写回日志面板自身**（成功=路径；失败=原因）→ **不代开文件**（桌面集成见 Q-P30b 待裁决）。
    pub fn set_export_handler(&self, handler: Rc<LogExportFn>) {
        // 回调**不持有 `LogPanel`**（未派生 Clone）→ 共享 `view` + `buffer` + 执行器句柄。
        let for_view = self.view.clone();
        let for_buffer = self.buffer.clone();
        let for_slot = self.export_handler.clone();
        self.export_button.connect_clicked(move |_| {
            let Some(handler) = for_slot.borrow().clone() else {
                append_log(
                    &for_view,
                    &for_buffer,
                    LogLevel::Warn,
                    "日志导出未启用（执行器未注入）",
                );
                return;
            };
            let lines: Vec<String> = for_buffer.borrow().lines().map(str::to_string).collect();
            match handler(lines) {
                Ok(path) => append_log(
                    &for_view,
                    &for_buffer,
                    LogLevel::Info,
                    &format!("日志已导出：{path}（请在文件管理器中查看）"),
                ),
                Err(error) => append_log(
                    &for_view,
                    &for_buffer,
                    LogLevel::Warn,
                    &format!("日志导出失败：{error}"),
                ),
            }
        });
        *self.export_handler.borrow_mut() = Some(handler);
        self.export_button.set_sensitive(true);
    }

    /// 壳层装配入口（Revealer 本体，挂 Paned end 子位）。
    pub fn widget(&self) -> &Revealer {
        &self.revealer
    }

    /// 状态栏折叠/展开按钮（壳层放 statusbar；文字随状态切换）。
    pub fn toggle_button(&self) -> Button {
        self.toggle.clone()
    }

    /// 当前按钮文字（冒烟断言用：展开/折叠必须与文字指示一致）。
    pub fn toggle_label_text(&self) -> String {
        self.toggle
            .label()
            .map(|text| text.to_string())
            .unwrap_or_default()
    }

    /// 注入宿主 Paned（供展开/收起时换算与记忆位置）。
    pub fn attach_paned(&self, paned: &Paned) {
        *self.paned.borrow_mut() = Some(paned.clone());
    }

    pub fn is_expanded(&self) -> bool {
        self.expanded.get()
    }

    /// 缓冲行数（壳层与冒烟断言用；不含 GTK 文本插入副作用）。
    pub fn line_count(&self) -> usize {
        self.buffer.borrow().len()
    }

    /// 缓冲行文本快照（冒烟断言失败反馈行用；渲染形态与 GTK 视图一致，
    /// 不含插入副作用）。
    pub fn lines_text(&self) -> Vec<String> {
        self.buffer.borrow().lines().map(str::to_string).collect()
    }

    /// 切换展开态（唯一收口 win.toggle-log action 调用；按钮/动画/位置记忆同步）。
    ///
    /// 位置换算实证：Paned `position` = 起始子 body 高度（从上沿量），故展开时
    /// `position = total - 记忆日志高度`；收起时先记 `total - position` 再收起
    /// （收起后 Revealer 量 0，position 会被顶到满高，那时再读就丢了）。
    pub fn set_expanded(&self, on: bool) {
        if on == self.expanded.get() {
            return;
        }
        self.expanded.set(on);
        self.toggle.set_label(toggle_label(on));
        if let Some(paned) = self.paned.borrow().as_ref() {
            let total = paned.height();
            if on {
                // total <= 0（未分配）时跳过：UI 交互必先于分配发生（点击/按键时
                // 窗口已映射分配），此分支仅为测试期兜底，交给 GTK requisition 分配。
                if total > 0 {
                    paned.set_position(position_for_log_height(total, self.last_log_height.get()));
                }
            } else if should_remember_log_height(total - paned.position()) {
                self.last_log_height.set(total - paned.position());
            }
        }
        self.revealer.set_reveal_child(on);
    }

    /// 追加一行日志（中文消息原样入缓冲；按级别着色并自动滚到底）。
    pub fn append(&self, level: LogLevel, message: &str) {
        append_log(&self.view, &self.buffer, level, message);
    }
}

/// 追加一行日志（**自由函数**：供 `LogPanel::append` 与导出回调共用）。
///
/// ㊾轮（Q-P50c）：导出按钮的回调**不持有 `LogPanel` 本身**（该类型未派生 `Clone`）→
/// 共享 `view`（gtk 对象可克隆）+ `buffer`（`Rc<RefCell<..>>`）即可完成「取行 + 回显」。
fn append_log(view: &TextView, buffer: &RefCell<LogBuffer>, level: LogLevel, message: &str) {
    let line = format_line(level, &timestamp(), message);
    let was_empty = buffer.borrow().is_empty();
    buffer.borrow_mut().push(line.clone());

    let text_buffer = view.buffer();
    let mut end = text_buffer.end_iter();
    let payload = if was_empty { line } else { format!("\n{line}") };
    match level.tag() {
        Some(tag) => text_buffer.insert_with_tags_by_name(&mut end, &payload, &[tag]),
        None => text_buffer.insert(&mut end, &payload),
    }
    // 自动滚到底：end_iter 已被 insert 推进到行尾。
    view.scroll_to_iter(&mut end, 0.0, false, 0.0, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_buffer_is_fifo_with_capacity() {
        let mut buffer = LogBuffer::with_capacity(3);
        buffer.push("a".into());
        buffer.push("b".into());
        buffer.push("c".into());
        assert_eq!(buffer.len(), 3);
        buffer.push("d".into());
        assert_eq!(buffer.len(), 3, "满载后必须维持容量");
        assert_eq!(
            buffer.lines().collect::<Vec<_>>(),
            vec!["b", "c", "d"],
            "满载应丢最旧"
        );
        buffer.clear();
        assert!(buffer.is_empty());
        assert_eq!(buffer.capacity(), 3);
    }

    #[test]
    fn log_buffer_guards_zero_capacity() {
        let mut buffer = LogBuffer::with_capacity(0);
        buffer.push("only".into());
        assert_eq!(buffer.len(), 1);
        buffer.push("second".into());
        assert_eq!(buffer.lines().collect::<Vec<_>>(), vec!["second"]);
    }

    #[test]
    fn format_line_is_pure_with_injected_stamp() {
        assert_eq!(
            format_line(LogLevel::Info, "10:00:00", "导航：视频"),
            "[10:00:00] INFO 导航：视频"
        );
        assert_eq!(
            format_line(LogLevel::Warn, "00:00:00", "保存失败"),
            "[00:00:00] WARN 保存失败"
        );
        assert_eq!(
            format_line(LogLevel::Error, "23:59:59", "boom"),
            "[23:59:59] ERROR boom"
        );
    }

    #[test]
    fn level_prefix_and_tag_mapping_is_closed() {
        assert_eq!(
            LogLevel::ALL.map(LogLevel::prefix),
            ["INFO", "WARN", "ERROR"]
        );
        assert_eq!(LogLevel::Info.tag(), None, "Info 不着色，跟随主题默认前景");
        assert_eq!(LogLevel::Warn.tag(), Some("log-warn"));
        assert_eq!(LogLevel::Error.tag(), Some("log-error"));
    }

    #[test]
    fn toggle_label_follows_expanded_state() {
        assert_eq!(toggle_label(false), TOGGLE_LABEL_COLLAPSED);
        assert_eq!(toggle_label(true), TOGGLE_LABEL_EXPANDED);
        assert!(TOGGLE_LABEL_COLLAPSED.contains('▾'));
        assert!(TOGGLE_LABEL_EXPANDED.contains('▴'));
    }

    #[test]
    fn position_conversion_floors_body_height() {
        // total=700，记忆日志高度 200 → body 位置 500。
        assert_eq!(position_for_log_height(700, 200), 500);
        // 记忆日志高度 0（从未拖拽过）→ body 满高、日志区 0（展开由 Revealer 接管）。
        assert_eq!(position_for_log_height(700, 0), 700);
        // 记忆日志高度接近 total → body 将被压扁，保底 LOG_MIN_HEIGHT。
        assert_eq!(position_for_log_height(700, 690), LOG_MIN_HEIGHT);
        // 日志高度大于 total（窗口被压扁）时同样保底。
        assert_eq!(position_for_log_height(400, 900), LOG_MIN_HEIGHT);
    }

    #[test]
    fn log_height_memory_ignores_dragged_too_small() {
        assert!(should_remember_log_height(LOG_MIN_HEIGHT + 1));
        assert!(!should_remember_log_height(LOG_MIN_HEIGHT), "过矮不记忆");
        assert!(!should_remember_log_height(0));
    }
}
