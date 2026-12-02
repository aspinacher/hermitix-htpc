//! client（M5-b：learn-client-worker 施工）：learn 域客户端门面（net 收敛态）
//! = 通用动词组 + auth（login/pair）+ discovery（候选薄化层）。
//! 范本 vision M4-b client/mod.rs（af2d013）。
//!
//! 铁律 B1/B3：域禁 import reqwest/mdns-sd/tungstenite/libmpv/async-std；一切 HTTP
//! 经 `hermitix_net::ApiClient`（双信封解析 / 401 单飞刷新 / 四队列限流）。
//!
//! 契约锚点（事实来源=docs/交付方案/领域细分/学习领域/契约盘点.md，11 路由实测）：
//! - 信封：11 路由全部 Host 宿主信封 `{code,message,data,traceId}`（成功 code="ok"），
//!   全部 Bearer 鉴权；net `envelope_for_path` 已按域判定 `/api/learn/*` 与
//!   `/api/auth/*` 同判 Host（net client.rs 单测钉死），本层不手动判信封。
//! - 动词面（依赖随真消费点进场纪律）：learn 契约零裸字节/零上传/零 presign 消费点
//!   → 通用动词只做五个：`get`/`get_query`/`post_json`/`put_json`/`delete_req`；
//!   **禁实现** post_raw/post_raw_query/stream_get/put_presigned（learn 无
//!   upload/original/presign 端点，零消费点；范本 vision 的 stream_get/put_presigned
//!   禁制项同样继承）。
//! - PUT 非实体回包（D-LEARN-03）：`decks/{id}` PUT 回 `{id,name}`、`cards/{id}` PUT 回
//!   `{id,updated:true}`（均非实体；表无 updated_at/rev，LWW 缺仲裁字段）→ 调用方按
//!   Value/专用双形态 DTO 自备 serde，client 层只透传 T。
//! - DELETE 双形态（盘点 §3 逐条核对）：learn 全部 DELETE 唯二——`decks/{id}` 与
//!   `cards/{id}` 均 **204 无体**（级联硬删无回收站，D-LEARN-03）；其余 DELETE 无。
//! - 分页：全量无分页或服务端硬编码（review limit 50 无客户端可控游标，D-LEARN-01/02；
//!   stats days=7 硬编码，T-LEARN-03）→ client 层不识分页语义，参数由调用方经 params
//!   传入只拼 query（同 vision limit/offset 口径精神；服务端后续增游标后调用方透传
//!   即可，本层零改）。
//! - 错误码集窄（400/401/404；非属主 404 不泄露存在性，T-LEARN-01），但 net_to_learn
//!   仍全映射防未知错。
//! - 登录态：一切经 TokenStore（net ApiClient 内部 401 单飞 refresh），不建第二套缓存；
//!   auth（login/pair）复用全域 /api/auth/* 路由（同 media/vision 实证），learn 自身
//!   11 路由无 auth 端点。

pub mod auth;
pub mod discovery;

use std::sync::Arc;

use serde::Serialize;
use thiserror::Error;
use url::Url;

use hermitix_net::{
    discovery as net_discovery, ApiClient, DomainLimiter, NetError, Queue, RequestOpts, TokenStore,
};

/// learn 域统一错误（盘点 §1 错误码表 → 域层变体；上层只 match 本枚举，
/// `user_message` 供 UI 直接展示，不解析 HTTP 细节）。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LearnError {
    /// 404 资源不存在（卡组/卡片不存在或非属主——G16 修复后越权统一 404，
    /// 不泄露存在性，T-LEARN-01）：空态提示。
    #[error("资源不存在: {0}")]
    NotFound(String),
    /// 409 冲突：刷新重试（learn 窄错误码集未实测 409，同族保留）。
    #[error("操作冲突: {0}")]
    Conflict(String),
    /// 400 参数错误：表单级，透传服务端 message（name/front/back 非空校验、
    /// grade 越界，盘点 §3 POST 行）。
    #[error("参数错误: {0}")]
    Validation(String),
    /// 401 双路（Host=HTTP 401 或 code="UNAUTHORIZED"）：登录态失效。
    #[error("未认证或登录已过期")]
    Unauthorized,
    /// 403 无权限：提示不重试。
    #[error("无权限执行该操作")]
    Forbidden,
    /// 429 限流：保留 Retry-After 秒数（None=指数退避）。
    #[error("请求过于频繁，请稍后重试")]
    RateLimited { retry_after_secs: Option<u64> },
    /// 502 外部依赖失败：降级提示。
    #[error("外部依赖失败: {message}")]
    External { service: String, message: String },
    /// 500 / 传输层 / 客户端内部：兜底提示（文案即 Display，见各变体构造点）。
    #[error("{0}")]
    Internal(String),
}

