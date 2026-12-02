//! client（M3-b：media-client-worker 施工）：media 域 AuthAdapter（Raw 信封门面）
//! + auth（login/pair）+ discovery（服务端候选管理薄化层）。范本 lobby client/mod.rs。
//!
//! 铁律 B1/B3：域禁 import reqwest/mdns-sd/tungstenite/libmpv/async-std；一切 HTTP
//! 经 `hermitix_net::ApiClient`（双信封解析 / 401 单飞刷新 / 四队列限流）。
//!
//! 契约锚点：
//! - 04 §2.1 双信封：media 本域（/api/media*）与 /api/discover 走 **Raw 平铺**，
//!   其余（auth 兼容组等，04 §3.1）走 **Host 信封**——判定由
//!   `net::envelope_for_path` 按 path 自动完成，本层不手动判（盘点 D-MEDIA-06）。
//! - 04 §2.5 头规范：Bearer 由 net 从 TokenStore 快照自动注入；mpv proxy_url 直链
//!   场景 AuthMode::QueryToken（player 模块经 `api()` 逃逸口使用，本门面不内置）。
//! - 04 §3.1 auth 路由表：login/pair 为公开端点（AuthMode::None + Auth 队列串行化）。
//! - 盘点 D-MEDIA-04 分页双轨：/api/media 走 page+size，playback history 走 limit；
//!   **client 层不认识分页语义**，page/size/limit 由调用方经 params 传入（只拼 query）。
//! - 盘点 MEDIA-22：upload = query 传参（object_key/title/content_type）+ raw
//!   octet-stream body（非 multipart）→ 本门面 post_raw/post_raw_query 承接。
//! - 04 §3.2 pair TTL 60s：410=HTTP GONE，net_to_media 归一 Validation，重建配对
//!   由上层轮询状态机处理（auth.rs pair_poll 无状态）。
//! - 登录态：一切经 TokenStore（net ApiClient 内部 401 单飞 refresh），不建第二套缓存。

pub mod auth;
pub mod discovery;

use std::sync::Arc;

use serde::Serialize;
use thiserror::Error;
use url::Url;

use hermitix_net::{
    discovery as net_discovery, ApiClient, DomainLimiter, NetError, Queue, RequestOpts, TokenStore,
};

/// media 域统一错误（04 §2.2 错误码表 → 域层变体；上层只 match 本枚举，
/// `user_message` 供 UI 直接展示，不解析 HTTP 细节）。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MediaError {
    /// 404 资源不存在：空态提示。
    #[error("资源不存在: {0}")]
    NotFound(String),
    /// 409 冲突：刷新重试。
    #[error("操作冲突: {0}")]
    Conflict(String),
    /// 400/422 参数错误：表单级，透传服务端 message。
    #[error("参数错误: {0}")]
    Validation(String),
    /// 401 双路（Raw=HTTP 401；Host=code="UNAUTHORIZED"）：登录态失效。
    #[error("未认证或登录已过期")]
    Unauthorized,
    /// 403 无权限/分级拦截：提示不重试。
    #[error("无权限执行该操作")]
    Forbidden,
    /// 429 限流：保留 Retry-After 秒数（None=指数退避，04 §2.3）。
    #[error("请求过于频繁，请稍后重试")]
    RateLimited { retry_after_secs: Option<u64> },
    /// 502 外部依赖失败（刮削/代理）：降级提示；service=相关服务名（net 未细分→空串）。
    #[error("外部依赖失败: {message}")]
    External { service: String, message: String },
    /// 500 / 传输层 / 客户端内部：兜底提示（文案即 Display，见各变体构造点）。
    #[error("{0}")]
    Internal(String),
}

impl MediaError {
    /// 面向上层 UI 的文案（与 `NetError::user_message` 同口径：Display 即文案）。
    pub fn user_message(&self) -> String {
        self.to_string()
    }
}

