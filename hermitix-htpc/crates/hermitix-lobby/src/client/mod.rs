//! client：服务端 HTTP 客户端适配层（E2/E3 使用）。
//!
//! 旧 hermit-client 的 reqwest blocking 实现已按 B1 纪律拍平为 hermitix-net 收敛：
//! 一切请求经 `hermitix_net::ApiClient`（双信封解析 / 401 单飞刷新 / 四队列限流），
//! 本模块只保留 wire 类型与域方法签名形状（旧 sync/admin/emu_templates 调用点 1:1）。
//! 公开方法全部 async（net 执行器为 tokio 异步栈）。
//!
//! wire 类型与 Java 端 camelCase 对齐（Host 信封 data 体内）。

pub mod admin;
pub mod discovery;
pub mod emu_templates;

use std::sync::Arc;

use serde::Deserialize;

use crate::core::{HermitError, HermitResult};
use hermitix_net::{
    discovery as net_discovery, ApiClient, AuthMode, DomainLimiter, NetError, Queue, RequestOpts,
    TokenStore,
};

/// 调用方显式 token 入库时的保守有效期（秒）：外部 token 无过期信息，按 access
/// 常规 TTL 30min 记（TokenStore::needs_refresh 语义见 net::token_store）。
const SEATED_TOKEN_TTL: i64 = 1800;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserWire {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub role: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenPairWire {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in_secs: u64,
    pub device_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthWire {
    pub user: UserWire,
    pub token_pair: TokenPairWire,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceWire {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub revoked: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicesWire {
    pub devices: Vec<DeviceWire>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionWire {
    pub service: String,
    pub version: String,
}

/// net 错误 → core 错误（04 §2.2 分类 → HermitError 既有变体；上层只 match HermitError）。
/// 401/403/409/429/超时/网络/NotFound 按派工单口径归一，其余逐变体落位。
pub fn net_to_hermit(e: NetError) -> HermitError {
    match e {
        NetError::Unauthorized | NetError::RefreshFailed => HermitError::Unauthorized,
        NetError::Forbidden => HermitError::Forbidden,
        NetError::NotFound => HermitError::NotFound(String::from("not found")),
        NetError::Conflict => HermitError::Conflict(String::from("conflict")),
        NetError::Gone => HermitError::Conflict(String::from("gone")),
        NetError::RateLimited { retry_after } => HermitError::RateLimited {
            retry_after_secs: retry_after,
        },
        NetError::Validation(m) => HermitError::Validation(m),
        NetError::UnknownEntity => HermitError::Validation(e.to_string()),
        NetError::Internal(m) => HermitError::Internal(m),
        // 超时 / 连接失败 / 解码失败 / 队列忙 / 取消 / 外部依赖
        other => HermitError::External {
            service: String::from("server"),
            message: other.to_string(),
        },
    }
}

/// 信封 data 体反序列化失败 → core 错误（旧 map_err 口径：External{service:"server"}）。
fn decode_err(e: serde_json::Error) -> HermitError {
    HermitError::External {
        service: String::from("server"),
        message: e.to_string(),
    }
}

/// 请求选项快捷构造：HTTP 方法经 `FromStr` 推断（B1：域不直依赖 reqwest/http crate，
/// 不引入 Method 具名导入；`"GET"` 等字面量必然可解析）。
fn opts(verb: &str, path: &str, queue: Queue) -> RequestOpts {
    RequestOpts::new(verb.parse().expect("HTTP 方法字面量"), path, queue)
}

/// 服务端 HTTP 客户端（net 收敛态）：内部持 `ApiClient`（+TokenStore+DomainLimiter），
/// 信封解析 / 401 单飞刷新 / 限流全部由 net 执行器负责。
pub struct AuthAdapter {
    api: ApiClient,
    tokens: Arc<TokenStore>,
    /// 规范化后的 base_url（capability 探测用，见 `health`）。
    base: String,
}

impl AuthAdapter {
    /// 构造：地址经 `net::discovery::normalize_base_url` 补 scheme/47850 端口（B-11）。
    pub async fn new(base_url: &str) -> Result<Self, NetError> {
        let normalized =
            net_discovery::normalize_base_url(base_url).ok_or(NetError::Unreachable)?;
        // Url 构造同样经 FromStr 推断（B1：不直依赖 url crate；normalize 已保证可解析）。
        let url = normalized.parse().map_err(|_| NetError::Unreachable)?;
        let tokens = Arc::new(TokenStore::new());
        let api = ApiClient::new(url, Arc::clone(&tokens), Arc::new(DomainLimiter::new()));
        Ok(AuthAdapter {
            api,
            tokens,
            base: normalized,
        })
    }

    /// 调用方显式 token 入令牌库：Bearer 模式由 net 从库取（旧签名 token 参数形状不变）。
    async fn seat_token(&self, token: &str) {
        self.tokens
            .apply(token.to_string(), None, SEATED_TOKEN_TTL, None)
            .await;
    }

    /// 登录/注册成功回填令牌库（轮换式；供后续 Bearer 请求与 401 单飞共用快照）。
    async fn apply_auth(&self, wire: &AuthWire) {
        let user = hermitix_net::UserInfo {
            user_id: wire.user.id.clone(),
            username: wire.user.username.clone(),
            email: wire.user.email.clone(),
            status: None,
            roles: vec![wire.user.role.clone()],
        };
        self.tokens
            .apply(
                wire.token_pair.access_token.clone(),
                Some(wire.token_pair.refresh_token.clone()),
                i64::try_from(wire.token_pair.expires_in_secs).unwrap_or(SEATED_TOKEN_TTL),
                Some(user),
            )
            .await;
    }

    /// 刷新成功回填令牌库（保留原 user 信息，轮换 access/refresh）。
    async fn apply_token_pair(&self, wire: &TokenPairWire) {
        self.tokens
            .apply(
                wire.access_token.clone(),
                Some(wire.refresh_token.clone()),
                i64::try_from(wire.expires_in_secs).unwrap_or(SEATED_TOKEN_TTL),
                None,
            )
            .await;
    }

    /// 令牌库句柄（批次 C-1：域客户端共享同一登录会话的令牌快照源——media
    /// `MediaClient::connect_with_tokens` 以此为入参；net 401 单飞刷新对
    /// 共享同一 `Arc<TokenStore>` 的客户端同源生效）。
    pub fn tokens(&self) -> Arc<TokenStore> {
        Arc::clone(&self.tokens)
    }

    /// 探测服务端可达性（不可达 false）：net capability 四级降级链（400ms 轻探针，
    /// 不经四队列）——替换旧 reqwest 直连 /healthz 判定。
    pub async fn health(&self) -> bool {
        hermitix_net::capability::fetch_capabilities(&self.base)
            .await
            .is_ok()
    }

    /// 通用 GET（带鉴权），供 hermit-sync 使用。
    pub async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        token: &str,
    ) -> HermitResult<T> {
        self.seat_token(token).await;
        let data = self
            .api
            .request(opts("GET", path, Queue::Interactive))
            .await
            .map_err(net_to_hermit)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 服务端版本探测（/api/meta/version，免鉴权）——客户端版本对齐自检。
    pub async fn server_version(&self) -> HermitResult<VersionWire> {
        let opts = opts("GET", "/api/meta/version", Queue::Interactive).auth(AuthMode::None);
        let data = self.api.request(opts).await.map_err(net_to_hermit)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 POST（JSON 体），供 hermit-sync 使用。
    pub async fn post_json<T: serde::de::DeserializeOwned, B: serde::Serialize>(
        &self,
        path: &str,
        body: &B,
        token: Option<&str>,
    ) -> HermitResult<T> {
        let payload =
            serde_json::to_value(body).map_err(|e| HermitError::Internal(e.to_string()))?;
        let opts = opts("POST", path, Queue::Interactive).body(payload);
        let opts = match token {
            Some(t) => {
                self.seat_token(t).await;
                opts.auth(AuthMode::Bearer)
            }
            None => opts.auth(AuthMode::None),
        };
        let data = self.api.request(opts).await.map_err(net_to_hermit)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 PUT（JSON 体），供管理 API 使用。
    pub async fn put_json<T: serde::de::DeserializeOwned, B: serde::Serialize>(
        &self,
        path: &str,
        body: &B,
        token: &str,
    ) -> HermitResult<T> {
        self.seat_token(token).await;
        let payload =
            serde_json::to_value(body).map_err(|e| HermitError::Internal(e.to_string()))?;
        let opts = opts("PUT", path, Queue::Interactive)
            .body(payload)
            .auth(AuthMode::Bearer);
        let data = self.api.request(opts).await.map_err(net_to_hermit)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    pub async fn register(
        &self,
        username: &str,
        password: &str,
        email: Option<&str>,
        device_name: Option<&str>,
    ) -> HermitResult<AuthWire> {
        let opts = opts("POST", "/api/auth/register", Queue::Auth)
            .auth(AuthMode::None)
            .body(serde_json::json!({
                "username": username, "password": password, "email": email, "deviceName": device_name
            }));
        let data = self.api.request(opts).await.map_err(net_to_hermit)?;
        let wire: AuthWire = serde_json::from_value(data).map_err(decode_err)?;
        self.apply_auth(&wire).await;
        Ok(wire)
    }

    pub async fn login(
        &self,
        username: &str,
        password: &str,
        device_name: Option<&str>,
    ) -> HermitResult<AuthWire> {
        let opts = opts("POST", "/api/auth/login", Queue::Auth)
            .auth(AuthMode::None)
            .body(serde_json::json!({
                "username": username, "password": password, "deviceName": device_name
            }));
        let data = self.api.request(opts).await.map_err(net_to_hermit)?;
        let wire: AuthWire = serde_json::from_value(data).map_err(decode_err)?;
        self.apply_auth(&wire).await;
        Ok(wire)
    }

    pub async fn refresh(&self, refresh_token: &str) -> HermitResult<TokenPairWire> {
        let opts = opts("POST", "/api/auth/refresh", Queue::Auth)
            .auth(AuthMode::None)
            .body(serde_json::json!({ "refreshToken": refresh_token }));
        let data = self.api.request(opts).await.map_err(net_to_hermit)?;
        let wire: TokenPairWire = serde_json::from_value(data).map_err(decode_err)?;
        self.apply_token_pair(&wire).await;
        Ok(wire)
    }

    pub async fn devices(&self, access_token: &str) -> HermitResult<Vec<DeviceWire>> {
        self.seat_token(access_token).await;
        let data = self
            .api
            .request(opts("GET", "/api/devices", Queue::Auth))
            .await
            .map_err(net_to_hermit)?;
        let wire: DevicesWire = serde_json::from_value(data).map_err(decode_err)?;
        Ok(wire.devices)
    }

    pub async fn revoke_device(&self, access_token: &str, device_id: &str) -> HermitResult<()> {
        self.seat_token(access_token).await;
        let path = format!("/api/devices/{device_id}/revoke");
        self.api
            .request(opts("POST", &path, Queue::Auth))
            .await
            .map_err(net_to_hermit)?;
        Ok(())
    }

    /// 流式 GET（下载直链）：逐 chunk 回调 `on_chunk(done, total, chunk)`。
    /// 经 net `ApiClient::request_stream`（stream=true：禁 total 超时、Background 队列）；
    /// bearer 有值才注入（seat_token + Bearer）；reqwest Response 类型不出本模块（B1）。
    /// 回调返回 Err 立即中止读流（取消语义由调用方置位）。sync::downloader 消费。
    pub async fn stream_get(
        &self,
        url: &str,
        bearer: Option<&str>,
        mut on_chunk: impl FnMut(u64, u64, &[u8]) -> Result<(), HermitError>,
    ) -> Result<(), HermitError> {
        let auth = match bearer {
            Some(t) => {
                self.seat_token(t).await;
                AuthMode::Bearer
            }
            None => AuthMode::None,
        };
        let opts = opts("GET", url, Queue::Background).auth(auth).stream(true);
        let mut resp = self.api.request_stream(opts).await.map_err(net_to_hermit)?;
        let total = resp.content_length().unwrap_or(0);
        let mut done: u64 = 0;
        while let Some(chunk) = resp.chunk().await.map_err(|e| HermitError::External {
            service: String::from("server"),
            message: e.to_string(),
        })? {
            done += chunk.len() as u64;
            on_chunk(done, total, &chunk)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 令牌取用器（批次 C-1）：`tokens()` 克隆指向同一快照源（域客户端
    /// `connect_with_tokens` 共享登录会话的前提；指针相等即同一分配）。
    #[tokio::test]
    async fn tokens_handle_shares_snapshot_source() {
        let adapter = AuthAdapter::new("http://127.0.0.1:47850")
            .await
            .expect("本地字面量地址应可构造适配器");
        let a = adapter.tokens();
        let b = adapter.tokens();
        assert!(Arc::ptr_eq(&a, &b), "两次取用必须指向同一 TokenStore 分配");
    }

    /// wire 反序列化：camelCase 字段齐（user/tokenPair）。
    #[test]
    fn wire_deserializes_camel_case() {
        let json = "{\"user\":{\"id\":\"u1\",\"username\":\"u1\",\"email\":\"a@b.c\",\"displayName\":\"A\",\"role\":\"user\"},\"tokenPair\":{\"accessToken\":\"at\",\"refreshToken\":\"rt\",\"expiresInSecs\":1800,\"deviceId\":\"d1\"}}";
        let w: AuthWire = serde_json::from_str(json).unwrap();
        assert_eq!(w.token_pair.access_token, "at");
        assert_eq!(w.user.username, "u1");
        assert_eq!(w.user.email.as_deref(), Some("a@b.c"));
        assert_eq!(w.user.display_name.as_deref(), Some("A"));
    }

    #[test]
    fn wire_deserializes_null_email_and_display() {
        let json = "{\"user\":{\"id\":\"u2\",\"username\":\"u2\",\"email\":null,\"displayName\":null,\"role\":\"admin\"},\"tokenPair\":{\"accessToken\":\"at\",\"refreshToken\":\"rt\",\"expiresInSecs\":60,\"deviceId\":\"d2\"}}";
        let w: AuthWire = serde_json::from_str(json).unwrap();
        assert!(w.user.email.is_none());
        assert!(w.user.display_name.is_none());
    }

    #[test]
    fn net_error_maps_to_hermit_variants() {
        assert!(matches!(
            net_to_hermit(NetError::Unauthorized),
            HermitError::Unauthorized
        ));
        // 单飞刷新失败（登录态失效）同样归一 401 语义
        assert!(matches!(
            net_to_hermit(NetError::RefreshFailed),
            HermitError::Unauthorized
        ));
        assert!(matches!(
            net_to_hermit(NetError::Forbidden),
            HermitError::Forbidden
        ));
        assert!(matches!(
            net_to_hermit(NetError::Conflict),
            HermitError::Conflict(ref m) if m == "conflict"
        ));
        assert!(matches!(
            net_to_hermit(NetError::NotFound),
            HermitError::NotFound(_)
        ));
        assert!(matches!(
            net_to_hermit(NetError::RateLimited {
                retry_after: Some(9)
            }),
            HermitError::RateLimited {
                retry_after_secs: Some(9)
            }
        ));
        assert!(matches!(
            net_to_hermit(NetError::Timeout),
            HermitError::External { service, .. } if service == "server"
        ));
        assert!(matches!(
            net_to_hermit(NetError::Validation(String::from("bad"))),
            HermitError::Validation(m) if m == "bad"
        ));
    }
}
