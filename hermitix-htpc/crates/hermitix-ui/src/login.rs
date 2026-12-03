//! 登录页（任务 B-2：用户登录页面；B-2b 弹窗页内化：模态窗 → 内容栈页）。
//!
//! 契约口径：
//! - 登录请求（用户名/密码）由 app 组装层经 `LoginBridge` 注入的执行器完成
//!   （lobby `AuthAdapter` → `/api/auth/login`，令牌轮换由 net TokenStore 托管）；
//!   本模块只做表单呈现、客户端校验与结果反馈，零网络直连。
//! - 异步桥（05 §9.3 UiMsg 同款通道）：`async_channel` sender 由 app 持入 tokio
//!   任务，结果经 `glib::spawn_future_local` 回合 GTK 主循环（R6/GLib 单线程纪律）。
//! - 「登出」为本地会话清除（服务端无 logout 端点；设备吊销走
//!   `/api/devices/{id}/revoke`，随账号管理批次接入）；remember/tokens.json 持久化
//!   随 hermitix-settings 批次落地，本页不提供「记住我」复选框（禁假功能）。
//! - 未配置服务端地址时提交：直接失败反馈（禁默认地址兜底，反硬编码纪律）。
//!
//! 家庭成员列表（Q1，05 §2.1「独立 Profile」终裁态）：账号卡上方常驻「成员」卡——
//! 编译期家庭词汇（core `FAMILY_MEMBERS`）∪ 磁盘已建 Profile 目录扫描
//! （`hermitix_core::profile::family_members`），行序即清单序；行三态文案
//! 当前/已创建/未创建。点击非当前成员 → app 注入的 `on_switch`（None=接线缺失
//! 显式未启用反馈，禁假切换）；切换机制=先退后起 relaunch（当前 exe 带
//! `--profile=<name>`，P1-6 优雅重启同范式），不在进程内热换 Profile（app 装配
//! 面=启动期单 Profile，02 §5.2）。
//!
//! 服务端发现区（B-3，用户指令「服务端地址不要藏那么深，登录页 mDNS 自动发现
//! 加下拉选择」）：账号卡上方常驻「服务端」卡——下拉候选（mDNS 广播，TXT 带
//! version/caps_hint/voice）+ 手动地址兜底 + 重新发现钮；发现执行器/选定执行器
//! 由 app 注入（`on_discover`/`on_select`，None=接线缺失给显式未启用反馈，
//! 禁假功能）。选定=app 侧归一化（`net::discovery::normalize_base_url`）后落盘
//! `ConfigStore::save_server_url`，与设置页入口同一存储键（设置页保留为高级项）。
//! 发现回合复用登录异步桥同款通道（`DiscoveryEvent` → `spawn_future_local`）。
//!
//! 形态（B-2b）：本页为 stack 内容页（与总览/五域同构，经 `win.navigate` 切页），
//! 不再是模态窗——头部登录按钮、Ctrl+L 快捷键与侧栏「登录」项共用同一入口；
//! 原「取消」语义（收起弹窗）随模态一并删除。

use std::cell::RefCell;
use std::rc::Rc;

use async_channel::Sender;
use gtk4::gio::prelude::ListModelExt;
use gtk4::prelude::*;

use crate::pages::{page_header, section};
use hermitix_core::profile::FamilyMember;
use hermitix_net::discovery::{normalize_base_url, DiscoveredServer};

/// 登录请求（表单最小集；密码仅此一次经 channel 交执行器，不落任何持久层）。
#[derive(Debug, Clone)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    /// 设备名（服务端 deviceName；缺省由执行器填当前主机名）。
    pub device_name: Option<String>,
}

/// 登录结果：成功携带用户摘要，失败携带人读原因。
#[derive(Debug, Clone)]
pub enum LoginOutcome {
    Success(LoggedInUser),
    Failure(String),
}

/// 已登录用户摘要（header 状态与反馈展示用）。
#[derive(Debug, Clone)]
pub struct LoggedInUser {
    pub username: String,
    pub role: String,
}

/// 登录提交（app 注入）：须在 **非 GTK 线程**完成（tokio 任务），结果经
/// `sender` 回传主循环；线程上下文不满足时允许同步直接回传失败。
pub type LoginSubmitFn = Rc<dyn Fn(LoginRequest, Sender<LoginOutcome>) + 'static>;
/// 登出（app 注入）：清除进程内会话（令牌库清空 + 会话引用释放）。
pub type LogoutFn = Rc<dyn Fn() + 'static>;

/// 服务端发现回合事件（B-3）：`Ready`=候选列表（可为空=广播窗口内无服务端
/// 广播，非失败），`Failed`=发现执行器不可用或失败原因。
#[derive(Debug, Clone)]
pub enum DiscoveryEvent {
    Ready(Vec<DiscoveredServer>),
    Failed(String),
}

/// 发现执行器（app 注入）：mDNS 浏览为阻塞型调用，须在 **非 GTK 线程**完成
/// （app 侧 std::thread 承载），结果经 `sender` 回传主循环。
pub type DiscoverFn = Rc<dyn Fn(Sender<DiscoveryEvent>) + 'static>;
/// 选定执行器（app 注入）：归一化（`net::discovery::normalize_base_url`）后落盘
/// `ConfigStore::save_server_url`，与设置页入口同一存储键；`Ok`=已连接并保存。
pub type SelectFn = Rc<dyn Fn(String) -> Result<(), String> + 'static>;