impl LearnError {
    /// 面向上层 UI 的文案（与 `NetError::user_message` 同口径：Display 即文案）。
    pub fn user_message(&self) -> String {
        self.to_string()
    }
}

/// net 错误 → learn 域错误（盘点 §1 错误码表分类 → LearnError 变体；派工单冻结构口径，
/// 与 vision `net_to_vision` 同族逐变体映射）：
/// - `NotFound`/`Conflict`/`Validation(m)` → 同型（net 该两变体不带 message，落规范文案；
///   Validation 透传服务端 message）；
/// - `Unauthorized`/`Forbidden` → 同型；
/// - `RateLimited{retry_after}` → 同型**保留秒数**（退避首选依据）；
/// - `External` → `External{service:"", message:"外部依赖失败"}`（net 变体无 message 体）；
/// - `Internal(m)` → `Internal(m)`（traceId 上下文已在 net `with_context` 内拼入）；
/// - `Gone`（410，pair TTL 60s）→ `Validation("配对已过期，请重新发起")`；
/// - `Unreachable`/`Timeout`/`Decode`/`RefreshFailed`/`Aborted`/`Busy` →
///   `Internal("<中文语义>")`（文案 = NetError Display 口径）。
///
/// 补充口径（冻结构表未列）：`UnknownEntity`（sync 域专用错，learn 实体未注册同步名单、
/// v1 全量直连 HTTP，T-LEARN-06）归 `Validation("同步实体无法识别")`——防误入 Internal。
pub fn net_to_learn(e: NetError) -> LearnError {
    match e {
        NetError::NotFound => LearnError::NotFound(String::from("资源不存在")),
        NetError::Conflict => LearnError::Conflict(String::from("操作冲突，请刷新后重试")),
        NetError::Validation(m) => LearnError::Validation(m),
        NetError::Unauthorized => LearnError::Unauthorized,
        NetError::Forbidden => LearnError::Forbidden,
        NetError::RateLimited { retry_after } => LearnError::RateLimited {
            retry_after_secs: retry_after,
        },
        NetError::External => LearnError::External {
            service: String::new(),
            message: String::from("外部依赖失败"),
        },
        NetError::Internal(m) => LearnError::Internal(m),
        NetError::Gone => LearnError::Validation(String::from("配对已过期，请重新发起")),
        NetError::Unreachable => LearnError::Internal(String::from("无法连接服务端")),
        NetError::Timeout => LearnError::Internal(String::from("连接超时")),
        NetError::Decode => LearnError::Internal(String::from("响应解析失败")),
        NetError::RefreshFailed => LearnError::Internal(String::from("登录状态已失效，请重新登录")),
        NetError::Aborted => LearnError::Internal(String::from("已取消")),
        NetError::Busy => LearnError::Internal(String::from("请求队列繁忙")),
        NetError::UnknownEntity => LearnError::Validation(String::from("同步实体无法识别")),
    }
}

/// 信封 data/Raw 顶层 → 域 DTO 反序列化失败（盘点 §1：实体由调用方 DTO 承接）。
/// 归 `Internal("响应解析失败: …")`（与 `NetError::Decode` 同语义，不冒泡 serde 细节）。
fn decode_err(e: serde_json::Error) -> LearnError {
    LearnError::Internal(format!("响应解析失败: {e}"))
}

