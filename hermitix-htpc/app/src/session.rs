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

use std::cell::RefCell;
use std::rc::Rc;
#[cfg(feature = "lobby")]
use std::sync::Arc;
#[cfg(feature = "lobby")]
use std::time::Duration;

#[cfg(feature = "lobby")]
use tokio::sync::Mutex;

use hermitix_core::config::ConfigStore;
#[cfg(feature = "lobby")]
use hermitix_ui::login::LoggedInUser;
use hermitix_ui::login::{LoginContext, LoginOutcome, LoginRequest};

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

/// 登录桥：持有 tokio runtime（multi_thread：`Handle::spawn` 的任务必须由
/// runtime worker 线程驱动——current_thread 下无 `block_on` 持锁时 spawned
/// 任务永不推进（B-2 冒烟实测：登录桥 20s 无结果即此因）；worker 自驱动，
/// 不占 GTK 主线程）+ 配置只读句柄 + lobby 渠道的会话槽。
pub struct LoginBridge {
    #[cfg(feature = "lobby")]
    runtime: tokio::runtime::Runtime,
    store: Rc<RefCell<ConfigStore>>,
    #[cfg(feature = "lobby")]
    session: SessionSlot,
}

impl LoginBridge {
    /// 构造：与 `ConfigStore` 共享同一 `Rc`（提交时读当前配置，设置页改址即时生效）。
    pub fn new(store: Rc<RefCell<ConfigStore>>) -> Self {
        #[cfg(feature = "lobby")]
        {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime 构造失败（io/time 驱动缺失？）");
            Self {
                runtime,
                store,
                session: Arc::new(Mutex::new(None)),
            }
        }
        #[cfg(not(feature = "lobby"))]
        Self { store }
    }

    /// 组装 UI 登录上下文（每次调用产新闭包；session_url 取构造时配置快照）。
    pub fn login_context(&self) -> LoginContext {
        LoginContext {
            server_url: self.store.borrow().config().server_url.clone(),
            on_submit: self.submit_fn(),
            on_logout: self.logout_fn(),
        }
    }

    /// 服务端地址快照（批次 C-1：媒体页上下文展示用；与 login_context 同口径）。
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

    /// 提交执行器（注入 ui/login.rs）：非 GTK 线程执行登录，结果回合 sender。
    #[cfg(feature = "lobby")]
    fn submit_fn(&self) -> Rc<dyn Fn(LoginRequest, async_channel::Sender<LoginOutcome>) + 'static> {
        let store = self.store.clone();
        let handle = self.runtime.handle().clone();
        let session = self.session.clone();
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
                handle.spawn(async move {
                    let outcome = login_via_server(&server_url, &request, &session).await;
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

    /// 登出执行器：本地释放会话（适配器连同令牌库一起 drop）。
    #[cfg(feature = "lobby")]
    fn logout_fn(&self) -> Rc<dyn Fn() + 'static> {
        let handle = self.runtime.handle().clone();
        let session = self.session.clone();
        Rc::new(move || {
            // 登出可重复触发：每次克隆一份入任务（Fn 不得消耗捕获值）。
            let released = session.clone();
            handle.spawn(async move {
                *released.lock().await = None;
            });
        })
    }

    /// 无 lobby 渠道回落：无会话可清（空操作；GTK 态复位由 ui/login.rs 自理）。
    #[cfg(not(feature = "lobby"))]
    fn logout_fn(&self) -> Rc<dyn Fn() + 'static> {
        Rc::new(|| {})
    }
}

/// 登录执行：构造适配器 → `/api/auth/login` → 成功入会话槽。
/// 401 归因为凭证错误（人读化）；其余错误透传 Display（保诊断信息）。
#[cfg(feature = "lobby")]
async fn login_via_server(
    server_url: &str,
    request: &LoginRequest,
    session: &SessionSlot,
) -> LoginOutcome {
    let attempt = tokio::time::timeout(LOGIN_TIMEOUT, login_attempt(server_url, request));
    match attempt.await {
        Ok(Ok((adapter, user))) => {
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

/// 设备名缺省=当前主机名（服务端 deviceName；反硬编码：不编造固定设备名，
/// 环境变量缺失时留空由服务端兜底）。
#[cfg(feature = "lobby")]
fn default_device_name() -> Option<String> {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|name| !name.trim().is_empty())
}