/// 成员切换执行器（app 注入，Q1）：relaunch 当前进程带 `--profile=<name>`
/// （先退后起，P1-6 范式）。`Ok`=继任进程已拉起（本进程随即退场）；
/// `Err`=拉起失败（人读原因）。同步阻塞型：内部只做 spawn+quit 两动作。
pub type MemberSwitchFn = Rc<dyn Fn(String) -> Result<(), String> + 'static>;

/// 注册请求（Q2-b：引导态创建管理员账号；表非空时服务端以 401 拒绝）。
/// email 可缺省（服务端 `email?:str`）。
#[derive(Debug, Clone)]
pub struct RegisterRequest {
    pub username: String,
    pub password: String,
    pub email: Option<String>,
}

/// 注册提交（app 注入）：同 `LoginSubmitFn` 线程纪律（非 GTK 线程执行，结果经
/// `sender` 回传）；结果复用 `LoginOutcome`（成功=已入会话的账号摘要）。
pub type RegisterSubmitFn = Rc<dyn Fn(RegisterRequest, Sender<LoginOutcome>) + 'static>;

/// 登录上下文（app 组装层注入；UI 不持有令牌与网络执行器）。
#[derive(Clone)]
pub struct LoginContext {
    /// 当前 Profile 配置的服务端地址（表单展示；None=未配置）。
    pub server_url: Option<String>,
    pub on_submit: LoginSubmitFn,
    pub on_logout: LogoutFn,
    /// 服务端发现执行器（B-3；None=接线缺失，发现区给显式未启用反馈）。
    pub on_discover: Option<DiscoverFn>,
    /// 服务端选定保存执行器（B-3；None=显式未启用反馈，禁假保存）。
    pub on_select: Option<SelectFn>,
    /// 家庭成员清单（Q1；app 启动期快照，行序=core 清单序）。
    pub members: Vec<FamilyMember>,
    /// 当前 Profile 名（成员列表「当前」态与自点判据的单一事实源）。
    pub current_profile: String,
    /// 成员切换执行器（Q1；None=显式未启用反馈，禁假切换）。
    pub on_switch: Option<MemberSwitchFn>,
    /// 注册执行器（Q2-b；None=显式未启用反馈，禁假注册）。引导态创建管理员；
    /// 系统已有账号后服务端拒绝（401/403=需管理员授权，非缺陷）。
    pub on_register: Option<RegisterSubmitFn>,
}

/// 客户端校验（纯函数）：用户名/密码去空白后均不得为空。
/// 返回 None=校验通过，Some=人读错误原因。
pub fn validate_credentials(username: &str, password: &str) -> Option<String> {
    if username.trim().is_empty() || password.trim().is_empty() {
        return Some("用户名或密码不能为空".to_string());
    }
    None
}

/// 服务端展示文案（纯函数）：None=未配置（禁默认地址兜底）。
pub fn server_display(server_url: Option<&str>) -> String {
    match server_url {
        Some(url) => format!("服务端：{url}"),
        None => "服务端：未配置（可在上方选择或手动输入）".to_string(),
    }
}

/// 成功摘要文案（纯函数）。
pub fn success_summary(user: &LoggedInUser) -> String {
    format!("已登录：{}（{}）", user.username, user.role)
}

// —— 家庭成员区纯函数族（Q1）——

/// 成员行文案（纯函数，单一事实源；三态：当前 / 已创建 / 未创建——
/// 未创建=磁盘无该 Profile 目录，点击进入将首建，非错误态）。
pub fn member_label(member: &FamilyMember, current_profile: &str) -> String {
    let state = if member.name == current_profile {
        "当前"
    } else if member.created {
        "已创建"
    } else {
        "未创建"
    };
    format!("{} · {state}", member.name)
}

/// 自点当前成员反馈（纯函数）：无动作可做（已在目标 Profile）。
pub fn current_member_feedback(name: &str) -> String {
    format!("当前已在 Profile {name}")
}

/// 切换已启动反馈（纯函数）：继任进程拉起后本进程即退场。
pub fn switch_started_feedback(name: &str) -> String {
    format!("正在切换到 Profile {name}，应用将重启…")
}

/// 切换未启用反馈（纯函数）：接线缺失显式说明，禁静默无反馈。
pub fn switch_disabled_feedback() -> String {
    "成员切换功能未启用（无法切换 Profile）".to_string()
}

// —— 注册区纯函数族（Q2-b；规则镜像服务端 AuthServiceImpl.register，
// 仅为即时反馈——服务端仍是唯一权威，拒绝以服务端响应为准）——

/// 注册客户端校验（纯函数）：用户名 2-64 位小写字母/数字/下划线/连字符
///（trim+lowercase 后判，与服务端归一化同口径）、密码 6-128 位。
pub fn validate_registration(username: &str, password: &str) -> Option<String> {
    let normalized = username.trim().to_lowercase();
    if !(2..=64).contains(&normalized.chars().count())
        || !normalized
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    {
        return Some("用户名须为 2-64 位小写字母/数字/下划线/连字符".to_string());
    }
    let length = password.chars().count();
    if !(6..=128).contains(&length) {
        return Some("密码长度须为 6-128".to_string());
    }
    None
}

/// 注册区常驻提示（纯函数）：双态口径——系统首次部署可匿名创建管理员，其后
/// 新成员需管理员授权（此时本入口提交将得到服务端 401/403，非功能缺陷）。
pub fn register_hint() -> String {
    "注册：系统首次部署时创建管理员账号；已有账号后需管理员授权".to_string()
}

