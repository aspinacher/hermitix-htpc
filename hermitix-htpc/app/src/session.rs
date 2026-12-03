//! 登录会话桥（任务 B-2：用户登录页的 app 组装层）。
//!
//! 纪律（02 §5/R5）：app 零业务逻辑——网络执行收敛在本桥持有的 tokio runtime
//! 上；`hermitix-ui::login` 只做表单呈现、客户端校验与结果反馈，零网络直连。
//!
//! 渠道分流（app 是唯一 feature hub）：
//! - `lobby` 渠道（standard/full）：AuthAdapter → `/api/auth/login`，令牌经
//!   net TokenStore 托管（轮换式；跨进程 tokens.json 持久化随 hermitix-settings
//!   批次落地，本桥只做进程内会话）。
//! - 无 `lobby` 渠道（minimal 等）：提交直接失败反馈——禁渠道外假登录功能。
//!
//! 会话保持：登录成功的适配器（连同令牌库）入会话槽，供后续域请求取用；
//! 登出=本地释放（服务端无 logout 端点；设备吊销走
//! `/api/devices/{id}/revoke`，随账号管理批次接入）。「记住我」刻意不提供
//! （AuthAdapter::login 无 remember 参数，禁假功能）。
//!
//! 异步桥（05 §9.3 同款通道）：提交闭包在 tokio 任务里执行 login，结果经
//! `async_channel` 回合 GTK 主循环（`glib::spawn_future_local` 消费方在
//! ui/login.rs）——本模块与 UI 线程零共享可变状态（唯一例外：会话槽的
//! `Arc<Mutex>`，写入方为 tokio 任务、读取方为登出闭包，天然线程安全）。
//!
//! 注册（Q2-b）：`/api/auth/register` 与登录同一收口——成功同样下发
//! tokenPayload（`apply_auth` 落 TokenStore + 入会话槽 + 回填 user_id cell），
//! 用户零感知差异。服务端口径（00 §B.1）：users 空表=冷启动引导（匿名创建
//! 首用户=admin）；表非空必须持 `auth:user:manage` 的已认证 Principal 授权
//! （401=未携带/令牌无效、403=权限不足）。故非引导态下本入口提交必得 401/403，
//! 人读文案明示「注册需授权」——非缺陷，是授权收口本身。

use std::cell::RefCell;
use std::rc::Rc;
#[cfg(feature = "lobby")]
use std::sync::Arc;
use std::time::Duration;

#[cfg(feature = "lobby")]
use std::sync::Mutex as StdMutex;
#[cfg(feature = "lobby")]
use tokio::sync::Mutex;

use hermitix_core::config::ConfigStore;
use hermitix_core::profile::{family_members, Profile};
#[cfg(feature = "lobby")]
use hermitix_ui::login::LoggedInUser;
use hermitix_ui::login::{
    DiscoveryEvent, LoginContext, LoginOutcome, LoginRequest, RegisterRequest,
};

#[cfg(feature = "lobby")]
use hermitix_lobby::client::AuthAdapter;

/// 登录尝试的客户端侧总时限：net 自身口径为 connect 5s / total 40s（04 §2.4），
/// 登录 UX 不允许静默挂起——本常量同 `net::discovery::PROBE_TIMEOUT` 的基础设施
/// 定位（超时策略为客户端基础设施常量，非业务配置）。
#[cfg(feature = "lobby")]
const LOGIN_TIMEOUT: Duration = Duration::from_secs(12);

/// 会话槽：成功登录的适配器（连同令牌库）；None=未登录。
/// `Arc<Mutex>`：tokio 任务写入、GTK 线程登出闭包取空——跨线程唯一交接点。
#[cfg(feature = "lobby")]
pub type SessionSlot = Arc<Mutex<Option<Arc<AuthAdapter>>>>;

/// user_id 实时单元（RT-4 D-RT-14）：书签 gate 的属主口径来源。
///
/// 为什么不是 `Option<String>` 快照：ReaderPageContext 在壳层构造时定型，而
/// 登录发生在壳层构造之后——构造快照=永久 None，书签 gate 结构性失效。本 cell
/// 由登录成功写入、登出清空；GTK 侧 `try_lock` 快照（不阻塞主线程），tokio
/// 侧 `lock().unwrap()` 短临界区（禁持锁 await——UI crate 不引 tokio，锁型必须
/// 是 std，跨 crate 同一实例才能满足 `Send + Sync` 收窄约束）。值源=
/// `AuthAdapter::tokens().user()` 的 `UserInfo.user_id`（TokenStore::apply
/// 登录回填;空串按未记录处理）。
#[cfg(feature = "lobby")]
pub type UserIdCell = Arc<StdMutex<Option<String>>>;

