//! 设置页三区上下文构造（批次 B-1/B-2 / Q9-b / 2026-12-04 存储区）。
//!
//! 纪律（02 §5 / R5）：app 是薄外壳，main.rs ≤300 行门禁值守——设置类
//! helper 与 media/reader/learn 桥同范式下沉本模块；app 不写业务逻辑，
//! 这里只做「配置存储 + UI 上下文」的组装接线。

type StoreRef = std::rc::Rc<std::cell::RefCell<hermitix_core::config::ConfigStore>>;

/// 窗口初始尺寸（㊿+18轮 · 清单⑭「窗口 bounds 持久化」恢复侧）：
///
/// 口径：从 `[shell] width/height` 读出（core 已做区间归一化）→ 注入 UI 壳层设默认尺寸；
/// None=未记录 → 壳层用默认 1280×800。**UI 零持有配置存储**（取值在本模块，取值只读）。
pub fn window_size(store: &StoreRef) -> Option<(i32, i32)> {
    store
        .borrow()
        .config()
        .window_size
        .map(|size| (size.width, size.height))
}

/// 窗口尺寸保存回调（㊿+20轮 · 清单⑭「窗口 bounds 持久化」写回侧）：
///
/// 口径：壳层在窗口关闭时以**当前实际尺寸**调用 → 本处写 `[shell] width/height`；
/// 尺寸非法/越界由 core `WindowSize::normalized` 拒绝（禁越界尺寸落盘）。
pub fn save_window_size_callback(
    store: &StoreRef,
) -> impl Fn(i32, i32) -> Result<(), String> + 'static {
    let store = store.clone();
    move |width, height| {
        store
            .borrow_mut()
            .save_window_size(Some(hermitix_core::config::prefs::WindowSize {
                width,
                height,
            }))
            .map_err(|error| error.to_string())
    }
}

/// 服务端设置区上下文（任务 B-1/B-2）：手动地址 + 局域网候选 + 保存/探测执行器。
pub fn server_context(
    server_url: Option<String>,
    store: &StoreRef,
) -> hermitix_ui::server_settings::ServerSettingsContext {
    hermitix_ui::server_settings::ServerSettingsContext {
        server_url,
        candidates: hermitix_net::discovery::server_from_env()
            .into_iter()
            .collect(),
        on_save: {
            let store = store.clone();
            std::rc::Rc::new(move |server_url: Option<String>| {
                store
                    .borrow_mut()
                    .save_server_url(server_url)
                    .map_err(|e| e.to_string())
            })
        },
        on_probe: std::rc::Rc::new(|base_url: &str| {
            hermitix_net::discovery::probe_base_url(
                base_url,
                hermitix_net::discovery::PROBE_TIMEOUT,
            )
        }),
    }
}

/// 家长控制区块上下文（批次 Q9-b：读 parental_policy / 写 save_parental_prefs）。
/// PIN 冒烟 seam 仅注入校验恒过；生产恒显式失败（B-17）。
pub fn parental_context(store: &StoreRef) -> hermitix_ui::parental::ParentalSettingsContext {
    let smoke_pin_unlock = std::env::var_os("HERMITIX_UI_SMOKE_PIN").is_some();
    hermitix_ui::parental::ParentalSettingsContext {
        policy: store.borrow().config().parental_policy(),
        explicit: store.borrow().config().parental.is_some(),
        on_save: {
            let store = store.clone();
            std::rc::Rc::new(move |prefs: hermitix_core::config::ParentalPrefs| {
                store
                    .borrow_mut()
                    .save_parental_prefs(prefs)
                    .map_err(|e| e.to_string())
            })
        },
        on_verify_pin: std::rc::Rc::new(move |_pin: &str| {
            if smoke_pin_unlock {
                return Ok(());
            }
            Err(
                "PIN 校验通道未接线：家长控制 PIN 随账号管理批次接入（B-17 服务端 argon2id）"
                    .to_string(),
            )
        }),
    }
}

