//! auth（M7-b：book client 层施工）：login/pair 扫码登录（COM-01）。
//! 范本 music M6-b client/auth.rs（经 learn M5-b / vision M4-b 同款闭环迁移）。
//!
//! 契约锚点：
//! - auth 路由表（**Host 信封**；login/pair 公开端点）：login 体
//!   `{username,password,device?,remember?}`，data 平铺 `{access,refresh,expires_in,
//!   token_type,remember?,user}`；user 字段 camelCase（userId/username/email/status/
//!   roles）。旧料修订：deviceName→device、refreshToken→refresh。
//! - 信封判定：book 自身 6 路由无 auth 端点——login/pair 复用全域 `/api/auth/*`
//!   （auth-plugin，同 media/vision/learn/music 实证）；`net::envelope_for_path` 对
//!   `/api/auth/*` 与 `/api/books/*` 同判 **Host**（net client.rs 单测钉死），本模块
//!   直接经 `api()` 发请求即可，双路识别在 net 信封解析内闭环。
//! - pair 三态机：TTL 60s；**410=HTTP GONE**（非 status:"expired"）→ `net_to_book`
//!   归一为 Validation("配对已过期，请重新发起")，重建配对（≤1 次/分钟）由上层轮询
//!   状态机处理；pair_poll 无状态、不自动重建。
//! - 登录/pair bound 成功即回填 TokenStore（轮换式：旧 refresh 即时失效），net 内部
//!   401 单飞因此自动生效；book 层不另建 token 缓存（book.db 缓存镜像非令牌库）。
//! - 限流：login 20/分、pair 10/分/IP；Auth 队列单在飞=串行化保护轮换。

#[allow(unused_imports)]
use super::error::*;
#[allow(unused_imports)]
use super::opts::*;
#[allow(unused_imports)]
use serde::{Deserialize, Serialize};
#[allow(unused_imports)]
use serde_json::Value;

#[allow(unused_imports)]
use hermitix_net::{AuthMode, Queue, UserInfo};

#[allow(unused_imports)]
use super::core::BookClient;
#[allow(unused_imports)]
use super::error::{decode_err, net_to_book, BookError};
#[allow(unused_imports)]
use super::opts::verb_opts;

/// 登录/pair bound 回包 user 体（camelCase `userId`，同 net UserInfo rename）。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserWire {
    pub user_id: String,
    pub username: String,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub roles: Vec<String>,
}

/// tokenPayload（login / pair bound / refresh 共用；snake_case 平铺于 Host data）。
/// `remember` 仅 remember 登录回；普通 login 回包通常无该字段。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct TokenPayloadWire {
    pub access: String,
    #[serde(default)]
    pub refresh: Option<String>,
    pub expires_in: i64,
    #[serde(default)]
    pub token_type: Option<String>,
    #[serde(default)]
    pub remember: Option<String>,
    #[serde(default)]
    pub user: Option<UserWire>,
}

/// pair 请求回包（POST /api/auth/pair；data：pair_id/qr_code_data/expires_in；
/// QR 负载 = qr_code_data，形如 `hermitix://pair/{id}/expires_in=60`）。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct PairRequestWire {
    pub pair_id: String,
    pub qr_code_data: String,
    #[serde(default)]
    pub expires_in: Option<i64>,
}

/// pair 轮询回包（GET /api/auth/pair/{id}）：pending 仅 status；bound 追加 token 字段。
/// 无 `status:"expired"` 字符串态——过期是 HTTP 410。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct PairPollWire {
    pub status: String,
    #[serde(default)]
    pub access: Option<String>,
    #[serde(default)]
    pub refresh: Option<String>,
    #[serde(default)]
    pub expires_in: Option<i64>,
    #[serde(default)]
    pub token_type: Option<String>,
    #[serde(default)]
    pub remember: Option<String>,
    #[serde(default)]
    pub user: Option<UserWire>,
}

