//! hermitix-net：全域网络栈（M1：ApiClient 执行器 + DomainLimiter + TokenStore）。
//!
//! 职责（02 §2.3/§5、04 §6）：**全域唯一下载实现**（net::download，禁第二套引擎）、
//! mDNS 发现（`_hermitix._tcp.local._`，B-11 端口 47850）、WS `/ws/sync`
//! （tokio-tungstenite）、能力协商、双信封解析与 401 单飞刷新。
//!
//! 禁止项（xtask conflicts + review 三拦）：
//! - 禁 GTK/业务逻辑（Shared 五层纪律，R6）；
//! - 域 crate 禁 import reqwest/tungstenite/mdns-sd——一律经本 crate 门面（B1）；
//! - 禁 async-std（B3，WS 库=tokio-tungstenite）。

pub const CRATE_NAME: &str = "hermitix-net";

pub mod capability;
pub mod client;
pub mod discovery;
pub mod download;
pub mod error;
pub mod limiter;
pub mod platform_health;
pub mod token_store;
pub mod ws;

// M1 后续模块（按里程碑分批落地，接口先冻结）：
//   download.rs（全域唯一下载引擎）、discovery.rs（mDNS+TCP 兜底）、
//   ws.rs（/ws/sync）、capability.rs（能力协商）。

pub use client::{
    envelope_for_path, ApiClient, AuthMode, Envelope, RawBody, RawProgress, RequestOpts,
};
pub use error::NetError;
pub use limiter::{DomainLimiter, Queue};
pub use platform_health::{
    probe as probe_platform_health, PlatformCheck, PlatformHealth, PlatformPluginState,
};
pub use token_store::{TokenSnapshot, TokenStore, UserInfo};