/// net 错误 → media 域错误（04 §2.2 分类 → MediaError 变体；派工单冻结构口径）：
/// - `NotFound`/`Conflict`/`Validation(m)` → 同型（net 该两变体不带 message，落规范文案；
///   Validation 透传服务端 message）；
/// - `Unauthorized`/`Forbidden` → 同型；
/// - `RateLimited{retry_after}` → 同型**保留秒数**（退避首选依据，04 §2.3）；
/// - `External` → `External{service:"", message:"外部依赖失败"}`（net 变体无 message 体）；
/// - `Internal(m)` → `Internal(m)`（traceId 上下文已在 net `with_context` 内拼入）；
/// - `Gone`（410，pair TTL 60s，04 §3.2）→ `Validation("配对已过期，请重新发起")`；
/// - `Unreachable`/`Timeout`/`Decode`/`RefreshFailed`/`Aborted`/`Busy` →
///   `Internal("<中文语义>")`（文案 = NetError Display 口径，media auth.rs 旧文案平移）。
///
/// 补充口径（冻结构表未列）：`UnknownEntity`（sync 域专用错，media 无 sync 场景不触发）
/// 归 `Validation("同步实体无法识别")`——与 400 bad_request 分类同类，防误入 Internal。
pub fn net_to_media(e: NetError) -> MediaError {
    match e {
        NetError::NotFound => MediaError::NotFound(String::from("资源不存在")),
        NetError::Conflict => MediaError::Conflict(String::from("操作冲突，请刷新后重试")),
        NetError::Validation(m) => MediaError::Validation(m),
        NetError::Unauthorized => MediaError::Unauthorized,
        NetError::Forbidden => MediaError::Forbidden,
        NetError::RateLimited { retry_after } => MediaError::RateLimited {
            retry_after_secs: retry_after,
        },
        NetError::External => MediaError::External {
            service: String::new(),
            message: String::from("外部依赖失败"),
        },
        NetError::Internal(m) => MediaError::Internal(m),
        NetError::Gone => MediaError::Validation(String::from("配对已过期，请重新发起")),
        NetError::Unreachable => MediaError::Internal(String::from("无法连接服务端")),
        NetError::Timeout => MediaError::Internal(String::from("连接超时")),
        NetError::Decode => MediaError::Internal(String::from("响应解析失败")),
        NetError::RefreshFailed => MediaError::Internal(String::from("登录状态已失效，请重新登录")),
        NetError::Aborted => MediaError::Internal(String::from("已取消")),
        NetError::Busy => MediaError::Internal(String::from("请求队列繁忙")),
        NetError::UnknownEntity => MediaError::Validation(String::from("同步实体无法识别")),
    }
}

/// 信封 data/Raw 顶层 → 域 DTO 反序列化失败（04 §2.1：实体由调用方 DTO 承接）。
/// 归 `Internal("响应解析失败: …")`（与 `NetError::Decode` 同语义，不冒泡 serde 细节）。
fn decode_err(e: serde_json::Error) -> MediaError {
    MediaError::Internal(format!("响应解析失败: {e}"))
}

/// 请求选项快捷构造（B1：域不直依赖 reqwest/http crate；`"GET"` 等字面量经 FromStr
/// 推断 Method 类型，同 lobby 口径）。auth 默认 `Bearer`（net 从 TokenStore 注入）。
fn verb_opts(verb: &str, path: &str, queue: Queue) -> RequestOpts {
    RequestOpts::new(verb.parse().expect("HTTP 方法字面量"), path, queue)
}

/// GET 选项（信封形态由 net::envelope_for_path 按 path 自动判定）。
fn get_opts(path: &str, queue: Queue) -> RequestOpts {
    verb_opts("GET", path, queue)
}

/// GET + query 选项（分页/检索参数由调用方传入，原样拼接不做语义解释）。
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
) -> Result<RequestOpts, MediaError> {
    let payload = serde_json::to_value(body)
        .map_err(|e| MediaError::Internal(format!("请求体序列化失败: {e}")))?;
    Ok(verb_opts("POST", path, queue).body(payload))
}

/// PUT JSON 体选项（同 post_json_opts）。
fn put_json_opts<B: Serialize>(
    path: &str,
    body: &B,
    queue: Queue,
) -> Result<RequestOpts, MediaError> {
    let payload = serde_json::to_value(body)
        .map_err(|e| MediaError::Internal(format!("请求体序列化失败: {e}")))?;
    Ok(verb_opts("PUT", path, queue).body(payload))
}