impl PairPollWire {
    /// bound 态且令牌齐备（access 必填）→ 可回填 TokenStore。
    pub fn is_bound(&self) -> bool {
        self.status == "bound" && self.access.is_some()
    }
}

impl BookClient {
    /// 账号密码登录（POST /api/auth/login；Auth 队列 + AuthMode::None 公开端点）。
    /// `device=None` 时省略 device 字段（缺省由服务端记 "unknown"）。
    /// 成功：回填 TokenStore（轮换式 access/refresh + remember + user），后续 Bearer
    /// 请求与 net 401 单飞刷新自动生效。失败：错误经 net_to_book 归一（401/429 保留语义）。
    pub async fn login(
        &self,
        username: &str,
        password: &str,
        device: Option<&str>,
    ) -> Result<(), BookError> {
        let mut payload = serde_json::json!({ "username": username, "password": password });
        if let Some(device) = device {
            payload["device"] = Value::from(device);
        }
        let opts = verb_opts("POST", "/api/auth/login", Queue::Auth)
            .auth(AuthMode::None)
            .body(payload);
        let data = self.api().request(opts).await.map_err(super::net_to_book)?;
        let wire: TokenPayloadWire = serde_json::from_value(data).map_err(decode_err)?;
        self.apply_tokens(
            wire.access,
            wire.refresh,
            wire.expires_in,
            wire.remember.as_deref(),
            wire.user.map(Into::into),
        )
        .await;
        Ok(())
    }

    /// 请求配对（POST /api/auth/pair，空 body `{}`）：回 data 原样
    /// （`{pair_id,qr_code_data,expires_in}`）。形状经 PairRequestWire 校验，
    /// 缺 pair_id/qr_code_data 即失败（不把半成品抛给 UI 扫码）。
    pub async fn pair_request(&self) -> Result<Value, BookError> {
        let opts = verb_opts("POST", "/api/auth/pair", Queue::Auth)
            .auth(AuthMode::None)
            .body(serde_json::json!({}));
        let data = self.api().request(opts).await.map_err(super::net_to_book)?;
        let _wire: PairRequestWire = serde_json::from_value(data.clone()).map_err(decode_err)?;
        Ok(data)
    }

    /// 轮询配对结果（GET /api/auth/pair/{id}）：回 data 原样。
    /// - `pending`：上层继续轮询（2s 间隔，上限 expires_in+5s 余量）；
    /// - `bound`：内部回填 TokenStore（`apply_tokens`），上层落盘完成；
    /// - **410 Gone**：net_to_book 归一 Validation("配对已过期，请重新发起")，
    ///   上层重建配对，本方法无状态不自动重建。
    pub async fn pair_poll(&self, pair_id: &str) -> Result<Value, BookError> {
        let path = format!("/api/auth/pair/{pair_id}");
        let opts = verb_opts("GET", &path, Queue::Auth).auth(AuthMode::None);
        let data = self.api().request(opts).await.map_err(super::net_to_book)?;
        let wire: PairPollWire = serde_json::from_value(data.clone()).map_err(decode_err)?;
        if wire.is_bound() {
            self.apply_tokens(
                wire.access.unwrap_or_default(),
                wire.refresh,
                wire.expires_in.unwrap_or(1800),
                wire.remember.as_deref(),
                wire.user.map(Into::into),
            )
            .await;
        }
        Ok(data)
    }

    /// 令牌回填（轮换式；remember/user 有值才落）。login 与 pair bound 共用。
    async fn apply_tokens(
        &self,
        access: String,
        refresh: Option<String>,
        expires_in: i64,
        remember: Option<&str>,
        user: Option<UserInfo>,
    ) {
        self.tokens().apply(access, refresh, expires_in, user).await;
        if let Some(remember) = remember {
            self.tokens().set_remember(Some(remember.to_string())).await;
        }
    }
}

