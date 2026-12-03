//! 设置页三区上下文构造（批次 B-1/B-2 / Q9-b / 2026-12-04 存储区）。
//!
//! 纪律（02 §5 / R5）：app 是薄外壳，main.rs ≤300 行门禁值守——设置类
//! helper 与 media/reader/learn 桥同范式下沉本模块；app 不写业务逻辑，
//! 这里只做「配置存储 + UI 上下文」的组装接线。

type StoreRef = std::rc::Rc<std::cell::RefCell<hermitix_core::config::ConfigStore>>;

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