/// 请求选项快捷构造（B1：域不直依赖 reqwest/http crate；`"GET"` 等字面量经 FromStr
/// 推断 Method 类型，同 lobby 口径）。auth 默认 `Bearer`（net 从 TokenStore 注入）。
fn verb_opts(verb: &str, path: &str, queue: Queue) -> RequestOpts {
    RequestOpts::new(verb.parse().expect("HTTP 方法字面量"), path, queue)
}

/// GET 选项（信封形态由 net::envelope_for_path 按 path 自动判定：/api/learn/* → Host）。
fn get_opts(path: &str, queue: Queue) -> RequestOpts {
    verb_opts("GET", path, queue)
}

/// GET + query 选项（分页/筛选参数由调用方传入，原样拼接不做语义解释；D-LEARN-01/02/
/// T-LEARN-03：服务端侧 limit/days 全硬编码，client 层不识语义）。
fn get_query_opts(path: &str, params: &[(&str, &str)], queue: Queue) -> RequestOpts {
    let mut opts = get_opts(path, queue);
    for &(key, value) in params {
        opts = opts.query(key, value);
    }
    opts
}

/// POST JSON 体选项（body 序列化失败 = 调用方 DTO 不可序列化，归 Internal）。
fn post_json_opts<B: Serialize>(
    path: &str,
    body: &B,
    queue: Queue,
) -> Result<RequestOpts, LearnError> {
    let payload = serde_json::to_value(body)
        .map_err(|e| LearnError::Internal(format!("请求体序列化失败: {e}")))?;
    Ok(verb_opts("POST", path, queue).body(payload))
}

/// PUT JSON 体选项（同 post_json_opts；回包为非实体 `{id,name}`/`{id,updated:true}`，
/// D-LEARN-03，T 由调用方按双形态 DTO/Value 自备）。
fn put_json_opts<B: Serialize>(
    path: &str,
    body: &B,
    queue: Queue,
) -> Result<RequestOpts, LearnError> {
    let payload = serde_json::to_value(body)
        .map_err(|e| LearnError::Internal(format!("请求体序列化失败: {e}")))?;
    Ok(verb_opts("PUT", path, queue).body(payload))
}

/// DELETE 选项（有无响应体由服务端端点决定，见 `delete_req` 双形态注释）。
fn delete_opts(path: &str, queue: Queue) -> RequestOpts {
    verb_opts("DELETE", path, queue)
}

/// learn 域服务端客户端（net 收敛态）：内部持 `ApiClient`（+ TokenStore + DomainLimiter），
/// Host 信封解析 / 401 单飞刷新 / 四队列限流全部由 net 执行器负责。字段私有；透传逃逸口
/// 见 `api()`（M5-c 业务层自行组装 opts 的边缘场景）。
pub struct LearnClient {
    api: ApiClient,
    tokens: Arc<TokenStore>,
}

impl LearnClient {
    /// 构造（范本 lobby AuthAdapter::new）：地址经 `net::discovery::normalize_base_url`
    /// 补 scheme 与 B-11 默认端口 47850、去尾斜杠；**非法输入报 Validation**（不静默
    /// 回落默认地址）。TokenStore::new + DomainLimiter::new + ApiClient::new 装配。
    pub async fn connect(base_url: &str) -> Result<Self, LearnError> {
        // 自建令牌库的默认路径委托共享构造（批次 RT-11：与 connect_with_tokens 同一装配）。
        Self::connect_with_tokens(base_url, Arc::new(TokenStore::new())).await
    }

    /// 以**既有令牌库**构造（批次 RT-11：登录会话共享——app 的 LearnBridge 把 lobby
    /// `AuthAdapter::tokens()` 的 `Arc<TokenStore>` 传入，learn 域请求与登录会话
    /// 共用同一快照源；net 401 单飞刷新对两个 ApiClient 同源生效，D-C-01 同款）。
    /// 每客户端仍持独立 `DomainLimiter`（限流器按域实例隔离，令牌才是会话共享面）。
    pub async fn connect_with_tokens(
        base_url: &str,
        tokens: Arc<TokenStore>,
    ) -> Result<Self, LearnError> {
        let normalized = net_discovery::normalize_base_url(base_url)
            .ok_or_else(|| LearnError::Validation(format!("服务端地址无法解析: {base_url}")))?;
        // Url 构造经 FromStr 推断（`use url::Url` 仅为冻结构 base_url()->&Url
        // 签名所需；url 依赖本批随 client 层补入，R2 域白名单内）。normalize 已
        // 保证可解析，parse 失败只可能是极端竞态，按 Validation 归一口径。
        let url = normalized
            .parse()
            .map_err(|_| LearnError::Validation(format!("服务端地址无法解析: {normalized}")))?;
        let api = ApiClient::new(url, Arc::clone(&tokens), Arc::new(DomainLimiter::new()));
        Ok(LearnClient { api, tokens })
    }