/// 注册未启用反馈（纯函数）：接线缺失显式说明，禁静默无反馈。
pub fn register_disabled_feedback() -> String {
    "注册功能未启用".to_string()
}

/// header 会话标签文案（纯函数，单一事实源；壳层 apply_session / 服务端变更
/// 通知共用本口径，禁各处私有拼接）：
/// 已登录=用户名优先；未登录=服务端地址 + 「未登录」；未配置=显式提示。
pub fn header_session_text(server_url: Option<&str>, user: Option<&LoggedInUser>) -> String {
    match user {
        Some(user) => format!("已登录：{}", user.username),
        None => match server_url {
            Some(url) => format!("{url} · 未登录"),
            None => "未配置服务端地址".to_string(),
        },
    }
}

// —— 服务端发现区纯函数族（B-3）——

/// 服务端下拉占位行文案（纯函数）：行 0 恒为占位，不与候选混淆（候选行从 1 起）。
pub const SERVER_PICKER_PLACEHOLDER: &str = "（选择服务端地址）";

/// 候选项行文案（纯函数）：`base_url（来源 · 版本）`；版本缺失显式「未知」，
/// 禁编造版本号。
pub fn server_option_label(server: &DiscoveredServer) -> String {
    let version = server.version.as_deref().unwrap_or("未知");
    format!("{}（{} · {version}）", server.base_url, server.source)
}

/// 行号→候选取值（纯函数）：0=占位行 None；越界 None（冒烟钩子同用本映射）。
pub fn candidate_at(candidates: &[DiscoveredServer], row: usize) -> Option<&DiscoveredServer> {
    if row == 0 {
        return None;
    }
    candidates.get(row - 1)
}

/// 发现进行中反馈（纯函数）。
pub fn discovering_feedback() -> String {
    "正在通过 mDNS 发现服务端…".to_string()
}

/// 发现结果反馈（纯函数）：空=广播窗口内无服务端（提示手动兜底），
/// 非空=发现计数。
pub fn discovery_feedback(count: usize) -> String {
    if count == 0 {
        "未发现服务端广播，可手动输入地址或点击「重新发现」".to_string()
    } else {
        format!("发现 {count} 个服务端，请从下拉中选择")
    }
}

/// 发现失败反馈（纯函数）：线索透传 + 手动兜底提示（禁终结性文案）。
pub fn discovery_failed_feedback(reason: &str) -> String {
    format!("服务端发现失败：{reason}（可手动输入地址）")
}

/// 发现未启用反馈（纯函数）：接线缺失显式说明，禁静默无反馈。
pub fn discovery_disabled_feedback() -> String {
    "服务端发现功能未启用（可手动输入地址）".to_string()
}

/// 保存未启用反馈（纯函数）：接线缺失显式说明，禁假保存。
pub fn select_disabled_feedback() -> String {
    "服务端保存功能未启用（无法保存地址）".to_string()
}

/// 手动地址预览（纯函数）：归一化成功=将连接并保存的目标地址；
/// 无法归一化=输入提示（禁默认地址兜底）。
pub fn manual_preview(raw: &str) -> String {
    match normalize_base_url(raw) {
        Some(url) => format!("将连接并保存：{url}"),
        None => "请输入服务端地址（如 nas.lan）".to_string(),
    }
}

/// 选定成功反馈（纯函数）：目标地址全量回显（用户确认落盘值）。
pub fn select_feedback(base_url: &str) -> String {
    format!("已连接并保存：{base_url}")
}

/// 登录页（B-2b：内容栈页；壳层令牌）。
///
/// 异步桥结构：submit → context.on_submit(request, sender)；本页经
/// `glib::spawn_future_local` 持有 receiver 循环，结果回主线程更新反馈/摘要，
/// 并经 `on_state` 通知壳层（header 状态标签与按钮文案）。
///
/// 服务端发现区（B-3）同构：discover → context.on_discover(sender)，结果回合
/// 主循环重建下拉候选；选定（下拉行 / 手动连接）→ context.on_select(raw)，
/// 成功即刷新账号卡服务端行并经 `on_server_changed` 通知壳层 header。
///
/// Clone 为指针级克隆（GTK 封装类型语义），供壳层持有与冒烟驱动。
#[derive(Clone)]
pub struct LoginPage {
    /// 页根（入 stack；与域页同一 CSS 页结构）。
    pub(crate) page: gtk4::Box,
    username_entry: gtk4::Entry,
    password_entry: gtk4::PasswordEntry,
    feedback: gtk4::Label,
    submit_button: gtk4::Button,
    logout_button: gtk4::Button,
    summary: gtk4::Label,
    // —— 服务端发现区（B-3）——
    /// 候选下拉（行 0=占位；行 1..=候选，与 `server_candidates` 同序）。
    dropdown: gtk4::DropDown,
    /// 候选重建（Ready 回合 + 冒烟直灌共用：清空旧行 + 占位行 + 新候选 + 回落选中）。
    rebuild_candidates: Rc<dyn Fn(Vec<DiscoveredServer>) + 'static>,
    /// 当前候选集合（行号-1 映射的单一事实源；冒烟 `inject_discovery` 直写）。
    server_candidates: Rc<RefCell<Vec<DiscoveredServer>>>,
    /// 手动地址输入（下拉无候选/广播不可达时的兜底入口）。
    manual_entry: gtk4::Entry,
    /// 发现区反馈行（发现中/计数/失败/已保存）。
    server_feedback: gtk4::Label,
    /// 账号卡服务端行（选定/手动保存后同步刷新）。
    server: gtk4::Label,
    /// 发现触发（重新发现钮 + build 自动发现 + 冒烟钩子共用同一闭包）。
    discover_trigger: Rc<dyn Fn() + 'static>,
    /// 重新发现钮（冒烟轮询忙态用）。
    discover_button: gtk4::Button,
    /// 手动连接钮（冒烟 `activate_connect` 驱动）。
    connect_button: gtk4::Button,
}