/// 登录桥：持有 tokio runtime（multi_thread：`Handle::spawn` 的任务必须由
/// runtime worker 线程驱动——current_thread 下无 `block_on` 持锁时 spawned
/// 任务永不推进（B-2 冒烟实测：登录桥 20s 无结果即此因）；worker 自驱动，
/// 不占 GTK 主线程）+ 配置只读句柄 + lobby 渠道的会话槽。
pub struct LoginBridge {
    #[cfg(feature = "lobby")]
    runtime: tokio::runtime::Runtime,
    store: Rc<RefCell<ConfigStore>>,
    /// 启动期解析的 Profile 句柄（Q1：登录页家庭成员列表与成员切换的数据源）。
    /// 刻意持实例而非句柄重取：成员列表=启动期快照（目录扫描），切换后的刷新
    /// 由 relaunch 后的新实例承载——禁在进程内伪造活性快照。
    profile: Profile,
    #[cfg(feature = "lobby")]
    session: SessionSlot,
    #[cfg(feature = "lobby")]
    user_id: UserIdCell,
}

impl LoginBridge {
    /// 构造：与 `ConfigStore` 共享同一 `Rc`（提交时读当前配置，设置页改址即时生效）；
    /// 持 `Profile` 实例（Q1 成员列表的数据根与当前成员名来源）。
    pub fn new(store: Rc<RefCell<ConfigStore>>, profile: Profile) -> Self {
        #[cfg(feature = "lobby")]
        {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime 构造失败（io/time 驱动缺失？）");
            Self {
                runtime,
                store,
                profile,
                session: Arc::new(Mutex::new(None)),
                user_id: Arc::new(StdMutex::new(None)),
            }
        }
        #[cfg(not(feature = "lobby"))]
        Self { store, profile }
    }

    /// 组装 UI 登录上下文（每次调用产新闭包；session_url 取构造时配置快照）。
    /// Q1 三字段：家庭成员清单（编译期词汇 ∪ profiles/ 目录扫描）、当前成员名、
    /// 切换执行器（relaunch 先退后起）——后两者 `on_switch` 为 `Some` 生产接线。
    /// Q2-b 一字段：注册执行器（引导态创建管理员；非引导由服务端 401/403 拒绝）。
    pub fn login_context(&self) -> LoginContext {
        LoginContext {
            server_url: self.store.borrow().config().server_url.clone(),
            on_submit: self.submit_fn(),
            on_logout: self.logout_fn(),
            on_discover: Some(self.discover_fn()),
            on_select: Some(self.select_fn()),
            members: family_members(self.profile.data_root()),
            current_profile: self.profile.name().to_string(),
            on_switch: Some(Rc::new(crate::switch::relaunch_with_profile)),
            on_register: Some(self.register_fn()),
        }
    }

    /// 服务端地址快照（批次 C-1：媒体页上下文展示用；与 login_context 同口径）。
    /// 渠道门随消费者放宽：media+lobby（C-1 媒体桥）与 learn+lobby（RT-11 学习桥）
    /// 共用本快照口；无 lobby 渠道两桥均不进，快照口随之不进。
    #[cfg(feature = "lobby")]
    pub fn server_url_snapshot(&self) -> Option<String> {
        self.store.borrow().config().server_url.clone()
    }