    /// 逃逸口：透传 `RequestOpts` 给 net 执行器（门面未覆盖的场景由调用方自行组装 opts）。
    pub fn api(&self) -> &ApiClient {
        &self.api
    }

    /// 令牌库句柄（net 401 单飞与 M5-c 直链 ?token 场景共用同一快照源）。
    pub fn tokens(&self) -> Arc<TokenStore> {
        Arc::clone(&self.tokens)
    }

    /// 规范化后的 base_url（connect 归一结果；候选切换展示用）。
    pub fn base_url(&self) -> &Url {
        self.api.base_url()
    }

    /// 通用 GET（默认 Bearer；/api/learn/* 一律 Host 信封由 net 自动判定）。
    /// 读侧 T 反序列化的是 Host data 实体（Deck/Card/List<Deck> 等），DTO 由
    /// 调用方（M5-c 业务层）自备 serde（实体 camelCase 平铺）。
    pub async fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        queue: Queue,
    ) -> Result<T, LearnError> {
        let data = self
            .api
            .request(get_opts(path, queue))
            .await
            .map_err(net_to_learn)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 GET + query（分页/筛选参数原样拼接；不识分页语义，盘点 §3 全量无分页）。
    pub async fn get_query<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        queue: Queue,
    ) -> Result<T, LearnError> {
        let data = self
            .api
            .request(get_query_opts(path, params, queue))
            .await
            .map_err(net_to_learn)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 POST（JSON 体；如 decks 建卡组 {name}、decks/{id}/cards 建卡 {front,back}、
    /// review/{cardId} 评级 {grade}）。
    pub async fn post_json<T: serde::de::DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
        queue: Queue,
    ) -> Result<T, LearnError> {
        let opts = post_json_opts(path, body, queue)?;
        let data = self.api.request(opts).await.map_err(net_to_learn)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 PUT（JSON 体；decks/{id} rename / cards/{id} 改 {front,back}；
    /// 回包为非实体 `{id,name}`/`{id,updated:true}`，D-LEARN-03）。
    pub async fn put_json<T: serde::de::DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
        queue: Queue,
    ) -> Result<T, LearnError> {
        let opts = put_json_opts(path, body, queue)?;
        let data = self.api.request(opts).await.map_err(net_to_learn)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// DELETE（盘点 §3 双形态逐条核对）：learn 全部 DELETE 唯二——`decks/{id}` 与
    /// `cards/{id}` 均 **204 无体**（级联 deleteCards+delete 硬删无回收站，D-LEARN-03）
    /// → `Ok(None)`；双形态的 `Some(T)` 分支为通用承接（服务端后续若有体回包时调用方
    /// 按 T 解析，本层零改）。
    ///
    /// 注（Host 信封实测口径，勿照抄早期注释——本层曾误称 net 对 204 空 2xx 体归一
    /// `Value::Null`）：net `parse_host_envelope` **无** 2xx 空体分支（该分支只在
    /// `parse_raw_envelope`，media Raw 域 MEDIA-33），Host 204 空体走 JSON 解析失败
    /// → `classify_status(204)` → `Internal("（HTTP 204）")`。本层按 DELETE 幂等口径
    /// （不存在也 204=服务端视角已达成）回收为 `Ok(None)`——该 Internal 文案仅由 204
    /// 产生，无误收真内部错误之虞。传输层 `NetError::Decode`（响应体截断/分块编码
    /// 非法等，**状态码不可见**——Host 路径 `parse_host_envelope` 任何 JSON 失败都落
    /// `classify_status`，Decode 只能来自 net `map_send_error` 的 `e.is_decode()`）
    /// 按**真错误透传**（2026-11-29 D31 跨域修正）：早期「Decode 兜底只覆盖非空却
    /// 非法 JSON」的注释与 net 源码事实相反（该场景落 `Internal("（HTTP 200）")`），
    /// 且误回收会把「服务端 5xx 的响应体读失败」粉饰为删除成功假象。收敛点唯一：
    /// music/book/vision 同款逐字复用，业务层零重复（decks.rs/cards.rs 早期的调用点
    /// 精确文案兜底已按此清理）。
    pub async fn delete_req<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        queue: Queue,
    ) -> Result<Option<T>, LearnError> {
        settle_delete(self.api.request(delete_opts(path, queue)).await)
    }
}