impl LoginPage {
    pub fn build(
        context: &LoginContext,
        on_state: impl Fn(Option<LoggedInUser>) + 'static,
        on_server_changed: Option<Rc<dyn Fn(Option<String>)>>,
    ) -> Self {
        let (page, _hint) = page_header("登录", "登录后同步五域媒体库的服务端数据", &[]);

        // 账号卡服务端行：随上方「服务端」卡选定/手动保存同步刷新。
        let server = gtk4::Label::new(Some(&server_display(context.server_url.as_deref())));
        server.set_halign(gtk4::Align::Start);
        server.add_css_class("hermitix-caption");
        // 当前服务端地址（页内单一事实源：选定成功即写，账号卡行与壳层通知
        // 均从此处读，禁双写漂移）。
        let current_server = Rc::new(RefCell::new(context.server_url.clone()));

        // —— 服务端卡（B-3）：下拉候选 + 手动兜底 + 重新发现 ——
        let server_candidates: Rc<RefCell<Vec<DiscoveredServer>>> =
            Rc::new(RefCell::new(Vec::new()));
        let string_list = gtk4::StringList::new(&[SERVER_PICKER_PLACEHOLDER]);
        let dropdown = gtk4::DropDown::new(Some(string_list.clone()), None::<gtk4::Expression>);
        dropdown.set_hexpand(true);
        dropdown.add_css_class("hermitix-entry");

        let manual_entry = gtk4::Entry::new();
        manual_entry.set_placeholder_text(Some("手动地址（如 nas.lan）"));
        manual_entry.add_css_class("hermitix-entry");

        let server_feedback = gtk4::Label::new(Some(&discovering_feedback()));
        server_feedback.set_halign(gtk4::Align::Start);
        server_feedback.set_wrap(true);
        server_feedback.add_css_class("hermitix-hint");

        let discover_button = gtk4::Button::with_label("重新发现");
        discover_button.add_css_class("hermitix-btn-ghost");
        let connect_button = gtk4::Button::with_label("连接");
        connect_button.add_css_class("hermitix-btn");
        let server_buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        server_buttons.set_halign(gtk4::Align::Start);
        server_buttons.append(&discover_button);
        server_buttons.append(&connect_button);

        let (server_card, server_slot) = section("服务端");
        server_slot.append(&dropdown);
        server_slot.append(&manual_entry);
        server_slot.append(&server_buttons);
        server_slot.append(&server_feedback);
        page.append(&server_card);

        // 候选重建（下拉行 0=占位 + 候选行；计数走 `ListModelExt::n_items`
        // ——gtk4 0.11 StringList 自身无计数直读口，经 gio ListModel 特型取）。
        let rebuild_candidates: Rc<dyn Fn(Vec<DiscoveredServer>) + 'static> = {
            let string_list = string_list.clone();
            let store = server_candidates.clone();
            Rc::new(move |candidates: Vec<DiscoveredServer>| {
                string_list.splice(0, string_list.n_items(), &[SERVER_PICKER_PLACEHOLDER]);
                for candidate in &candidates {
                    let label = server_option_label(candidate);
                    string_list.append(&label);
                }
                *store.borrow_mut() = candidates;
            })
        };
        let rebuild_candidates_for_trigger = rebuild_candidates.clone();