    /// runtime 句柄（批次 C-1：媒体桥复用登录桥的 worker 池——spawned 任务
    /// 由 runtime worker 驱动，不占 GTK 主线程；句柄克隆零成本）。
    #[cfg(feature = "lobby")]
    pub fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.runtime.handle().clone()
    }

    /// 会话句柄（批次 C-1 D-C-01：媒体桥与登录会话**共享令牌库**——
    /// app 媒体桥克隆本槽，每请求取 `AuthAdapter::tokens()` 供
    /// `MediaClient::connect_with_tokens`；net 401 单飞刷新对两个 ApiClient
    /// 同源生效。GTK 线程只做 try_lock 快照，不阻塞）。
    #[cfg(feature = "lobby")]
    pub fn session_handle(&self) -> SessionSlot {
        Arc::clone(&self.session)
    }

    /// user_id 实时单元句柄（RT-4 D-RT-14：ReaderPageContext.user_id 共享，
    /// 登录成功写/登出清；书签两态 gate 与 reader 桥执行器共用本实例）。
    /// 渠道门与 reader 桥同（book+lobby）——标准渠道无 book，槽位不进无书渠道。
    #[cfg(all(feature = "book", feature = "lobby"))]
    pub fn user_id_handle(&self) -> UserIdCell {
        Arc::clone(&self.user_id)
    }

    /// 提交执行器（注入 ui/login.rs）：非 GTK 线程执行登录，结果回合 sender。
    #[cfg(feature = "lobby")]
    fn submit_fn(&self) -> Rc<dyn Fn(LoginRequest, async_channel::Sender<LoginOutcome>) + 'static> {
        let store = self.store.clone();
        let handle = self.runtime.handle().clone();
        let session = self.session.clone();
        let user_id = self.user_id.clone();
        Rc::new(
            move |request: LoginRequest, sender: async_channel::Sender<LoginOutcome>| {
                // 服务端地址取当前配置快照（设置页改址即时生效）；None=未配置，
                // 直接失败反馈（禁默认地址兜底，反硬编码纪律）。
                let Some(server_url) = store.borrow().config().server_url.clone() else {
                    let _ = sender.send_blocking(LoginOutcome::Failure(
                        "未配置服务端地址（请先在设置页配置）".to_string(),
                    ));
                    return;
                };
                let session = session.clone();
                let user_id = user_id.clone();
                handle.spawn(async move {
                    let outcome = login_via_server(&server_url, &request, &session, &user_id).await;
                    // 收件方（登录窗）已销毁时静默丢弃：GTK 态由壳层自理。
                    let _ = sender.send(outcome).await;
                });
            },
        )
    }

    /// 无 lobby 渠道回落：显式失败（禁渠道外假功能）。
    #[cfg(not(feature = "lobby"))]
    fn submit_fn(&self) -> Rc<dyn Fn(LoginRequest, async_channel::Sender<LoginOutcome>) + 'static> {
        Rc::new(
            move |_request: LoginRequest, sender: async_channel::Sender<LoginOutcome>| {
                let _ = sender.send_blocking(LoginOutcome::Failure(
                    "登录功能未随当前渠道启用".to_string(),
                ));
            },
        )
    }

    /// 登出执行器：本地释放会话（适配器连同令牌库一起 drop）+ 清 user_id cell
    /// （书签 gate 随之回到未登录两态；cell 与 SessionSlot 同生命周期）。
    #[cfg(feature = "lobby")]
    fn logout_fn(&self) -> Rc<dyn Fn() + 'static> {
        let handle = self.runtime.handle().clone();
        let session = self.session.clone();
        let user_id = self.user_id.clone();
        Rc::new(move || {
            // 登出可重复触发：每次克隆一份入任务（Fn 不得消耗捕获值）。
            let released = session.clone();
            let cleared = user_id.clone();
            handle.spawn(async move {
                *released.lock().await = None;
                *cleared.lock().unwrap() = None;
            });
        })
    }

    /// 无 lobby 渠道回落：无会话可清（空操作；GTK 态复位由 ui/login.rs 自理）。
    #[cfg(not(feature = "lobby"))]
    fn logout_fn(&self) -> Rc<dyn Fn() + 'static> {
        Rc::new(|| {})
    }

    /// 注册执行器（Q2-b：引导态创建管理员账号）。与 submit 同纪律：非 GTK 线程
    /// 执行（tokio 任务），结果回合 sender；成功即入会话槽 + 回填 user_id cell
    ///（与登录同一收口——服务端 register 成功也下发 tokenPayload）。非引导态
    /// 由服务端拒绝（401/403=需管理员授权，人读文案透传，非缺陷）。
    #[cfg(feature = "lobby")]
    fn register_fn(
        &self,
    ) -> Rc<dyn Fn(RegisterRequest, async_channel::Sender<LoginOutcome>) + 'static> {
        let store = self.store.clone();
        let handle = self.runtime.handle().clone();
        let session = self.session.clone();
        let user_id = self.user_id.clone();
        Rc::new(
            move |request: RegisterRequest, sender: async_channel::Sender<LoginOutcome>| {
                let Some(server_url) = store.borrow().config().server_url.clone() else {
                    let _ = sender.send_blocking(LoginOutcome::Failure(
                        "未配置服务端地址（请先在设置页或上方发现区配置）".to_string(),
                    ));
                    return;
                };
                let session = session.clone();
                let user_id = user_id.clone();
                handle.spawn(async move {
                    let outcome =
                        register_via_server(&server_url, &request, &session, &user_id).await;
                    let _ = sender.send(outcome).await;
                });
            },
        )
    }

    /// 无 lobby 渠道回落：显式失败（禁渠道外假功能）。
    #[cfg(not(feature = "lobby"))]
    fn register_fn(
        &self,
    ) -> Rc<dyn Fn(RegisterRequest, async_channel::Sender<LoginOutcome>) + 'static> {
        Rc::new(
            move |_request: RegisterRequest, sender: async_channel::Sender<LoginOutcome>| {
                let _ = sender.send_blocking(LoginOutcome::Failure(
                    "注册功能未随当前渠道启用".to_string(),
                ));
            },
        )
    }

    /// 服务端发现执行器（B-3 登录页服务端发现区）：mDNS 浏览为阻塞型调用，
    /// 由 std::thread 承载（零 tokio runtime 依赖——发现不碰网络 IO 之外的
    /// 异步面），结果经 channel 回合主循环；线程 panic 兜底为 Failed 事件
    /// （禁收件方永久挂起）。
    ///
    /// 浏览窗口：冒烟模式（`HERMITIX_UI_SMOKE`）收敛为 400ms 有界浏览
    /// （CI/本机无广播场景下 3s 全窗等待会拖垮冒烟节奏）；生产走
    /// `net::discovery::MDNS_BROWSE_TIMEOUT`（3s 广播收集窗口）。
    fn discover_fn(&self) -> Rc<dyn Fn(async_channel::Sender<DiscoveryEvent>) + 'static> {
        Rc::new(move |sender: async_channel::Sender<DiscoveryEvent>| {
            let timeout = mdns_browse_timeout();
            std::thread::spawn(move || {
                let event = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    hermitix_net::discovery::browse_mdns(timeout)
                })) {
                    Ok(candidates) => DiscoveryEvent::Ready(candidates),
                    Err(_) => {
                        DiscoveryEvent::Failed("发现过程异常中断（mDNS 守护不可用）".to_string())
                    }
                };
                let _ = sender.send_blocking(event);
            });
        })
    }

    /// 服务端选定执行器（B-3）：归一化（`net::discovery::normalize_base_url`，
    /// 补 scheme/端口口径与设置页同源）后落盘 `ConfigStore::save_server_url`——
    /// 与设置页入口同一存储键，禁双存储漂移；归一化失败显式报错（禁默认地址
    /// 兜底，反硬编码纪律）。
    fn select_fn(&self) -> Rc<dyn Fn(String) -> Result<(), String> + 'static> {
        let store = self.store.clone();
        Rc::new(move |raw: String| {
            let Some(base_url) = hermitix_net::discovery::normalize_base_url(&raw) else {
                return Err("地址无法解析（需形如 host[:port] 或 http://…）".to_string());
            };
            store
                .borrow_mut()
                .save_server_url(Some(base_url))
                .map_err(|error| error.to_string())
        })
    }
}