/// 存储与媒体源区探测上下文（2026-12-04 真机反馈）：GET /health 快照（公开
/// 端点）；渠道门同 runtime_handle（lobby），None=显式未启用（禁假连接）。
#[cfg(feature = "lobby")]
pub fn storage_context(
    store: &StoreRef,
    login_bridge: &crate::session::LoginBridge,
) -> hermitix_ui::storage_status::StorageStatusContext {
    hermitix_ui::storage_status::StorageStatusContext {
        on_probe: {
            let store = store.clone();
            let runtime = login_bridge.runtime_handle();
            Some(std::rc::Rc::new(move || {
                let Some(base_url) = store.borrow().config().server_url.clone() else {
                    return Err("未配置服务端地址（请先在设置页配置）".to_string());
                };
                runtime.block_on(hermitix_net::platform_health::probe(&base_url))
            }))
        },
    }
}

#[cfg(not(feature = "lobby"))]
pub fn storage_context(
    _store: &StoreRef,
    _login_bridge: &crate::session::LoginBridge,
) -> hermitix_ui::storage_status::StorageStatusContext {
    hermitix_ui::storage_status::StorageStatusContext { on_probe: None }
}

/// ㊴轮（Q-P50a）：「关于」区上下文（**app 版本 + 渠道**）。
///
/// 口径：
/// - **版本**取 **app 包**版本（`CARGO_PKG_VERSION` of hermitix-app）——此前 UI 侧用
///   `env!("CARGO_PKG_VERSION")` 显示的是 **hermitix-ui** 版本，**口径不一致** → 本轮修正；
/// - **渠道**由 app 的 feature 组合判定（`cfg` 传入各域是否编译进来；**禁运行期反射**：
///   反射会与 feature 门不一致）；判据落 core `channel_label`（唯一真相）。
pub fn about_context() -> hermitix_ui::about::AboutContext {
    hermitix_ui::about::AboutContext {
        version: env!("CARGO_PKG_VERSION").to_string(),
        // ㊿+1轮（Q-P50b）：更新源（编译期 FEED；未注入 → None → 明确不可用）。
        update_feed: hermitix_core::updater::feed_url().map(str::to_string),
        channel: hermitix_core::channel::channel_label(
            cfg!(feature = "media"),
            cfg!(feature = "vision"),
            cfg!(feature = "music"),
            cfg!(feature = "book"),
            cfg!(feature = "office"),
            cfg!(feature = "learn"),
            cfg!(feature = "lobby"),
        )
        .to_string(),
    }
}

/// ㊺轮（Q-P50d）：诊断报告区上下文（**导出执行器** + 采集事实）。
///
/// 口径：
/// - 字段依 05 §6.8：**可得**（版本/渠道/Profile 名/服务端地址/能力集摘要）→ 采集；
///   **暂不可得**（DB 完整性/同步游标/错误码直方图/栈顶三帧）→ core 判据显式标注「未采集」（禁编造）；
/// - 导出落 `{profile_dir}/logs/hermitix-diagnostic-{epoch}.txt`（**纯文本**：ZIP 需新增 zip 依赖 →
///   规则 3 三重门待批，登记待补）；内容**已过脱敏过滤器**（路径/token/URL query/手机号抹除）；
/// - **客户端不代开**文件（打开 = 桌面集成，见 Q-P30b 待裁决）。
pub fn diagnostic_context(
    profile: &hermitix_core::profile::Profile,
    server_url: Option<String>,
) -> hermitix_ui::diagnostic::DiagnosticContext {
    let capabilities = [
        ("media", cfg!(feature = "media")),
        ("vision", cfg!(feature = "vision")),
        ("music", cfg!(feature = "music")),
        ("book", cfg!(feature = "book")),
        ("office", cfg!(feature = "office")),
        ("learn", cfg!(feature = "learn")),
        ("lobby", cfg!(feature = "lobby")),
    ]
    .into_iter()
    .filter(|(_, enabled)| *enabled)
    .map(|(name, _)| name.to_string())
    .collect();
    let facts = hermitix_core::diagnostic::DiagnosticFacts {
        version: Some(env!("CARGO_PKG_VERSION").to_string()),
        channel: Some(
            hermitix_core::channel::channel_label(
                cfg!(feature = "media"),
                cfg!(feature = "vision"),
                cfg!(feature = "music"),
                cfg!(feature = "book"),
                cfg!(feature = "office"),
                cfg!(feature = "learn"),
                cfg!(feature = "lobby"),
            )
            .to_string(),
        ),
        profile_name: Some(profile.name().to_string()),
        server_url,
        capabilities,
    };
    let handler: std::rc::Rc<hermitix_ui::diagnostic::DiagnosticExportFn> = std::rc::Rc::new(
        crate::log_export::diagnostic_export_callback(&profile.dir(), facts),
    );
    hermitix_ui::diagnostic::DiagnosticContext {
        on_export: Some(handler),
    }
}