impl From<UserWire> for UserInfo {
    /// wire → net 令牌库用户体（字段一一对应；userId camelCase 由 serde rename 承担）。
    fn from(wire: UserWire) -> Self {
        UserInfo {
            user_id: wire.user_id,
            username: wire.username,
            email: wire.email,
            status: wire.status,
            roles: wire.roles,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Host 信封 data 样例（login 响应：tokenPayload snake_case 平铺 +
    /// user camelCase）。serde 往返固化键名，防旧料 deviceName/refreshToken 复活。
    const LOGIN_DATA: &str = r#"{"access":"at-1","refresh":"rt-1","expires_in":1800,"token_type":"Bearer","remember":"sel:val","user":{"userId":"u_1","username":"dad","email":"a@b.c","status":"active","roles":["admin","user"]}}"#;

    #[test]
    fn login_payload_serde_roundtrip() {
        let wire: TokenPayloadWire = serde_json::from_str(LOGIN_DATA).expect("login data");
        assert_eq!(wire.access, "at-1");
        assert_eq!(wire.refresh.as_deref(), Some("rt-1"));
        assert_eq!(wire.expires_in, 1800);
        assert_eq!(wire.token_type.as_deref(), Some("Bearer"));
        assert_eq!(wire.remember.as_deref(), Some("sel:val"));
        let user = wire.user.as_ref().expect("user 体");
        assert_eq!(user.user_id, "u_1");
        assert_eq!(user.username, "dad");
        assert_eq!(user.email.as_deref(), Some("a@b.c"));
        assert_eq!(user.status.as_deref(), Some("active"));
        assert_eq!(user.roles, vec!["admin", "user"]);
        // 序列化→再解析等价；键名 = userId camelCase + expires_in snake_case
        let json = serde_json::to_string(&wire).expect("serialize");
        assert!(
            json.contains("\"userId\":\"u_1\""),
            "userId 必须 camelCase：{json}"
        );
        assert!(
            json.contains("\"expires_in\":1800"),
            "expires_in 必须 snake_case：{json}"
        );
        assert!(
            !json.contains("deviceName") && !json.contains("refreshToken"),
            "旧键名不得复活：{json}"
        );
        let again: TokenPayloadWire = serde_json::from_str(&json).expect("reparse");
        assert_eq!(wire, again);
    }

    #[test]
    fn login_payload_null_email_and_absent_optionals() {
        let json = r#"{"access":"at-2","refresh":"rt-2","expires_in":60,"token_type":"Bearer","user":{"userId":"u_2","username":"kid","email":null,"roles":[]}}"#;
        let wire: TokenPayloadWire = serde_json::from_str(json).expect("login data");
        let user = wire.user.as_ref().expect("user 体");
        assert!(user.email.is_none(), "email null → None");
        assert!(user.status.is_none(), "status 缺省 → None");
        assert!(user.roles.is_empty());
        assert!(wire.remember.is_none(), "普通 login 无 remember");
    }

    #[test]
    fn pair_request_wire_roundtrip() {
        let json = r#"{"pair_id":"p-1","qr_code_data":"hermitix://pair/p-1/expires_in=60","expires_in":60}"#;
        let wire: PairRequestWire = serde_json::from_str(json).expect("pair request");
        assert_eq!(wire.pair_id, "p-1");
        assert!(
            wire.qr_code_data.starts_with("hermitix://pair/"),
            "QR 负载 = qr_code_data"
        );
        assert_eq!(wire.expires_in, Some(60), "pair TTL 60s");
        let again: PairRequestWire =
            serde_json::from_str(&serde_json::to_string(&wire).expect("ser")).expect("reparse");
        assert_eq!(wire, again);
    }

    #[test]
    fn pair_poll_pending_has_no_tokens() {
        let wire: PairPollWire = serde_json::from_str(r#"{"status":"pending"}"#).expect("pending");
        assert_eq!(wire.status, "pending");
        assert!(!wire.is_bound());
        assert!(wire.access.is_none() && wire.refresh.is_none() && wire.user.is_none());
        assert!(wire.expires_in.is_none() && wire.token_type.is_none());
    }

    #[test]
    fn pair_poll_bound_carries_tokens_and_flags() {
        let json = r#"{"status":"bound","access":"at-9","refresh":"rt-9","expires_in":1800,"token_type":"Bearer","user":{"userId":"u_9","username":"mom","email":null,"status":null,"roles":["user"]}}"#;
        let wire: PairPollWire = serde_json::from_str(json).expect("bound");
        assert!(wire.is_bound());
        assert_eq!(wire.access.as_deref(), Some("at-9"));
        assert_eq!(wire.expires_in, Some(1800));
        assert_eq!(wire.user.as_ref().map(|u| u.username.as_str()), Some("mom"));
        // wire → UserInfo 映射（TokenStore 回填前置）
        let user: UserInfo = wire.user.clone().expect("user").into();
        assert_eq!(user.user_id, "u_9");
        assert_eq!(user.roles, vec!["user"]);
    }

    #[test]
    fn pair_poll_bound_without_access_is_not_bound() {
        // 极端：status=bound 但无 access（服务端异常）→ 不回填令牌，交由上层错误路径
        let wire: PairPollWire = serde_json::from_str(r#"{"status":"bound"}"#).expect("bound");
        assert!(!wire.is_bound(), "缺 access 的 bound 不得回填");
    }

    #[test]
    fn pair_poll_rejects_unknown_status_shape() {
        // status 缺失 = 非契约形态 → 反序列化失败（decode_err → Internal），不猜默认态
        let err = serde_json::from_str::<PairPollWire>(r#"{"foo":1}"#).expect_err("坏形态");
        assert!(
            err.to_string().contains("missing field `status`"),
            "实际: {err}"
        );
    }

    /// login/pair 成功路径的 TokenStore 回填（轮换式 access/refresh + remember + user）：
    /// 410 Gone（pair TTL 60s）经 net_to_book 归一 Validation——410 映射表已在 mod.rs
    /// 断言，此处钉 apply 成功后的快照语义（net 401 单飞因此自动生效）。
    #[tokio::test]
    async fn apply_tokens_fills_store_roundtrip() {
        let client = BookClient::connect("127.0.0.1").await.expect("connect");
        let user: UserInfo = UserWire {
            user_id: String::from("u_1"),
            username: String::from("dad"),
            email: Some(String::from("a@b.c")),
            status: Some(String::from("active")),
            roles: vec![String::from("admin")],
        }
        .into();
        client
            .tokens()
            .apply(
                String::from("at-1"),
                Some(String::from("rt-1")),
                1800,
                Some(user),
            )
            .await;
        client
            .tokens()
            .set_remember(Some(String::from("sel:val")))
            .await;
        let snap = client.tokens().snapshot().await;
        assert_eq!(snap.access.as_deref(), Some("at-1"));
        assert_eq!(snap.refresh.as_deref(), Some("rt-1"));
        assert_eq!(snap.remember.as_deref(), Some("sel:val"));
        let u = client.tokens().user().await.expect("user 快照");
        assert_eq!(u.user_id, "u_1");
        assert_eq!(u.roles, vec!["admin"]);
    }

    /// UserWire → UserInfo From 映射（net 令牌库用户体；字段一一对应，userId camelCase
    /// 由 serde rename 承担，非手改键名）。
    #[test]
    fn user_wire_maps_to_user_info() {
        let wire = UserWire {
            user_id: String::from("u_7"),
            username: String::from("sis"),
            email: None,
            status: None,
            roles: vec![String::from("user")],
        };
        let info: UserInfo = wire.into();
        assert_eq!(info.user_id, "u_7");
        assert_eq!(info.username, "sis");
        assert!(info.email.is_none() && info.status.is_none());
        assert_eq!(info.roles, vec!["user"]);
    }
}