/// mDNS 浏览窗口（B-3 冒烟/生产分流）：冒烟 400ms 有界收敛；生产走
/// `net::discovery::MDNS_BROWSE_TIMEOUT` 基础设施常量（禁在代码里另写死
/// 生产窗口值——单一事实源在 net 侧）。
fn mdns_browse_timeout() -> Duration {
    match std::env::var_os("HERMITIX_UI_SMOKE") {
        Some(_) => Duration::from_millis(400),
        None => hermitix_net::discovery::MDNS_BROWSE_TIMEOUT,
    }
}

/// 登录执行：构造适配器 → `/api/auth/login` → 成功入会话槽 + 回填 user_id cell。
/// 401 归因为凭证错误（人读化）；其余错误透传 Display（保诊断信息）。
#[cfg(feature = "lobby")]
async fn login_via_server(
    server_url: &str,
    request: &LoginRequest,
    session: &SessionSlot,
    user_id: &UserIdCell,
) -> LoginOutcome {
    let attempt = tokio::time::timeout(LOGIN_TIMEOUT, login_attempt(server_url, request));
    match attempt.await {
        Ok(Ok((adapter, user))) => {
            // 先入会话槽（令牌库就位），再从 TokenStore.user 取 user_id 回填 cell
            // ——书签 gate/reader 桥的属主口径单一来源（服务端登录响应 userId）。
            let recorded = adapter
                .tokens()
                .user()
                .await
                .map(|info| info.user_id)
                .filter(|id| !id.is_empty());
            *user_id.lock().unwrap() = recorded;
            *session.lock().await = Some(adapter);
            LoginOutcome::Success(user)
        }
        Ok(Err(message)) => LoginOutcome::Failure(message),
        Err(_) => LoginOutcome::Failure("服务端无响应（登录超时）".to_string()),
    }
}