/// POST 裸字节体选项（上传链路 MEDIA-22：raw octet-stream，非 multipart）。
fn post_raw_opts(path: &str, bytes: Vec<u8>, content_type: &str, queue: Queue) -> RequestOpts {
    verb_opts("POST", path, queue).raw_body(bytes, content_type)
}

/// POST 裸字节体 + query 选项（object_key/title/content_type 走 query，见 MEDIA-22）。
fn post_raw_query_opts(
    path: &str,
    params: &[(&str, &str)],
    bytes: Vec<u8>,
    content_type: &str,
    queue: Queue,
) -> RequestOpts {
    let mut opts = verb_opts("POST", path, queue);
    for &(key, value) in params {
        opts = opts.query(key, value);
    }
    opts.raw_body(bytes, content_type)
}

/// DELETE 选项（有无响应体由服务端端点决定，见 `delete_req`）。
fn delete_opts(path: &str, queue: Queue) -> RequestOpts {
    verb_opts("DELETE", path, queue)
}

/// media 域服务端客户端（net 收敛态）：内部持 `ApiClient`（+ TokenStore + DomainLimiter），
/// 双信封解析 / 401 单飞刷新 / 四队列限流全部由 net 执行器负责（04 §6.1/§6.2/§6.5）。
/// 字段私有；透传逃逸口见 `api()`（player 的 proxy_url/stream 场景）。
pub struct MediaClient {
    api: ApiClient,
    tokens: Arc<TokenStore>,
}

impl MediaClient {
    /// 构造（范本 lobby AuthAdapter::new）：地址经 `net::discovery::normalize_base_url`
    /// 补 scheme 与 B-11 默认端口 47850、去尾斜杠；**非法输入报 Validation**（不静默
    /// 回落默认地址）。TokenStore::new + DomainLimiter::new + ApiClient::new 装配。
    pub async fn connect(base_url: &str) -> Result<Self, MediaError> {
        // 自建令牌库的默认路径委托共享构造（批次 C-1：与 connect_with_tokens 同一装配）。
        Self::connect_with_tokens(base_url, Arc::new(TokenStore::new())).await
    }

    /// 以**既有令牌库**构造（批次 C-1：登录会话共享——app 的 MediaBridge 把 lobby
    /// `AuthAdapter::tokens()` 的 `Arc<TokenStore>` 传入，media 域请求与登录会话
    /// 共用同一快照源；net 401 单飞刷新对两个 ApiClient 同源生效）。
    /// 每客户端仍持独立 `DomainLimiter`（限流器按域实例隔离，令牌才是会话共享面）。
    pub async fn connect_with_tokens(
        base_url: &str,
        tokens: Arc<TokenStore>,
    ) -> Result<Self, MediaError> {
        let normalized = net_discovery::normalize_base_url(base_url)
            .ok_or_else(|| MediaError::Validation(format!("服务端地址无法解析: {base_url}")))?;
        // Url 构造经 FromStr 推断（`use url::Url` 仅为冻结构 base_url()->&Url
        // 签名所需；url 依赖由主理人预置补入 63729f5，R2 域白名单内）。normalize 已
        // 保证可解析，parse 失败只可能是极端竞态，按 Validation 归一口径。
        let url = normalized
            .parse()
            .map_err(|_| MediaError::Validation(format!("服务端地址无法解析: {normalized}")))?;
        let api = ApiClient::new(url, Arc::clone(&tokens), Arc::new(DomainLimiter::new()));
        Ok(MediaClient { api, tokens })
    }

    /// 逃逸口：透传 `RequestOpts` 给 net 执行器（stream/proxy_url/QueryToken 等
    /// 门面未覆盖的场景由调用方自行组装 opts）。
    pub fn api(&self) -> &ApiClient {
        &self.api
    }

    /// 令牌库句柄（net 401 单飞与媒体 proxy_url 取 token 共用同一快照源）。
    pub fn tokens(&self) -> Arc<TokenStore> {
        Arc::clone(&self.tokens)
    }

    /// 规范化后的 base_url（connect 归一结果；mpv proxy_url/候选切换展示用）。
    pub fn base_url(&self) -> &Url {
        self.api.base_url()
    }