/// DELETE 双形态结果落定（Host 信封；music/book/vision 同款收敛，勿分叉）：
/// `Ok(Null)` 与 `Internal("（HTTP 204）")`（Host 204 空体兜底）同按 DELETE 幂等
/// 口径回收 `Ok(None)`；其余一切——含传输层 `NetError::Decode`——按真错误透传
/// （判定依据见 `delete_req` 注释与回归 `settle_delete_transport_decode_surfaces_error`）。
fn settle_delete<T: serde::de::DeserializeOwned>(
    result: Result<serde_json::Value, NetError>,
) -> Result<Option<T>, LearnError> {
    match result {
        Ok(data) if data.is_null() => Ok(None),
        Ok(data) => serde_json::from_value(data).map(Some).map_err(decode_err),
        Err(NetError::Internal(ref m)) if m == "（HTTP 204）" => Ok(None),
        Err(e) => Err(net_to_learn(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // 仅测试断言之用（默认 auth 形态断言）：生产构建不经此路径。
    use hermitix_net::AuthMode;
    // mockito HTTP 级回归装置（Bearer 播种）：同 decks.rs tests 口径。
    use hermitix_net::UserInfo;

    /// net_to_learn 全变体映射表（盘点 §1 错误码表 → LearnError；实测枚举逐变体断言）。
    #[test]
    fn net_error_maps_full_variant_table() {
        assert_eq!(
            net_to_learn(NetError::NotFound),
            LearnError::NotFound(String::from("资源不存在"))
        );
        assert_eq!(
            net_to_learn(NetError::Conflict),
            LearnError::Conflict(String::from("操作冲突，请刷新后重试"))
        );
        assert_eq!(
            net_to_learn(NetError::Validation(String::from("卡组名不能为空"))),
            LearnError::Validation(String::from("卡组名不能为空"))
        );
        assert_eq!(
            net_to_learn(NetError::Unauthorized),
            LearnError::Unauthorized
        );
        assert_eq!(net_to_learn(NetError::Forbidden), LearnError::Forbidden);
        assert_eq!(
            net_to_learn(NetError::RateLimited {
                retry_after: Some(9)
            }),
            LearnError::RateLimited {
                retry_after_secs: Some(9)
            }
        );
        assert_eq!(
            net_to_learn(NetError::RateLimited { retry_after: None }),
            LearnError::RateLimited {
                retry_after_secs: None
            }
        );
        // 429 秒数必须保留（Retry-After 退避首选依据）
        assert_eq!(
            net_to_learn(NetError::External),
            LearnError::External {
                service: String::new(),
                message: String::from("外部依赖失败")
            }
        );
        assert_eq!(
            net_to_learn(NetError::Internal(String::from("boom（traceId t1）"))),
            LearnError::Internal(String::from("boom（traceId t1）"))
        );
        // pair TTL 60s：410 → Validation「配对已过期」
        assert_eq!(
            net_to_learn(NetError::Gone),
            LearnError::Validation(String::from("配对已过期，请重新发起"))
        );
        // 传输层/取消/限流器 → Internal 中文语义（NetError Display 口径平移）
        for (net_err, want) in [
            (NetError::Unreachable, "无法连接服务端"),
            (NetError::Timeout, "连接超时"),
            (NetError::Decode, "响应解析失败"),
            (NetError::RefreshFailed, "登录状态已失效，请重新登录"),
            (NetError::Aborted, "已取消"),
            (NetError::Busy, "请求队列繁忙"),
        ] {
            let mapped = net_to_learn(net_err.clone());
            assert_eq!(
                mapped,
                LearnError::Internal(String::from(want)),
                "{net_err:?} 应落 Internal({want})"
            );
        }
        // 补充口径：UnknownEntity（sync 域专用；learn 实体未注册同步名单，T-LEARN-06）
        // → Validation
        assert_eq!(
            net_to_learn(NetError::UnknownEntity),
            LearnError::Validation(String::from("同步实体无法识别"))
        );
    }

    /// user_message = Display（UI 直接展示，不解析内部结构）。
    #[test]
    fn user_message_is_display_text() {
        assert_eq!(
            LearnError::NotFound(String::from("卡组不存在")).user_message(),
            "资源不存在: 卡组不存在"
        );
        assert_eq!(
            LearnError::RateLimited {
                retry_after_secs: Some(3)
            }
            .user_message(),
            "请求过于频繁，请稍后重试"
        );
        assert_eq!(
            LearnError::Internal(String::from("无法连接服务端")).user_message(),
            "无法连接服务端"
        );
    }

    /// connect 的 URL 归一（B-11：补 scheme + 47850 默认端口、去尾斜杠）。
    #[tokio::test]
    async fn connect_normalizes_base_url() {
        let client = LearnClient::connect("192.168.1.10").await.expect("connect");
        assert_eq!(client.base_url().as_str(), "http://192.168.1.10:47850/");
        let tls = LearnClient::connect("https://nas.example/")
            .await
            .expect("connect");
        assert_eq!(tls.base_url().as_str(), "https://nas.example/");
        let custom = LearnClient::connect("  http://10.0.0.5:8080 ")
            .await
            .expect("connect");
        assert_eq!(custom.base_url().as_str(), "http://10.0.0.5:8080/");
    }

    /// connect 对非法/空输入报 Validation（不静默回落默认地址）。
    #[tokio::test]
    async fn connect_rejects_garbage_with_validation() {
        for bad in ["   ", ":::", "http://"] {
            // ApiClient 无 Debug（reqwest 客户端句柄），用 err() 取错不要求 Ok 型 Debug
            let err = LearnClient::connect(bad).await.err().expect("坏地址应报错");
            assert!(
                matches!(err, LearnError::Validation(ref m) if m.contains("无法解析")),
                "{bad:?} → {err:?}"
            );
        }
    }

    /// connect_with_tokens 与 connect 同一装配，且共享入参令牌库（批次 RT-11：
    /// app LearnBridge 经本构造注入登录会话令牌库，D-C-01）。
    #[tokio::test]
    async fn connect_with_tokens_shares_store() {
        let shared = Arc::new(TokenStore::new());
        let client = LearnClient::connect_with_tokens("192.168.1.10", Arc::clone(&shared))
            .await
            .expect("connect_with_tokens");
        // tokens() 句柄与入参同一分配（共享登录会话快照源）。
        assert!(Arc::ptr_eq(&client.tokens(), &shared));
        assert_eq!(client.base_url().as_str(), "http://192.168.1.10:47850/");
        // connect 仍自建独立库（默认路径与共享路径共用装配）。
        let solo = LearnClient::connect("192.168.1.10").await.expect("connect");
        assert!(!Arc::ptr_eq(&solo.tokens(), &shared), "connect 自建新库");
    }

    /// 请求选项助手组装的 opts 形态（method/path/queue/auth/body/query；learn 五动词面，
    /// 零 raw/stream 形态）。
    #[test]
    fn request_opts_helpers_shape() {
        let o = get_opts("/api/learn/decks", Queue::Interactive);
        assert_eq!(o.method.as_str(), "GET");
        assert_eq!(o.path, "/api/learn/decks");
        assert_eq!(o.queue, Queue::Interactive);
        assert_eq!(o.auth, AuthMode::Bearer, "默认 Bearer（net 自动注入）");
        assert!(o.body.is_none() && o.raw_body.is_none() && o.query.is_empty() && !o.stream);

        // 盘点 §3：review/stats 无客户端可控游标（limit 50/days 7 服务端硬编码）——
        // 调用方若透传筛选参数，client 层只按传入序拼 query 不识语义
        let o = get_query_opts("/api/learn/stats", &[("days", "7")], Queue::Interactive);
        assert_eq!(o.method.as_str(), "GET");
        assert_eq!(
            o.query,
            vec![(String::from("days"), String::from("7"))],
            "query 按传入序拼接（编码在 net build_url 才发生）"
        );

        let o = post_json_opts(
            "/api/learn/decks",
            &serde_json::json!({"name": "英语"}),
            Queue::Interactive,
        )
        .expect("post opts");
        assert_eq!(o.method.as_str(), "POST");
        assert_eq!(o.queue, Queue::Interactive);
        assert_eq!(
            o.body
                .as_ref()
                .and_then(|b| b.get("name"))
                .and_then(|t| t.as_str()),
            Some("英语")
        );

        let o = put_json_opts(
            "/api/learn/cards/{id}",
            &serde_json::json!({"front": "apple", "back": "苹果"}),
            Queue::Interactive,
        )
        .expect("put opts");
        assert_eq!(o.method.as_str(), "PUT");
        assert!(o.body.is_some());

        // 唯二双形态 None 路径的 DELETE：decks/{id}、cards/{id}（盘点 §3）
        let o = delete_opts("/api/learn/decks/{id}", Queue::Interactive);
        assert_eq!(o.method.as_str(), "DELETE");
        assert_eq!(o.path, "/api/learn/decks/{id}");
    }

    /// 204 无体回归（learn 在役 DELETE 两条全 204）：mockito 204 空响应（无
    /// content-type，同 music/book 配法）→ `Ok(None)`。钉住 net Host 信封对 204 空体
    /// 落 `Internal("（HTTP 204）")` 后本层的回收口径——该兜底分支若被删，本测试转红。
    /// 合成路径 `/api/learn/_probe-delete`（不指涉契约路由，仅测动词面信封行为）。
    #[tokio::test]
    async fn delete_req_204_no_content_maps_none() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("DELETE", "/api/learn/_probe-delete")
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let client = LearnClient::connect(server.url().as_str())
            .await
            .expect("client");
        seed_tokens(&client).await;
        let out: Option<serde_json::Value> = client
            .delete_req("/api/learn/_probe-delete", Queue::Interactive)
            .await
            .expect("204 无体应映射 Ok(None)，非 Err");
        assert!(out.is_none());
        m.assert_async().await;
    }

    /// D31 回归（Host DELETE 传输层 Decode 不得假成功）：`settle_delete` 纯函数
    /// 直击——`Err(NetError::Decode)`（net `map_send_error` 的 `e.is_decode()`，
    /// 响应体截断/分块非法、**状态码不可见**）必须透传为 `Err`，禁回收 Ok(None)
    /// （否则服务端 5xx 的响应体读失败被粉饰为删除成功）。Null/204 两路径的
    /// Ok(None) 回收口径同测不变式。
    #[test]
    fn settle_delete_transport_decode_surfaces_error() {
        let decode: Result<Option<serde_json::Value>, LearnError> =
            settle_delete(Err(NetError::Decode));
        assert!(
            decode.is_err(),
            "传输层 Decode 状态码不可见，必须按真错误透传（禁 Ok(None) 假成功）"
        );
        assert!(
            settle_delete::<serde_json::Value>(Ok(serde_json::Value::Null))
                .unwrap()
                .is_none()
        );
        let internal_204: Result<Option<serde_json::Value>, LearnError> =
            settle_delete(Err(NetError::Internal(String::from("（HTTP 204）"))));
        assert!(internal_204.unwrap().is_none());
    }

    /// 测试装置：TokenStore 播种 access/refresh + UserInfo（Bearer 注入前置，
    /// mockito 不校验令牌值）。
    async fn seed_tokens(client: &LearnClient) {
        client
            .tokens()
            .apply(
                String::from("at-test"),
                Some(String::from("rt-test")),
                3600,
                Some(UserInfo {
                    user_id: String::from("u1"),
                    username: String::from("tester"),
                    ..Default::default()
                }),
            )
            .await;
    }
}