/// 单次登录尝试（不带超时/入槽，便于 timeout 统一收口）。
#[cfg(feature = "lobby")]
async fn login_attempt(
    server_url: &str,
    request: &LoginRequest,
) -> Result<(Arc<AuthAdapter>, LoggedInUser), String> {
    let adapter = AuthAdapter::new(server_url)
        .await
        .map_err(|error| format!("服务端连接失败：{error}"))?;
    let device_name = request.device_name.clone().or_else(default_device_name);
    let wire = adapter
        .login(&request.username, &request.password, device_name.as_deref())
        .await
        .map_err(|error| match error {
            hermitix_lobby::core::HermitError::Unauthorized => "用户名或密码错误".to_string(),
            other => other.to_string(),
        })?;
    let user = LoggedInUser {
        username: wire.user.username,
        role: wire.user.role,
    };
    Ok((Arc::new(adapter), user))
}

/// 注册执行（Q2-b）：与 `login_via_server` 同一收口范式——成功入会话槽 +
/// 回填 user_id cell（register 响应同样下发 tokenPayload，`apply_auth` 已落
/// TokenStore，无需二次登录）。401=非引导态注册需管理员授权（人读化映射，
/// 与登录 401=凭证错误区隔——注册端点无凭证概念）；403/409/429 等透传
/// Display（保服务端诊断信息）。
#[cfg(feature = "lobby")]
async fn register_via_server(
    server_url: &str,
    request: &RegisterRequest,
    session: &SessionSlot,
    user_id: &UserIdCell,
) -> LoginOutcome {
    let attempt = tokio::time::timeout(LOGIN_TIMEOUT, register_attempt(server_url, request));
    match attempt.await {
        Ok(Ok((adapter, user))) => {
            // 先入会话槽（令牌库就位），再从 TokenStore.user 取 user_id 回填
            // cell——与登录同一收口，书签 gate/reader 桥属主口径一致。
            let recorded = adapter
                .tokens()
                .user()
                .await
                .map(|info| info.user_id)
                .filter(|id| !id.is_empty());
            *user_id.lock().unwrap() = recorded;
            *session.lock().await = Some(adapter);
            LoginOutcome::Success(user)
        }
        Ok(Err(message)) => LoginOutcome::Failure(message),
        Err(_) => LoginOutcome::Failure("服务端无响应（注册超时）".to_string()),
    }
}

/// 单次注册尝试（不带超时/入槽，便于 timeout 统一收口）。Email 缺省透传
/// `None`（服务端 `email?` 可空）；deviceName 取当前主机名（与登录同源）。
#[cfg(feature = "lobby")]
async fn register_attempt(
    server_url: &str,
    request: &RegisterRequest,
) -> Result<(Arc<AuthAdapter>, LoggedInUser), String> {
    let adapter = AuthAdapter::new(server_url)
        .await
        .map_err(|error| format!("服务端连接失败：{error}"))?;
    let device_name = default_device_name();
    let wire = adapter
        .register(
            &request.username,
            &request.password,
            request.email.as_deref(),
            device_name.as_deref(),
        )
        .await
        .map_err(|error| match error {
            hermitix_lobby::core::HermitError::Unauthorized => {
                "注册需授权（仅首次部署可创建管理员；其后需管理员授权）".to_string()
            }
            other => other.to_string(),
        })?;
    let user = LoggedInUser {
        username: wire.user.username,
        role: wire.user.role,
    };
    Ok((Arc::new(adapter), user))
}

/// 设备名缺省=当前主机名（服务端 deviceName；反硬编码：不编造固定设备名，
/// 环境变量缺失时留空由服务端兜底）。
#[cfg(feature = "lobby")]
fn default_device_name() -> Option<String> {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|name| !name.trim().is_empty())
}
