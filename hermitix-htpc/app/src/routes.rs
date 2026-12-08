//! 壳层路由落盘回调（⑩轮 · 05 §1.2 指定的 app 侧路由模块位置）。
//!
//! 职责：**壳层导航 → 配置落盘**的两个事实（05 §1.3「页栈只持久化 `last_route`」）：
//! - `save_domain_callback`：`[shell] last_active_domain`（在哪个域）；
//! - `save_route_callback`：`[shell] last_route`（在该域哪页）。
//!
//! 纪律：
//! - 两者**并存**、互不影响（两粒度=两事实，合并丢信息且破坏既有契约）；
//! - 冒烟注入失败开关（`HERMITIX_UI_SMOKE_FAIL_DOMAIN`）**共用**（域/路由落盘同一条故障注入通道，
//!   禁造第二个开关造两套失败口径）；
//! - UI **零持有**配置存储——本模块是 app 组装层的唯一落盘口。

use std::cell::RefCell;
use std::rc::Rc;

use hermitix_core::config::ConfigStore;

/// 冒烟注入：配置不可写（域/路由落盘共用同一开关）。
pub fn inject_save_failure() -> bool {
    std::env::var_os("HERMITIX_UI_SMOKE_FAIL_DOMAIN").is_some()
}

/// 域切换落盘回调（`[shell] last_active_domain`）。
pub fn save_domain_callback(
    store: Rc<RefCell<ConfigStore>>,
) -> impl Fn(&str) -> Result<(), String> + 'static {
    move |domain| {
        if inject_save_failure() {
            return Err("冒烟注入：配置不可写".to_string());
        }
        store
            .borrow_mut()
            .save_last_active_domain(domain)
            .map_err(|error| error.to_string())
    }
}

/// 域内路由落盘回调（`[shell] last_route`；⑩轮）。
pub fn save_route_callback(
    store: Rc<RefCell<ConfigStore>>,
) -> impl Fn(&str) -> Result<(), String> + 'static {
    move |route| {
        if inject_save_failure() {
            return Err("冒烟注入：配置不可写".to_string());
        }
        store
            .borrow_mut()
            .save_last_route(route)
            .map_err(|error| error.to_string())
    }
}