        // 发现回合：app 执行器（std::thread 承载 mDNS 浏览）→ channel → 主循环。
        let dropdown_for_trigger = dropdown.clone();
        let discover_trigger: Rc<dyn Fn() + 'static> = {
            let context = context.clone();
            let rebuild_candidates = rebuild_candidates_for_trigger.clone();
            let server_feedback = server_feedback.clone();
            let discover_button = discover_button.clone();
            Rc::new(move || {
                server_feedback.set_text(&discovering_feedback());
                discover_button.set_sensitive(false);
                let Some(on_discover) = context.on_discover.clone() else {
                    server_feedback.set_text(&discovery_disabled_feedback());
                    discover_button.set_sensitive(true);
                    return;
                };
                let (sender, receiver) = async_channel::bounded::<DiscoveryEvent>(1);
                on_discover(sender);
                let rebuild_candidates = rebuild_candidates.clone();
                let server_feedback = server_feedback.clone();
                let discover_button = discover_button.clone();
                let dropdown = dropdown_for_trigger.clone();
                gtk4::glib::spawn_future_local(async move {
                    // 单回合：收到 Ready/Failed 即收敛（发送方随执行器线程结束
                    // 而 drop，recv 报错时静默退出循环）。
                    while let Ok(event) = receiver.recv().await {
                        match event {
                            DiscoveryEvent::Ready(candidates) => {
                                let count = candidates.len();
                                (rebuild_candidates)(candidates);
                                dropdown.set_selected(0);
                                server_feedback.set_text(&discovery_feedback(count));
                            }
                            DiscoveryEvent::Failed(reason) => {
                                server_feedback.set_text(&discovery_failed_feedback(&reason));
                            }
                        }
                    }
                    discover_button.set_sensitive(true);
                });
            })
        };
        let discover_on_click = discover_trigger.clone();
        discover_button.connect_clicked(move |_| discover_on_click());

        // 下拉选定 → on_select 归一化落盘（用户指令「下拉选择即可」：选中即保存）。
        let select_from_candidate: Rc<dyn Fn(u32)> = Rc::new({
            let context = context.clone();
            let server_candidates = server_candidates.clone();
            let server_feedback = server_feedback.clone();
            let server = server.clone();
            let current_server = current_server.clone();
            let on_server_changed = on_server_changed.clone();
            move |row: u32| {
                if row == 0 {
                    return; // 占位行：不动作（重建会回落至此，勿清反馈）
                }
                let candidates = server_candidates.borrow();
                let Some(candidate) = candidate_at(&candidates, row as usize) else {
                    server_feedback.set_text("所选候选项已失效，请重新发现");
                    return;
                };
                let base_url = candidate.base_url.clone();
                let Some(on_select) = context.on_select.clone() else {
                    server_feedback.set_text(&select_disabled_feedback());
                    return;
                };
                drop(candidates);
                match on_select(base_url.clone()) {
                    Ok(()) => {
                        *current_server.borrow_mut() = Some(base_url.clone());
                        server.set_text(&server_display(Some(&base_url)));
                        server_feedback.set_text(&select_feedback(&base_url));
                        if let Some(notify) = &on_server_changed {
                            notify(Some(base_url));
                        }
                    }
                    Err(error) => server_feedback.set_text(&format!("保存失败：{error}")),
                }
            }
        });
        let select_for_change = select_from_candidate.clone();
        dropdown.connect_selected_item_notify(move |dropdown| {
            select_for_change(dropdown.selected());
        });

        // 手动连接：normalize 预览 → on_select（raw 交 app 归一化落盘，同设置页键）。
        let manual_connect = {
            let context = context.clone();
            let manual_entry = manual_entry.clone();
            let server_feedback = server_feedback.clone();
            let server = server.clone();
            let current_server = current_server.clone();
            let on_server_changed = on_server_changed.clone();
            let dropdown = dropdown.clone();
            move || {
                let raw = manual_entry.text().to_string();
                let Some(base_url) = normalize_base_url(&raw) else {
                    server_feedback.set_text(&manual_preview(&raw));
                    return;
                };
                let Some(on_select) = context.on_select.clone() else {
                    server_feedback.set_text(&select_disabled_feedback());
                    return;
                };
                match on_select(raw) {
                    Ok(()) => {
                        *current_server.borrow_mut() = Some(base_url.clone());
                        server.set_text(&server_display(Some(&base_url)));
                        server_feedback.set_text(&select_feedback(&base_url));
                        dropdown.set_selected(0); // 回落占位行（notify 行 0 无动作）
                        if let Some(notify) = &on_server_changed {
                            notify(Some(base_url));
                        }
                    }
                    Err(error) => server_feedback.set_text(&format!("保存失败：{error}")),
                }
            }
        };
        connect_button.connect_clicked(move |_| manual_connect());

        // —— 成员卡（Q1）：家庭清单 + 切换入口（app 注入 relaunch，先退后起）——
        let (members_card, members_slot) = section("成员");
        let members_feedback = gtk4::Label::new(Some(" "));
        members_feedback.set_halign(gtk4::Align::Start);
        members_feedback.set_wrap(true);
        members_feedback.add_css_class("hermitix-hint");
        for member in &context.members {
            let label = member_label(member, &context.current_profile);
            let row = gtk4::Button::with_label(&label);
            row.add_css_class("hermitix-btn-ghost");
            row.set_hexpand(true);
            row.set_halign(gtk4::Align::Fill);
            // 点击闭包预克隆（禁嵌套闭包直捕外层 captured 变量——E0507 范式）：
            // 当前成员=无动作反馈；其余=app 切换执行器（None=显式未启用）。
            let name = member.name.clone();
            let current = context.current_profile.clone();
            let on_switch = context.on_switch.clone();
            let members_feedback = members_feedback.clone();
            row.connect_clicked(move |_| {
                if name == current {
                    members_feedback.set_text(&current_member_feedback(&current));
                    return;
                }
                let Some(on_switch) = on_switch.clone() else {
                    members_feedback.set_text(&switch_disabled_feedback());
                    return;
                };
                match on_switch(name.clone()) {
                    Ok(()) => members_feedback.set_text(&switch_started_feedback(&name)),
                    Err(error) => members_feedback.set_text(&format!("切换失败：{error}")),
                }
            });
            members_slot.append(&row);
        }
        members_slot.append(&members_feedback);
        page.append(&members_card);

        // —— 账号卡 ——
        let username_entry = gtk4::Entry::new();
        username_entry.set_placeholder_text(Some("用户名"));
        username_entry.add_css_class("hermitix-entry");
        let password_entry = gtk4::PasswordEntry::new();
        password_entry.set_show_peek_icon(true);
        password_entry.set_placeholder_text(Some("密码"));
        password_entry.add_css_class("hermitix-entry");

        let summary = gtk4::Label::new(Some("未登录"));
        summary.set_halign(gtk4::Align::Start);
        summary.add_css_class("hermitix-body");
        let feedback = gtk4::Label::new(Some(" "));
        feedback.set_halign(gtk4::Align::Start);
        feedback.set_wrap(true);
        feedback.add_css_class("hermitix-hint");

        let submit_button = gtk4::Button::with_label("登录");
        submit_button.add_css_class("hermitix-btn");
        let logout_button = gtk4::Button::with_label("登出");
        logout_button.add_css_class("hermitix-btn-ghost");
        logout_button.set_sensitive(false);
        let buttons = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        buttons.set_halign(gtk4::Align::Start);
        buttons.append(&submit_button);
        buttons.append(&logout_button);

        let (card, slot) = section("账号");
        slot.append(&server);
        slot.append(&username_entry);
        slot.append(&password_entry);
        slot.append(&summary);
        slot.append(&feedback);
        slot.append(&buttons);

        // —— 注册卡（Q2-b：引导态创建管理员；非引导=服务端 401/403 显式失败）——
        // 位置在账号卡之后构建、先于账号卡 append（视觉序：成员 → 注册 → 账号），
        // 因成功回执要复用账号卡的 summary/登出入口 widgets。
        let (register_card, register_slot) = section("注册");
        let register_username = gtk4::Entry::new();
        register_username.set_placeholder_text(Some("新用户名（2-64 位小写字母/数字/_-）"));
        register_username.add_css_class("hermitix-entry");
        let register_password = gtk4::PasswordEntry::new();
        register_password.set_show_peek_icon(true);
        register_password.set_placeholder_text(Some("密码（6-128 位）"));
        register_password.add_css_class("hermitix-entry");
        let register_email = gtk4::Entry::new();
        register_email.set_placeholder_text(Some("邮箱（可选）"));
        register_email.add_css_class("hermitix-entry");
        let register_feedback = gtk4::Label::new(Some(&register_hint()));
        register_feedback.set_halign(gtk4::Align::Start);
        register_feedback.set_wrap(true);
        register_feedback.add_css_class("hermitix-hint");
        let register_button = gtk4::Button::with_label("创建账号");
        register_button.add_css_class("hermitix-btn");
        register_slot.append(&register_username);
        register_slot.append(&register_password);
        register_slot.append(&register_email);
        register_slot.append(&register_feedback);
        register_slot.append(&register_button);

        // 注册提交（E0507 范式：预克隆后 move；None=显式未启用反馈）。
        let context_for_register = context.clone();
        let register_username_for_click = register_username.clone();
        let register_password_for_click = register_password.clone();
        let register_email_for_click = register_email.clone();
        let register_feedback_for_click = register_feedback.clone();
        let register_button_for_click = register_button.clone();
        let (register_sender, register_receiver) = async_channel::bounded::<LoginOutcome>(1);
        register_button.connect_clicked(move |_| {
            let username = register_username_for_click.text().to_string();
            let password = register_password_for_click.text().to_string();
            if let Some(message) = validate_registration(&username, &password) {
                register_feedback_for_click.set_text(&message);
                return;
            }
            register_button_for_click.set_sensitive(false);
            register_feedback_for_click.set_text("注册中…");
            let email = {
                let raw = register_email_for_click.text().to_string();
                if raw.trim().is_empty() {
                    None
                } else {
                    Some(raw)
                }
            };
            let request = RegisterRequest {
                username,
                password,
                email,
            };
            let Some(on_register) = context_for_register.on_register.clone() else {
                register_button_for_click.set_sensitive(true);
                register_feedback_for_click.set_text(&register_disabled_feedback());
                return;
            };
            (on_register)(request, register_sender.clone());
        });

        page.append(&register_card);
        page.append(&card);

        // —— 提交：客户端校验 → 忙态 → app 执行器（异步桥）——
        let context_for_submit = context.clone();
        let username_for_submit = username_entry.clone();
        let password_for_submit = password_entry.clone();
        let feedback_for_submit = feedback.clone();
        let button_for_busy = submit_button.clone();
        let (sender, receiver) = async_channel::bounded::<LoginOutcome>(1);
        submit_button.connect_clicked(move |_| {
            let username = username_for_submit.text().to_string();
            let password = password_for_submit.text().to_string();
            if let Some(message) = validate_credentials(&username, &password) {
                feedback_for_submit.set_text(&message);
                return;
            }
            button_for_busy.set_sensitive(false);
            feedback_for_submit.set_text("登录中…");
            let request = LoginRequest {
                username,
                password,
                device_name: None,
            };
            (context_for_submit.on_submit)(request, sender.clone());
        });
        // 结果回主线程：反馈 + 壳层状态通知（成功即更新页内摘要与登出入口）。
        let feedback_for_outcome = feedback.clone();
        let button_for_outcome = submit_button.clone();
        let summary_for_outcome = summary.clone();
        let logout_for_outcome = logout_button.clone();
        let on_state = Rc::new(on_state);
        let on_state_for_outcome = on_state.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(outcome) = receiver.recv().await {
                match &outcome {
                    LoginOutcome::Success(user) => {
                        feedback_for_outcome.set_text(&success_summary(user));
                        summary_for_outcome.set_text(&success_summary(user));
                        logout_for_outcome.set_sensitive(true);
                        on_state_for_outcome(Some(user.clone()));
                    }
                    LoginOutcome::Failure(message) => {
                        feedback_for_outcome.set_text(&format!("登录失败：{message}"));
                        on_state_for_outcome(None);
                    }
                }
                button_for_outcome.set_sensitive(true);
            }
        });

        // 注册结果回主线程：与登录同口径（成功入会话=更新摘要/登出入口/壳层状态）；
        // 置于 on_state 包装之后，复用同一 Rc 句柄（禁提前 move）。
        let register_feedback_for_outcome = register_feedback.clone();
        let register_button_for_outcome = register_button.clone();
        let summary_for_register = summary.clone();
        let logout_for_register = logout_button.clone();
        let on_state_for_register = on_state.clone();
        gtk4::glib::spawn_future_local(async move {
            while let Ok(outcome) = register_receiver.recv().await {
                match &outcome {
                    LoginOutcome::Success(user) => {
                        register_feedback_for_outcome.set_text(&success_summary(user));
                        summary_for_register.set_text(&success_summary(user));
                        logout_for_register.set_sensitive(true);
                        register_button_for_outcome.set_sensitive(true);
                        on_state_for_register(Some(user.clone()));
                    }
                    LoginOutcome::Failure(message) => {
                        register_feedback_for_outcome.set_text(&format!("注册失败：{message}"));
                        register_button_for_outcome.set_sensitive(true);
                        on_state_for_register(None);
                    }
                }
            }
        });

        // —— 登出：本地会话清除 + 壳层复位（禁调用不存在的服务端 logout 端点）——
        let on_logout = context.on_logout.clone();
        let feedback_for_logout = feedback.clone();
        let summary_for_logout = summary.clone();
        let logout_button_for_logout = logout_button.clone();
        let on_state_for_logout = on_state.clone();
        logout_button.connect_clicked(move |_| {
            on_logout();
            feedback_for_logout.set_text("已登出（本地会话已清除）");
            summary_for_logout.set_text("未登录");
            logout_button_for_logout.set_sensitive(false);
            on_state_for_logout(None);
        });

        // build 自动发现一轮（用户指令「登录页 mDNS 自动发现」：进页即有候选）。
        discover_trigger();

        Self {
            page,
            username_entry,
            password_entry,
            feedback,
            submit_button,
            logout_button,
            summary,
            dropdown,
            rebuild_candidates,
            server_candidates,
            manual_entry,
            server_feedback,
            server,
            discover_trigger,
            discover_button,
            connect_button,
        }
    }

    // —— 冒烟/测试钩子 ——

    pub fn username_text(&self) -> String {
        self.username_entry.text().to_string()
    }

    pub fn feedback_text(&self) -> String {
        self.feedback.text().to_string()
    }

    /// 会话摘要钩子（冒烟断言登录/登出后的页内摘要文案）。
    pub fn summary_text(&self) -> String {
        self.summary.text().to_string()
    }

    pub fn submit_busy(&self) -> bool {
        !self.submit_button.is_sensitive()
    }

    pub fn logout_enabled(&self) -> bool {
        self.logout_button.is_sensitive()
    }

    pub fn set_credentials(&self, username: &str, password: &str) {
        self.username_entry.set_text(username);
        self.password_entry.set_text(password);
    }

    pub fn activate_submit(&self) {
        self.submit_button.emit_clicked();
    }

    pub fn activate_logout(&self) {
        self.logout_button.emit_clicked();
    }

    // —— 服务端发现区钩子（B-3 冒烟驱动）——

    /// 候选项标签列表（行 1..=n，与页内下拉同序；不含占位行）。
    pub fn server_options(&self) -> Vec<String> {
        self.server_candidates
            .borrow()
            .iter()
            .map(server_option_label)
            .collect()
    }

    /// 当前选中候选的 base_url（占位行/越界=None）。
    pub fn selected_server(&self) -> Option<String> {
        let row = self.dropdown.selected() as usize;
        if row == 0 {
            return None;
        }
        self.server_candidates
            .borrow()
            .get(row - 1)
            .map(|server| server.base_url.clone())
    }

    /// 选中指定候选（行号 0..n-1 → 下拉行 +1；选中即触发选定保存）。
    pub fn activate_select_server(&self, index: usize) {
        self.dropdown.set_selected(index as u32 + 1);
    }

    /// 触发一轮重新发现（与页内「重新发现」钮同一闭包）。
    pub fn activate_discover(&self) {
        (self.discover_trigger)();
    }

    /// 手动连接（与页内「连接」钮同一闭包；文本经 `set_manual_server` 预设）。
    pub fn activate_connect(&self) {
        self.connect_button.emit_clicked();
    }

    /// 预设手动地址输入框文本。
    pub fn set_manual_server(&self, raw: &str) {
        self.manual_entry.set_text(raw);
    }

    /// 直灌候选（冒烟专用：绕过 mDNS 发现执行器，等效 Ready 回合）。
    /// 与发现回合同一重建路径（`rebuild_candidates`）+ 反馈行同步。
    pub fn inject_discovery(&self, servers: Vec<DiscoveredServer>) {
        let count = servers.len();
        (self.rebuild_candidates)(servers);
        self.dropdown.set_selected(0);
        self.server_feedback.set_text(&discovery_feedback(count));
    }

    /// 发现区反馈文案（冒烟断言发现/保存回合）。
    pub fn server_feedback_text(&self) -> String {
        self.server_feedback.text().to_string()
    }

    /// 账号卡服务端行文案（冒烟断言选定后页内同步刷新）。
    pub fn server_display_text(&self) -> String {
        self.server.text().to_string()
    }

    /// 发现中忙态（冒烟轮询「重新发现」忙/闲，禁固定 sleep）。
    pub fn discover_busy(&self) -> bool {
        !self.discover_button.is_sensitive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(base_url: &str, version: Option<&str>) -> DiscoveredServer {
        let mut server =
            DiscoveredServer::new(base_url, hermitix_net::discovery::DiscoverySource::Mdns);
        server.version = version.map(str::to_string);
        server
    }

    #[test]
    fn validate_rejects_empty_either_field() {
        assert_eq!(
            validate_credentials("  ", "p"),
            Some("用户名或密码不能为空".to_string())
        );
        assert_eq!(
            validate_credentials("u", ""),
            Some("用户名或密码不能为空".to_string())
        );
        assert_eq!(validate_credentials("u", "p"), None);
    }

    #[test]
    fn server_display_marks_unconfigured_without_fallback() {
        assert_eq!(
            server_display(Some("http://nas:47850")),
            "服务端：http://nas:47850"
        );
        assert!(server_display(None).contains("未配置"));
        assert!(!server_display(None).contains("127.0.0.1"));
    }

    #[test]
    fn success_summary_carries_username_and_role() {
        let user = LoggedInUser {
            username: "dad".to_string(),
            role: "admin".to_string(),
        };
        assert_eq!(success_summary(&user), "已登录：dad（admin）");
    }

    #[test]
    fn header_session_text_converges_all_three_states() {
        let user = LoggedInUser {
            username: "dad".to_string(),
            role: "admin".to_string(),
        };
        assert_eq!(header_session_text(None, Some(&user)), "已登录：dad");
        assert_eq!(
            header_session_text(Some("http://nas:47850"), None),
            "http://nas:47850 · 未登录"
        );
        assert_eq!(header_session_text(None, None), "未配置服务端地址");
    }

    #[test]
    fn server_option_label_carries_source_and_version() {
        let server = candidate("http://nas:47850", Some("1.2.3"));
        assert_eq!(
            server_option_label(&server),
            "http://nas:47850（mDNS · 1.2.3）"
        );
        let unknown = candidate("http://nas:47850", None);
        assert!(server_option_label(&unknown).contains("未知"));
    }

    #[test]
    fn candidate_at_maps_row_to_candidate_minus_placeholder() {
        let servers = vec![
            candidate("http://a:47850", None),
            candidate("http://b:47850", None),
        ];
        assert!(candidate_at(&servers, 0).is_none());
        assert_eq!(
            candidate_at(&servers, 1).unwrap().base_url,
            "http://a:47850"
        );
        assert_eq!(
            candidate_at(&servers, 2).unwrap().base_url,
            "http://b:47850"
        );
        assert!(candidate_at(&servers, 3).is_none());
    }

    #[test]
    fn discovery_feedback_distinguishes_empty_from_count() {
        assert!(discovery_feedback(0).contains("未发现"));
        assert!(discovery_feedback(0).contains("手动"));
        assert_eq!(discovery_feedback(2), "发现 2 个服务端，请从下拉中选择");
    }

    #[test]
    fn manual_preview_normalizes_or_prompts_without_fallback() {
        assert_eq!(
            manual_preview("nas.lan"),
            "将连接并保存：http://nas.lan:47850"
        );
        assert!(manual_preview("   ").contains("请输入"));
        assert!(!manual_preview("   ").contains("127.0.0.1"));
    }

    // —— 家庭成员区（Q1）——

    fn member(name: &str, created: bool) -> FamilyMember {
        FamilyMember {
            name: name.to_string(),
            created,
        }
    }

    #[test]
    fn member_label_distinguishes_current_created_and_fresh() {
        let current = member("dad", true);
        assert_eq!(member_label(&current, "dad"), "dad · 当前");
        let created = member("kid", true);
        assert_eq!(member_label(&created, "dad"), "kid · 已创建");
        let fresh = member("grandpa", false);
        assert_eq!(member_label(&fresh, "dad"), "grandpa · 未创建");
    }

    #[test]
    fn switch_feedback_texts_are_explicit() {
        assert!(current_member_feedback("kid").contains("当前已在"));
        assert!(switch_started_feedback("mom").contains("重启"));
        assert!(switch_disabled_feedback().contains("未启用"));
        // 禁默认兜底：切换文案不得暗示有静默回落路径
        assert!(!switch_disabled_feedback().contains("dad"));
    }

    #[test]
    fn validate_registration_accepts_normalized_credentials() {
        assert_eq!(validate_registration("dad", "secret1"), None);
        // 归一化口径：trim+lowercase 后判（镜像服务端），非原始串直接拒
        assert_eq!(validate_registration("  Dad-01  ", "secret1"), None);
        assert_eq!(
            validate_registration("a", "secret1"),
            Some("用户名须为 2-64 位小写字母/数字/下划线/连字符".to_string())
        );
        assert_eq!(
            validate_registration("用", "secret1"),
            Some("用户名须为 2-64 位小写字母/数字/下划线/连字符".to_string())
        );
        assert_eq!(
            validate_registration(&"d".repeat(65), "secret1"),
            Some("用户名须为 2-64 位小写字母/数字/下划线/连字符".to_string())
        );
        assert_eq!(
            validate_registration("dad", "short"),
            Some("密码长度须为 6-128".to_string())
        );
        assert_eq!(
            validate_registration("dad", &"p".repeat(129)),
            Some("密码长度须为 6-128".to_string())
        );
    }

    #[test]
    fn register_feedback_texts_carry_dual_state_contract() {
        // 常驻提示须讲清双态：引导态匿名建管 / 其后需授权
        let hint = register_hint();
        assert!(!hint.is_empty());
        assert!(hint.contains("首次部署"));
        assert!(hint.contains("授权"));
        // 未启用反馈显式说明，禁静默无反馈
        assert!(register_disabled_feedback().contains("未启用"));
    }
}