    /// 通用 GET（默认 Bearer；Raw 平铺/Host 信封由 net 按 path 自动判定）。
    /// 读侧 T 反序列化的是 Raw 顶层实体对象（如 `{id,…}`/分页信封全量），DTO 由
    /// 调用方（lib worker 等）自备 serde。
    pub async fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        queue: Queue,
    ) -> Result<T, MediaError> {
        let data = self
            .api
            .request(get_opts(path, queue))
            .await
            .map_err(net_to_media)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 GET + query（分页/检索参数原样拼接；不认识 page/size/limit 语义）。
    pub async fn get_query<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        queue: Queue,
    ) -> Result<T, MediaError> {
        let data = self
            .api
            .request(get_query_opts(path, params, queue))
            .await
            .map_err(net_to_media)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 POST（JSON 体；201 Raw 平铺回实体或 Host data 均直接反序列化）。
    pub async fn post_json<T: serde::de::DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
        queue: Queue,
    ) -> Result<T, MediaError> {
        let opts = post_json_opts(path, body, queue)?;
        let data = self.api.request(opts).await.map_err(net_to_media)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 PUT（JSON 体）。
    pub async fn put_json<T: serde::de::DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
        queue: Queue,
    ) -> Result<T, MediaError> {
        let opts = put_json_opts(path, body, queue)?;
        let data = self.api.request(opts).await.map_err(net_to_media)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// POST 裸字节体（上传链路：文件字节 + content_type，query 传参另见
    /// `post_raw_query`；契约 MEDIA-22）。
    pub async fn post_raw<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        bytes: Vec<u8>,
        content_type: &str,
        queue: Queue,
    ) -> Result<T, MediaError> {
        let data = self
            .api
            .request(post_raw_opts(path, bytes, content_type, queue))
            .await
            .map_err(net_to_media)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// POST 裸字节体 + query 传参（object_key/title/content_type → query，body 为
    /// 文件裸字节；契约 MEDIA-22，201 Raw 平铺回 MediaItem 实体）。
    pub async fn post_raw_query<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        bytes: Vec<u8>,
        content_type: &str,
        queue: Queue,
    ) -> Result<T, MediaError> {
        let data = self
            .api
            .request(post_raw_query_opts(
                path,
                params,
                bytes,
                content_type,
                queue,
            ))
            .await
            .map_err(net_to_media)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// DELETE（04 §4.1 双形态：`/api/categories/{id}` 实测 **204 无体**（MEDIA-33），
    /// `/api/media/{id}` 删成功回 `{status:deleted,…}` 实体）：
    /// 有体 → `Ok(Some(T))`；无体 → `Ok(None)`。
    ///
    /// 注（G1 已闭环）：net `parse_raw_envelope` 对空 2xx 体现在返回 `Value::Null`
    /// （主理人集成期修复 + `test_envelope::media_delete_204_empty_body_resolves_null`
    /// 回归钉住），`Ok(data) if data.is_null()` 即 204/categories 无体路径；
    /// `Err(NetError::Decode)` 兜底保留，但只覆盖「非空却非法 JSON」的真解码失败
    /// ——Raw 信封该 Decode 恒在 `parse_raw_envelope` 2xx 分支内（状态码已确认），
    /// 与 Host 信封域「Decode 只能来自传输层、状态码不可见故只透传」语义相反，
    /// 勿跨域照抄（learn/music/book/vision 的 DELETE 收口均已按此收敛，D31）。
    pub async fn delete_req<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        queue: Queue,
    ) -> Result<Option<T>, MediaError> {
        match self.api.request(delete_opts(path, queue)).await {
            Ok(data) if data.is_null() => Ok(None),
            Ok(data) => serde_json::from_value(data).map(Some).map_err(decode_err),
            Err(NetError::Decode) => Ok(None),
            Err(e) => Err(net_to_media(e)),
        }
    }

    /// 预签名直传 PUT（04 §4.1 media upload-url 回包 `url`；S3 对象存储直传）。
    /// 透传 net `ApiClient::put_presigned`（不经信封/鉴权/限流，URL 自带权限时效）。
    pub async fn put_presigned(
        &self,
        url: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<(), MediaError> {
        self.api
            .put_presigned(url, bytes, content_type)
            .await
            .map_err(net_to_media)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // 仅测试断言之用（默认 auth 形态断言）：生产构建不经此路径。
    use hermitix_net::AuthMode;

    /// net_to_media 全变体映射表（04 §2.2 分类 → MediaError；实测枚举逐变体断言）。
    #[test]
    fn net_error_maps_full_variant_table() {
        assert_eq!(
            net_to_media(NetError::NotFound),
            MediaError::NotFound(String::from("资源不存在"))
        );
        assert_eq!(
            net_to_media(NetError::Conflict),
            MediaError::Conflict(String::from("操作冲突，请刷新后重试"))
        );
        assert_eq!(
            net_to_media(NetError::Validation(String::from("标题不能为空"))),
            MediaError::Validation(String::from("标题不能为空"))
        );
        assert_eq!(
            net_to_media(NetError::Unauthorized),
            MediaError::Unauthorized
        );
        assert_eq!(net_to_media(NetError::Forbidden), MediaError::Forbidden);
        assert_eq!(
            net_to_media(NetError::RateLimited {
                retry_after: Some(9)
            }),
            MediaError::RateLimited {
                retry_after_secs: Some(9)
            }
        );
        assert_eq!(
            net_to_media(NetError::RateLimited { retry_after: None }),
            MediaError::RateLimited {
                retry_after_secs: None
            }
        );
        // 429 秒数必须保留（Retry-After 退避首选依据，04 §2.3）
        let ext = net_to_media(NetError::External);
        assert_eq!(
            ext,
            MediaError::External {
                service: String::new(),
                message: String::from("外部依赖失败")
            }
        );
        assert_eq!(
            net_to_media(NetError::Internal(String::from("boom（traceId t1）"))),
            MediaError::Internal(String::from("boom（traceId t1）"))
        );
        // pair TTL 60s（04 §3.2）：410 → Validation「配对已过期」
        assert_eq!(
            net_to_media(NetError::Gone),
            MediaError::Validation(String::from("配对已过期，请重新发起"))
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
            let mapped = net_to_media(net_err.clone());
            assert_eq!(
                mapped,
                MediaError::Internal(String::from(want)),
                "{net_err:?} 应落 Internal({want})"
            );
        }
        // 补充口径：UnknownEntity（sync 域专用）→ Validation
        assert_eq!(
            net_to_media(NetError::UnknownEntity),
            MediaError::Validation(String::from("同步实体无法识别"))
        );
    }

    /// user_message = Display（UI 直接展示，不解析内部结构）。
    #[test]
    fn user_message_is_display_text() {
        assert_eq!(
            MediaError::NotFound(String::from("媒体不存在")).user_message(),
            "资源不存在: 媒体不存在"
        );
        assert_eq!(
            MediaError::RateLimited {
                retry_after_secs: Some(3)
            }
            .user_message(),
            "请求过于频繁，请稍后重试"
        );
        assert_eq!(
            MediaError::Internal(String::from("无法连接服务端")).user_message(),
            "无法连接服务端"
        );
    }

    /// connect 的 URL 归一（B-11：补 scheme + 47850 默认端口、去尾斜杠）。
    #[tokio::test]
    async fn connect_normalizes_base_url() {
        let client = MediaClient::connect("192.168.1.10").await.expect("connect");
        assert_eq!(client.base_url().as_str(), "http://192.168.1.10:47850/");
        let tls = MediaClient::connect("https://nas.example/")
            .await
            .expect("connect");
        assert_eq!(tls.base_url().as_str(), "https://nas.example/");
        let custom = MediaClient::connect("  http://10.0.0.5:8080 ")
            .await
            .expect("connect");
        assert_eq!(custom.base_url().as_str(), "http://10.0.0.5:8080/");
    }

    /// connect_with_tokens 与 connect 同一装配，且共享入参令牌库（批次 C-1）。
    #[tokio::test]
    async fn connect_with_tokens_shares_store() {
        let shared = Arc::new(TokenStore::new());
        let client = MediaClient::connect_with_tokens("192.168.1.10", Arc::clone(&shared))
            .await
            .expect("connect_with_tokens");
        // tokens() 句柄与入参同一分配（共享登录会话快照源）。
        assert!(Arc::ptr_eq(&client.tokens(), &shared));
        assert_eq!(client.base_url().as_str(), "http://192.168.1.10:47850/");
        // connect 仍自建独立库（默认路径与共享路径共用装配）。
        let solo = MediaClient::connect("192.168.1.10").await.expect("connect");
        assert!(!Arc::ptr_eq(&solo.tokens(), &shared), "connect 自建新库");
    }

    /// connect 对非法/空输入报 Validation（不静默回落默认地址）。
    #[tokio::test]
    async fn connect_rejects_garbage_with_validation() {
        for bad in ["   ", ":::", "http://"] {
            // ApiClient 无 Debug（reqwest 客户端句柄），用 err()+expect 取错不要求 Ok 型 Debug
            let err = MediaClient::connect(bad).await.err().expect("坏地址应报错");
            assert!(
                matches!(err, MediaError::Validation(ref m) if m.contains("无法解析")),
                "{bad:?} → {err:?}"
            );
        }
    }

    /// 请求选项助手组装的 opts 形态（method/path/queue/auth/body/query/raw_body）。
    #[test]
    fn request_opts_helpers_shape() {
        let o = get_opts("/api/media", Queue::Interactive);
        assert_eq!(o.method.as_str(), "GET");
        assert_eq!(o.path, "/api/media");
        assert_eq!(o.queue, Queue::Interactive);
        assert_eq!(o.auth, AuthMode::Bearer, "默认 Bearer（net 自动注入）");
        assert!(o.body.is_none() && o.raw_body.is_none() && o.query.is_empty() && !o.stream);

        let o = get_query_opts(
            "/api/media",
            &[("page", "2"), ("size", "50")],
            Queue::Interactive,
        );
        assert_eq!(o.method.as_str(), "GET");
        assert_eq!(
            o.query,
            vec![
                (String::from("page"), String::from("2")),
                (String::from("size"), String::from("50")),
            ],
            "query 按传入序拼接（编码在 net build_url 才发生）"
        );

        let o = post_json_opts(
            "/api/media",
            &serde_json::json!({"title": "x"}),
            Queue::Interactive,
        )
        .expect("post opts");
        assert_eq!(o.method.as_str(), "POST");
        assert_eq!(o.queue, Queue::Interactive);
        assert_eq!(
            o.body
                .as_ref()
                .and_then(|b| b.get("title"))
                .and_then(|t| t.as_str()),
            Some("x")
        );

        let o = put_json_opts(
            "/api/media/{id}",
            &serde_json::json!({"title": "y"}),
            Queue::Interactive,
        )
        .expect("put opts");
        assert_eq!(o.method.as_str(), "PUT");
        assert!(o.body.is_some());

        let o = post_raw_opts(
            "/api/media/upload",
            vec![1, 2, 3],
            "application/octet-stream",
            Queue::Background,
        );
        assert_eq!(o.method.as_str(), "POST");
        assert_eq!(o.queue, Queue::Background);
        let raw = o.raw_body.as_ref().expect("raw body 应已设置");
        match raw {
            hermitix_net::RawBody::Bytes {
                bytes,
                content_type,
            } => {
                assert_eq!(bytes, &vec![1u8, 2, 3]);
                assert_eq!(content_type, "application/octet-stream");
            }
            hermitix_net::RawBody::File { .. } => panic!("post_raw_opts 应产 Bytes 变体"),
        }
        assert!(o.body.is_none(), "raw 场景无 JSON body");

        // MEDIA-22：object_key/title/content_type 走 query + 裸字节 body
        let o = post_raw_query_opts(
            "/api/media/upload",
            &[
                ("object_key", "media/a b.mp4"),
                ("title", " Wonders "),
                ("content_type", "video/mp4"),
            ],
            vec![9],
            "application/octet-stream",
            Queue::Background,
        );
        assert_eq!(o.query.len(), 3);
        assert_eq!(o.query[0].0, "object_key");
        assert_eq!(o.query[0].1, "media/a b.mp4", "值原样保留（未预编码）");
        match o.raw_body.as_ref().expect("raw body 应已设置") {
            hermitix_net::RawBody::Bytes { bytes, .. } => {
                assert_eq!(bytes, &vec![9u8]);
            }
            hermitix_net::RawBody::File { .. } => panic!("post_raw_query_opts 应产 Bytes 变体"),
        }

        let o = delete_opts("/api/categories/{id}", Queue::Interactive);
        assert_eq!(o.method.as_str(), "DELETE");
        assert_eq!(o.path, "/api/categories/{id}");
    }
}