/// 意见反馈区块上下文（Q-P51 / 卷F4:80「关于·诊断」区 → 04 §4.1 `POST /api/feedback`）。
///
/// 受理语义（**不承诺送达**）：服务端**仅 tracing 不落库** → 回调 Ok 只表示**已受理发送请求**；
/// 本地前置失败（未配置服务端地址 / 未登录 / 渠道未启用）→ 回 Err → 状态行**明确回显**。
/// 实际发送在 tokio worker 上完成（**不冻结 GTK 主线程**：net HTTP total timeout 最长 40s）。
#[cfg(all(feature = "media", feature = "lobby"))]
pub fn feedback_context(
    store: &StoreRef,
    login_bridge: &crate::session::LoginBridge,
) -> hermitix_ui::feedback_settings::FeedbackSettingsContext {
    hermitix_ui::feedback_settings::FeedbackSettingsContext {
        on_submit: {
            let store = store.clone();
            let runtime = login_bridge.runtime_handle();
            let session = login_bridge.session_handle();
            std::rc::Rc::new(move |message: &str| {
                let Some(base_url) = store.borrow().config().server_url.clone() else {
                    return Err("未配置服务端地址（请先在设置页配置）".to_string());
                };
                // 登录态同步快照（tokio Mutex 的 try_lock 非阻塞；`AuthAdapter` 在槽内=已登录）。
                // 注：`LoginBridge::user_id_handle` 是 `book+lobby` 双门，standard 渠道无 book → 不用它。
                let logged_in = session
                    .try_lock()
                    .map(|guard| guard.is_some())
                    .unwrap_or(false);
                if !logged_in {
                    return Err("未登录（请先登录后提交反馈）".to_string());
                }
                let message = message.to_string();
                let session = session.clone();
                runtime.spawn(async move {
                    let tokens = {
                        let guard = session.lock().await;
                        guard.as_ref().map(|adapter| adapter.tokens())
                    };
                    let Some(tokens) = tokens else {
                        eprintln!("[feedback] 提交失败：未登录（会话已失效）");
                        return;
                    };
                    let client = match hermitix_media::client::MediaClient::connect_with_tokens(
                        &base_url, tokens,
                    )
                    .await
                    {
                        Ok(client) => client,
                        Err(error) => {
                            eprintln!("[feedback] 客户端连接失败：{}", error.user_message());
                            return;
                        }
                    };
                    if let Err(error) =
                        hermitix_media::feedback::post_feedback(&client, None, &message).await
                    {
                        eprintln!("[feedback] 提交失败：{}", error.user_message());
                    }
                });
                Ok(())
            })
        },
    }
}

/// 渠道未启用（minimal 无 lobby / 无 media）→ **诚实回退**：不假能力（显式提示未启用）。
#[cfg(not(all(feature = "media", feature = "lobby")))]
pub fn feedback_context(
    _store: &StoreRef,
    _login_bridge: &crate::session::LoginBridge,
) -> hermitix_ui::feedback_settings::FeedbackSettingsContext {
    hermitix_ui::feedback_settings::FeedbackSettingsContext {
        on_submit: std::rc::Rc::new(|_message: &str| {
            Err("当前渠道未启用反馈（需媒体 + 登录渠道）".to_string())
        }),
    }
}
