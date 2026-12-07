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

#[allow(unused_imports)]
use std::cell::RefCell;
#[allow(unused_imports)]
use std::rc::Rc;

#[allow(unused_imports)]
use async_channel::Sender;
#[allow(unused_imports)]
use gtk4::gio::prelude::ListModelExt;
#[allow(unused_imports)]
use gtk4::prelude::*;

#[allow(unused_imports)]
use crate::pages::{page_header, section};
#[allow(unused_imports)]
use hermitix_core::profile::FamilyMember;
#[allow(unused_imports)]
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
