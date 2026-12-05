//! client（M4-b：vision-client-worker 施工）：vision 域客户端门面（net 收敛态）
//! = 通用动词组 + stream_get 裸字节拉流 + auth（login/pair）+ discovery（候选薄化层）。
//! 范本 media M3-b client/mod.rs（HEAD 07d3fcc）。
//!
//! 铁律 B1/B3：域禁 import reqwest/mdns-sd/tungstenite/libmpv/async-std；一切 HTTP
//! 经 `hermitix_net::ApiClient`（双信封解析 / 401 单飞刷新 / 四队列限流）；禁建第二套
//! 下载引擎（缩略图/原图 presign URL 的字节拉取归 M4-c 业务层走 net::download）。
//!
//! 契约锚点（事实来源=docs/需求文档/领域细分/图片领域/契约盘点.md，45 路由实测）：
//! - 信封：45 路由 44 条 Host 宿主信封 `{code,message,data,traceId}`（成功 code="ok"；
//!   错误码大写枚举 BAD_REQUEST 400/UNAUTHORIZED 401/FORBIDDEN 403/NOT_FOUND 404/
//!   CONFLICT 409/VALIDATION 422/EXTERNAL 502/INTERNAL 500）；唯 `GET /api/vision/
//!   photo/{id}/original` raw octet-stream（VISION-05，`raw()` 绕过信封、不参与 JSON
//!   信封解析）→ 本门面 `stream_get` 承接。net `envelope_for_path` 已按域判定
//!   （/api/vision/* 默认 Host，net client.rs 单测钉死），本层不手动判信封。
//! - 分页（T-VIS-01/03）：photos GET = `limit`（clamp 1..500 默认 60）+ `offset`
//!   （默认 0），响应无 total（04 卷 page/size/total 记载作废）；client 层不认识
//!   分页语义，参数由调用方经 params 传入只拼 query（同 media D-MEDIA-04 双轨纪律）。
//! - 上传（VIS-36/VIS-03）：POST /api/vision/upload = raw octet-stream body + query
//!   `filename`（必填）/`galleryId?`（**非 multipart**，04 §4.2 记载作废）；上限 50MB、
//!   扩展名白名单 9 种、sha256 同图库幂等去重；回 Photo 实体 200。
//! - thumb 链路：photo/{id}/thumb 回 presign JSON `{photoId,thumb,url,expiresInSeconds}`
//!   （TTL 900s，**非二进制**）；缩略图/原图字节拉取由 M4-c 业务层拿 presign URL 走
//!   net::download::DownloadEngine——本门面**无 presign PUT 场景**（上传为直连
//!   raw POST，零消费点故不建 put_presigned）。
//! - DELETE 双形态（盘点 §3 逐条核对）：204 无体 5 条（albums/{id}、albums/{id}/photos/
//!   {photoId}、categories/{id}、categories/{id}/photos/{photoId}、annotation/{id}）；
//!   有体回包：photo DELETE→`{deleted:true}`（D-VIS-01 硬删）、tag DELETE→
//!   `{deleted:tagId}`、gallery DELETE→`{deleted:id,filesDeleted:bool}`（D-VIS-02）、
//!   物理 category DELETE→`{deleted:cid}`、gallery member DELETE→`{removed:member}`、
//!   photo/tag 解绑→List<Tag>（解绑后剩余标签，非 204）。delete_req 只做通用承接，
//!   具体语义归 M4-c 业务层；gallery DELETE 的 deleteFiles 走 query 通道
//!   （服务端 queryParams 实证）→ `delete_req_query` 变体（双形态分支逐字复用）。
//! - 授权列：Bearer 或 ?token（角色后缀 owner/editor/viewer 属服务端鉴权细节，
//!   客户端不解析角色）；net inject_auth 只认 Bearer/QueryToken/None 三态。
//! - 登录态：一切经 TokenStore（net ApiClient 内部 401 单飞 refresh），不建第二套缓存；
//!   auth（login/pair）复用全域 /api/auth/* 路由（04 §3.1，Host 信封），vision 自身
//!   45 路由无 auth 端点。

pub mod auth;
pub mod discovery;

use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use thiserror::Error;
use url::Url;

use hermitix_net::{
    discovery as net_discovery, ApiClient, DomainLimiter, NetError, Queue, RequestOpts, TokenStore,
};

/// vision 域统一错误（盘点 §1 错误码表 → 域层变体；上层只 match 本枚举，
/// `user_message` 供 UI 直接展示，不解析 HTTP 细节）。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum VisionError {
    /// 404 资源不存在：空态提示。
    #[error("资源不存在: {0}")]
    NotFound(String),
    /// 409 冲突：刷新重试（如 gallery/相册同名唯一约束）。
    #[error("操作冲突: {0}")]
    Conflict(String),
    /// 400/422 参数错误：表单级，透传服务端 message。
    #[error("参数错误: {0}")]
    Validation(String),
    /// 401 双路（Host=HTTP 401 或 code="UNAUTHORIZED"）：登录态失效。
    #[error("未认证或登录已过期")]
    Unauthorized,
    /// 403 无权限/角色不足（owner/editor/viewer 隔离）：提示不重试。
    #[error("无权限执行该操作")]
    Forbidden,
    /// 429 限流：保留 Retry-After 秒数（None=指数退避，04 §2.3）。
    #[error("请求过于频繁，请稍后重试")]
    RateLimited { retry_after_secs: Option<u64> },
    /// 502 外部依赖失败（对象存储降级：原图导出/convert/category 迁移）：降级提示。
    #[error("外部依赖失败: {message}")]
    External { service: String, message: String },
    /// 500 / 传输层 / 客户端内部：兜底提示（文案即 Display，见各变体构造点）。
    #[error("{0}")]
    Internal(String),
}

impl VisionError {
    /// 面向上层 UI 的文案（与 `NetError::user_message` 同口径：Display 即文案）。
    pub fn user_message(&self) -> String {
        self.to_string()
    }
}

/// net 错误 → vision 域错误（盘点 §1 错误码表分类 → VisionError 变体；派工单冻结构口径）：
/// - `NotFound`/`Conflict`/`Validation(m)` → 同型（net 该两变体不带 message，落规范文案；
///   Validation 透传服务端 message）；
/// - `Unauthorized`/`Forbidden` → 同型；
/// - `RateLimited{retry_after}` → 同型**保留秒数**（退避首选依据，04 §2.3）；
/// - `External` → `External{service:"", message:"外部依赖失败"}`（net 变体无 message 体；
///   vision EXTERNAL 502 主要命中对象存储降级场景）；
/// - `Internal(m)` → `Internal(m)`（traceId 上下文已在 net `with_context` 内拼入）；
/// - `Gone`（410，pair TTL 60s，04 §3.2）→ `Validation("配对已过期，请重新发起")`；
/// - `Unreachable`/`Timeout`/`Decode`/`RefreshFailed`/`Aborted`/`Busy` →
///   `Internal("<中文语义>")`（文案 = NetError Display 口径）。
///
/// 补充口径（冻结构表未列）：`UnknownEntity`（sync 域专用错，vision 无 sync 场景不触发）
/// 归 `Validation("同步实体无法识别")`——与 400 bad_request 分类同类，防误入 Internal。
pub fn net_to_vision(e: NetError) -> VisionError {
    match e {
        NetError::NotFound => VisionError::NotFound(String::from("资源不存在")),
        NetError::Conflict => VisionError::Conflict(String::from("操作冲突，请刷新后重试")),
        NetError::Validation(m) => VisionError::Validation(m),
        NetError::Unauthorized => VisionError::Unauthorized,
        NetError::Forbidden => VisionError::Forbidden,
        NetError::RateLimited { retry_after } => VisionError::RateLimited {
            retry_after_secs: retry_after,
        },
        NetError::External => VisionError::External {
            service: String::new(),
            message: String::from("外部依赖失败"),
        },
        NetError::Internal(m) => VisionError::Internal(m),
        NetError::Gone => VisionError::Validation(String::from("配对已过期，请重新发起")),
        NetError::Unreachable => VisionError::Internal(String::from("无法连接服务端")),
        NetError::Timeout => VisionError::Internal(String::from("连接超时")),
        NetError::Decode => VisionError::Internal(String::from("响应解析失败")),
        NetError::RefreshFailed => {
            VisionError::Internal(String::from("登录状态已失效，请重新登录"))
        }
        NetError::Aborted => VisionError::Internal(String::from("已取消")),
        NetError::Busy => VisionError::Internal(String::from("请求队列繁忙")),
        NetError::UnknownEntity => VisionError::Validation(String::from("同步实体无法识别")),
    }
}

/// 信封 data/Raw 顶层 → 域 DTO 反序列化失败（盘点 §1：实体由调用方 DTO 承接）。
/// 归 `Internal("响应解析失败: …")`（与 `NetError::Decode` 同语义，不冒泡 serde 细节）。
fn decode_err(e: serde_json::Error) -> VisionError {
    VisionError::Internal(format!("响应解析失败: {e}"))
}

/// 请求选项快捷构造（B1：域不直依赖 reqwest/http crate；`"GET"` 等字面量经 FromStr
/// 推断 Method 类型，同 lobby 口径）。auth 默认 `Bearer`（net 从 TokenStore 注入）。
fn verb_opts(verb: &str, path: &str, queue: Queue) -> RequestOpts {
    RequestOpts::new(verb.parse().expect("HTTP 方法字面量"), path, queue)
}

/// GET 选项（信封形态由 net::envelope_for_path 按 path 自动判定：/api/vision/* → Host）。
fn get_opts(path: &str, queue: Queue) -> RequestOpts {
    verb_opts("GET", path, queue)
}

/// GET + query 选项（limit/offset/筛选参数由调用方传入，原样拼接不做语义解释）。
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
) -> Result<RequestOpts, VisionError> {
    let payload = serde_json::to_value(body)
        .map_err(|e| VisionError::Internal(format!("请求体序列化失败: {e}")))?;
    Ok(verb_opts("POST", path, queue).body(payload))
}

/// PUT JSON 体选项（同 post_json_opts）。
fn put_json_opts<B: Serialize>(
    path: &str,
    body: &B,
    queue: Queue,
) -> Result<RequestOpts, VisionError> {
    let payload = serde_json::to_value(body)
        .map_err(|e| VisionError::Internal(format!("请求体序列化失败: {e}")))?;
    Ok(verb_opts("PUT", path, queue).body(payload))
}

/// POST 裸字节体选项（上传链路：文件字节 + content_type，query 传参另见
/// `post_file_query`；契约=盘点 §3 upload 行）。
fn post_raw_opts(path: &str, bytes: Vec<u8>, content_type: &str, queue: Queue) -> RequestOpts {
    verb_opts("POST", path, queue).raw_body(bytes, content_type)
}

/// POST 文件流式体 + query 选项（filename/galleryId 走 query，body 为文件
/// 分块流；契约=盘点 §3 upload 行：raw octet-stream + query filename，非 multipart）。
/// P1-2 大文件上传禁整读堆：体经 net `RawBody::File` 分块流转发，
/// progress=(已送字节, 总字节) 由流消费驱动上报（UI 上传进度帧）。
fn post_file_query_opts(
    path: &str,
    params: &[(&str, &str)],
    file: &Path,
    content_type: &str,
    queue: Queue,
    progress: impl FnMut(u64, u64) + Send + 'static,
) -> RequestOpts {
    let mut opts = verb_opts("POST", path, queue);
    for &(key, value) in params {
        opts = opts.query(key, value);
    }
    opts.raw_file(file, content_type).raw_progress(progress)
}

/// DELETE 选项（有无响应体由服务端端点决定，见 `delete_req` 双形态注释）。
fn delete_opts(path: &str, queue: Queue) -> RequestOpts {
    verb_opts("DELETE", path, queue)
}

/// DELETE + query 选项（gallery DELETE 的 `deleteFiles` 走 query，见 `delete_req_query`；
/// url crate `query_pairs_mut().append_pair` 自动编码，同 post_file_query_opts 范式）。
fn delete_req_query_opts(path: &str, params: &[(&str, &str)], queue: Queue) -> RequestOpts {
    let mut opts = verb_opts("DELETE", path, queue);
    for &(key, value) in params {
        opts = opts.query(key, value);
    }
    opts
}

/// stream_get 选项（VISION-05 裸字节端点专用）：Background 队列 + Bearer（net 从
/// TokenStore 注入）+ stream=true（net request_stream：禁 total 超时、跳过信封解析）。
fn stream_get_opts(path: &str) -> RequestOpts {
    verb_opts("GET", path, Queue::Background)
        .auth(hermitix_net::AuthMode::Bearer)
        .stream(true)
}

/// vision 域服务端客户端（net 收敛态）：内部持 `ApiClient`（+ TokenStore + DomainLimiter），
/// Host 信封解析 / 401 单飞刷新 / 四队列限流全部由 net 执行器负责（04 §6.1/§6.2/§6.5）。
/// 字段私有；透传逃逸口见 `api()`（M4-c 业务层自行组装 opts 的边缘场景）。
pub struct VisionClient {
    api: ApiClient,
    tokens: Arc<TokenStore>,
}

impl VisionClient {
    /// 构造（范本 lobby AuthAdapter::new）：地址经 `net::discovery::normalize_base_url`
    /// 补 scheme 与 B-11 默认端口 47850、去尾斜杠；**非法输入报 Validation**（不静默
    /// 回落默认地址）。TokenStore::new + DomainLimiter::new + ApiClient::new 装配。
    pub async fn connect(base_url: &str) -> Result<Self, VisionError> {
        // 自建令牌库的默认路径委托共享构造（2026-12-05 图片域 app 时间线桥：
        // 与 connect_with_tokens 同一装配，mirror media C-1 范式）。
        Self::connect_with_tokens(base_url, Arc::new(TokenStore::new())).await
    }

    /// 以**既有令牌库**构造（2026-12-05：登录会话共享——app 图片桥把 lobby
    /// AuthAdapter::tokens() 的 Arc<TokenStore> 传入，vision 域请求与登录会话
    /// 共用同一快照源；net 401 单飞刷新对两个 ApiClient 同源生效）。
    /// 每客户端仍持独立 DomainLimiter（限流器按域实例隔离，令牌才是会话共享面）。
    pub async fn connect_with_tokens(
        base_url: &str,
        tokens: Arc<TokenStore>,
    ) -> Result<Self, VisionError> {
        let normalized = net_discovery::normalize_base_url(base_url)
            .ok_or_else(|| VisionError::Validation(format!("服务端地址无法解析: {base_url}")))?;
        // Url 构造经 FromStr 推断（url 依赖 M4-b 随 client 层补入，R2 域白名单内）。
        // normalize 已保证可解析，parse 失败只可能是极端竞态，按 Validation 归一口径。
        let url = normalized
            .parse()
            .map_err(|_| VisionError::Validation(format!("服务端地址无法解析: {normalized}")))?;
        let api = ApiClient::new(url, Arc::clone(&tokens), Arc::new(DomainLimiter::new()));
        Ok(VisionClient { api, tokens })
    }

    /// 逃逸口：透传 `RequestOpts` 给 net 执行器（stream/QueryToken 等门面未覆盖的
    /// 场景由调用方自行组装 opts）。
    pub fn api(&self) -> &ApiClient {
        &self.api
    }

    /// 令牌库句柄（net 401 单飞与 M4-c 直链 ?token 场景共用同一快照源）。
    pub fn tokens(&self) -> Arc<TokenStore> {
        Arc::clone(&self.tokens)
    }

    /// 规范化后的 base_url（connect 归一结果；候选切换展示用）。
    pub fn base_url(&self) -> &Url {
        self.api.base_url()
    }

    /// 通用 GET（默认 Bearer；/api/vision/* 一律 Host 信封由 net 自动判定）。
    /// 读侧 T 反序列化的是 Host data 实体（如 Photo/Album/List<Tag>），DTO 由
    /// 调用方（M4-c 业务层）自备 serde（实体 camelCase 平铺）。
    pub async fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        queue: Queue,
    ) -> Result<T, VisionError> {
        let data = self
            .api
            .request(get_opts(path, queue))
            .await
            .map_err(net_to_vision)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 GET + query（limit/offset/筛选参数原样拼接；不认识分页语义，T-VIS-03）。
    pub async fn get_query<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        queue: Queue,
    ) -> Result<T, VisionError> {
        let data = self
            .api
            .request(get_query_opts(path, params, queue))
            .await
            .map_err(net_to_vision)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 POST（JSON 体；如 scan/convert/move/成员 upsert 等带 body 的端点）。
    pub async fn post_json<T: serde::de::DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
        queue: Queue,
    ) -> Result<T, VisionError> {
        let opts = post_json_opts(path, body, queue)?;
        let data = self.api.request(opts).await.map_err(net_to_vision)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 PUT（JSON 体；如 albums/{id} rename / categories/{id} / annotation/{id} 改 body）。
    pub async fn put_json<T: serde::de::DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
        queue: Queue,
    ) -> Result<T, VisionError> {
        let opts = put_json_opts(path, body, queue)?;
        let data = self.api.request(opts).await.map_err(net_to_vision)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// POST 裸字节体（上传链路：文件字节 + content_type，query 传参另见
    /// `post_file_query`；契约=盘点 §3 upload 行）。
    pub async fn post_raw<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        bytes: Vec<u8>,
        content_type: &str,
        queue: Queue,
    ) -> Result<T, VisionError> {
        let data = self
            .api
            .request(post_raw_opts(path, bytes, content_type, queue))
            .await
            .map_err(net_to_vision)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// POST 文件流式体 + query 传参（filename/galleryId → query，body 为文件分块流；
    /// 契约=盘点 §3 upload 行：raw octet-stream + query filename（必填）/galleryId?，
    /// 非 multipart；上限 50MB、sha256 同图库幂等去重；回 Photo 实体 200）。
    /// P1-2 内存治理：体禁整读进堆（net `RawBody::File` 分块流转发），
    /// progress=(已送字节, 总字节) 由流消费驱动上报。
    pub async fn post_file_query<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        file: &Path,
        content_type: &str,
        queue: Queue,
        progress: impl FnMut(u64, u64) + Send + 'static,
    ) -> Result<T, VisionError> {
        let data = self
            .api
            .request(post_file_query_opts(
                path,
                params,
                file,
                content_type,
                queue,
                progress,
            ))
            .await
            .map_err(net_to_vision)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// DELETE（盘点 §3 双形态逐条核对）：204 无体 5 条（albums/{id}、albums/{id}/photos/
    /// {photoId}、categories/{id}、categories/{id}/photos/{photoId}、annotation/{id}）；
    /// 有体回包（photo `{deleted:true}`、tag `{deleted:tagId}`、gallery
    /// `{deleted:id,filesDeleted}`、物理 category `{deleted:cid}`、member `{removed:member}`、
    /// photo/tag 解绑 List<Tag>）：有体 → `Ok(Some(T))`；无体 → `Ok(None)`。
    ///
    /// 注（Host 信封实测口径，同 music/book DELETE 唯一收口）：net `parse_host_envelope`
    /// **无** 2xx 空体分支（该分支只在 `parse_raw_envelope`，media Raw 域 MEDIA-33），
    /// Host 204 空体 JSON 解析失败 → 落 `classify_status(204)` → `Internal("（HTTP 204）")`；
    /// 本层按 DELETE 幂等口径（不存在也 204=服务端视角已达成）回收为 `Ok(None)`
    /// ——该 Internal 文案仅由 204 产生，无误收真内部错误之虞。传输层
    /// `NetError::Decode`（响应体截断/分块编码非法等，**状态码不可见**——Host 路径
    /// `parse_host_envelope` 任何 JSON 失败都落 `classify_status`，Decode 只能来自
    /// net `map_send_error` 的 `e.is_decode()`）按**真错误透传**（2026-11-29 D31
    /// 跨域修正）：早期「Decode 兜底只覆盖非空却非法 JSON」的注释与 net 源码事实相反
    /// （该场景落 `Internal("（HTTP 200）")`），且误回收会把「服务端 5xx 的响应体读
    /// 失败」粉饰为删除成功假象；learn/music/book 同款逐字复用，勿分叉。
    pub async fn delete_req<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        queue: Queue,
    ) -> Result<Option<T>, VisionError> {
        settle_delete(self.api.request(delete_opts(path, queue)).await)
    }

    /// DELETE + query 承接（gallery DELETE `deleteFiles` 专用；服务端
    /// `VisionEndpoints.java:522` `queryParams.getOrDefault("deleteFiles","false")`
    /// 实证=是否连带物理清理对象存储文件走 **query 参数**而非 body/header）：
    /// 204 兜底与回包解析分支同 `delete_req`（`settle_delete` 双形态逐字复用，勿分叉）。
    pub async fn delete_req_query<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        queue: Queue,
    ) -> Result<Option<T>, VisionError> {
        settle_delete(
            self.api
                .request(delete_req_query_opts(path, params, queue))
                .await,
        )
    }

    /// 流式 GET（VISION-05 原图裸字节端点 `GET /api/vision/photo/{id}/original`）：
    /// 逐 chunk 回调 `on_chunk(done, total, chunk)`。经 net `ApiClient::request_stream`
    /// （stream=true：禁 total 超时、Background 队列、Bearer 由 net 从 TokenStore 注入）；
    /// **reqwest Response 类型不出本模块**（B1：chunk()/content_length() 经方法调用，
    ///   无 reqwest import）。该端点 raw() 绕过 Host 信封直回 octet-stream，不参与
    ///   JSON 信封解析；读隔离 viewer+（403 经 net_to_vision 归一）。
    /// 用途=viewer 原图加载（M4-c）；缩略图/原图批量落盘仍走 presign URL +
    /// net::download::DownloadEngine（M4-c 业务层），不经本方法。
    pub async fn stream_get(
        &self,
        path: &str,
        mut on_chunk: impl FnMut(u64, u64, &[u8]) -> Result<(), VisionError>,
    ) -> Result<(), VisionError> {
        let mut resp = self
            .api
            .request_stream(stream_get_opts(path))
            .await
            .map_err(net_to_vision)?;
        let total = resp.content_length().unwrap_or(0);
        let mut done: u64 = 0;
        while let Some(chunk) = resp.chunk().await.map_err(|e| VisionError::External {
            service: String::from("server"),
            message: e.to_string(),
        })? {
            done += chunk.len() as u64;
            on_chunk(done, total, &chunk)?;
        }
        Ok(())
    }
}

/// DELETE 双形态结果落定（Host 信封；learn/music/book 同款收敛，勿分叉）：
/// `Ok(Null)` 与 `Internal("（HTTP 204）")`（Host 204 空体兜底）同按 DELETE 幂等
/// 口径回收 `Ok(None)`；其余一切——含传输层 `NetError::Decode`——按真错误透传
/// （判定依据见 `delete_req` 注释与回归 `settle_delete_transport_decode_surfaces_error`）。
fn settle_delete<T: serde::de::DeserializeOwned>(
    result: Result<serde_json::Value, NetError>,
) -> Result<Option<T>, VisionError> {
    match result {
        Ok(data) if data.is_null() => Ok(None),
        Ok(data) => serde_json::from_value(data).map(Some).map_err(decode_err),
        Err(NetError::Internal(ref m)) if m == "（HTTP 204）" => Ok(None),
        Err(e) => Err(net_to_vision(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // 仅测试断言之用（默认 auth 形态断言）：生产构建不经此路径。
    use hermitix_net::AuthMode;
    // D10 204 回归测试的 token 播种装置（Bearer 注入前置）。
    use hermitix_net::UserInfo;

    /// net_to_vision 全变体映射表（盘点 §1 错误码表 → VisionError；实测枚举逐变体断言）。
    #[test]
    fn net_error_maps_full_variant_table() {
        assert_eq!(
            net_to_vision(NetError::NotFound),
            VisionError::NotFound(String::from("资源不存在"))
        );
        assert_eq!(
            net_to_vision(NetError::Conflict),
            VisionError::Conflict(String::from("操作冲突，请刷新后重试"))
        );
        assert_eq!(
            net_to_vision(NetError::Validation(String::from("文件名不能为空"))),
            VisionError::Validation(String::from("文件名不能为空"))
        );
        assert_eq!(
            net_to_vision(NetError::Unauthorized),
            VisionError::Unauthorized
        );
        assert_eq!(net_to_vision(NetError::Forbidden), VisionError::Forbidden);
        assert_eq!(
            net_to_vision(NetError::RateLimited {
                retry_after: Some(9)
            }),
            VisionError::RateLimited {
                retry_after_secs: Some(9)
            }
        );
        assert_eq!(
            net_to_vision(NetError::RateLimited { retry_after: None }),
            VisionError::RateLimited {
                retry_after_secs: None
            }
        );
        // 429 秒数必须保留（Retry-After 退避首选依据，04 §2.3）
        let ext = net_to_vision(NetError::External);
        assert_eq!(
            ext,
            VisionError::External {
                service: String::new(),
                message: String::from("外部依赖失败")
            }
        );
        assert_eq!(
            net_to_vision(NetError::Internal(String::from("boom（traceId t1）"))),
            VisionError::Internal(String::from("boom（traceId t1）"))
        );
        // pair TTL 60s（04 §3.2）：410 → Validation「配对已过期」
        assert_eq!(
            net_to_vision(NetError::Gone),
            VisionError::Validation(String::from("配对已过期，请重新发起"))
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
            let mapped = net_to_vision(net_err.clone());
            assert_eq!(
                mapped,
                VisionError::Internal(String::from(want)),
                "{net_err:?} 应落 Internal({want})"
            );
        }
        // 补充口径：UnknownEntity（sync 域专用）→ Validation
        assert_eq!(
            net_to_vision(NetError::UnknownEntity),
            VisionError::Validation(String::from("同步实体无法识别"))
        );
    }

    /// user_message = Display（UI 直接展示，不解析内部结构）。
    #[test]
    fn user_message_is_display_text() {
        assert_eq!(
            VisionError::NotFound(String::from("照片不存在")).user_message(),
            "资源不存在: 照片不存在"
        );
        assert_eq!(
            VisionError::RateLimited {
                retry_after_secs: Some(3)
            }
            .user_message(),
            "请求过于频繁，请稍后重试"
        );
        assert_eq!(
            VisionError::Internal(String::from("无法连接服务端")).user_message(),
            "无法连接服务端"
        );
    }

    /// connect 的 URL 归一（B-11：补 scheme + 47850 默认端口、去尾斜杠）。
    #[tokio::test]
    async fn connect_normalizes_base_url() {
        let client = VisionClient::connect("192.168.1.10")
            .await
            .expect("connect");
        assert_eq!(client.base_url().as_str(), "http://192.168.1.10:47850/");
        let tls = VisionClient::connect("https://nas.example/")
            .await
            .expect("connect");
        assert_eq!(tls.base_url().as_str(), "https://nas.example/");
        let custom = VisionClient::connect("  http://10.0.0.5:8080 ")
            .await
            .expect("connect");
        assert_eq!(custom.base_url().as_str(), "http://10.0.0.5:8080/");
    }

    /// connect 对非法/空输入报 Validation（不静默回落默认地址）。
    #[tokio::test]
    async fn connect_rejects_garbage_with_validation() {
        for bad in ["   ", ":::", "http://"] {
            // ApiClient 无 Debug（reqwest 客户端句柄），用 err()+expect 取错不要求 Ok 型 Debug
            let err = VisionClient::connect(bad)
                .await
                .err()
                .expect("坏地址应报错");
            assert!(
                matches!(err, VisionError::Validation(ref m) if m.contains("无法解析")),
                "{bad:?} → {err:?}"
            );
        }
    }

    /// 请求选项助手组装的 opts 形态（method/path/queue/auth/body/query/raw_body）。
    #[test]
    fn request_opts_helpers_shape() {
        let o = get_opts("/api/vision/photos", Queue::Interactive);
        assert_eq!(o.method.as_str(), "GET");
        assert_eq!(o.path, "/api/vision/photos");
        assert_eq!(o.queue, Queue::Interactive);
        assert_eq!(o.auth, AuthMode::Bearer, "默认 Bearer（net 自动注入）");
        assert!(o.body.is_none() && o.raw_body.is_none() && o.query.is_empty() && !o.stream);

        // T-VIS-01/03：limit/offset 由调用方传，client 层只拼 query 不识语义
        let o = get_query_opts(
            "/api/vision/photos",
            &[("limit", "60"), ("offset", "120")],
            Queue::Interactive,
        );
        assert_eq!(o.method.as_str(), "GET");
        assert_eq!(
            o.query,
            vec![
                (String::from("limit"), String::from("60")),
                (String::from("offset"), String::from("120")),
            ],
            "query 按传入序拼接（编码在 net build_url 才发生）"
        );

        let o = post_json_opts(
            "/api/vision/scan",
            &serde_json::json!({"prefix": "gallery/2024"}),
            Queue::Interactive,
        )
        .expect("post opts");
        assert_eq!(o.method.as_str(), "POST");
        assert_eq!(o.queue, Queue::Interactive);
        assert_eq!(
            o.body
                .as_ref()
                .and_then(|b| b.get("prefix"))
                .and_then(|t| t.as_str()),
            Some("gallery/2024")
        );

        let o = put_json_opts(
            "/api/vision/albums/{id}",
            &serde_json::json!({"name": "旅行"}),
            Queue::Interactive,
        )
        .expect("put opts");
        assert_eq!(o.method.as_str(), "PUT");
        assert!(o.body.is_some());

        let o = post_raw_opts(
            "/api/vision/upload",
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
            hermitix_net::RawBody::File { .. } => panic!("post_raw 应产 Bytes 变体"),
        }
        assert!(o.body.is_none(), "raw 场景无 JSON body");

        // 盘点 §3 upload 行：filename/galleryId 走 query + 文件流式体（非 multipart）
        let o = post_file_query_opts(
            "/api/vision/upload",
            &[("filename", " holiday a b.jpg "), ("galleryId", "g_1")],
            Path::new("D:/photos/holiday.jpg"),
            "application/octet-stream",
            Queue::Background,
            |_done: u64, _total: u64| {},
        );
        assert_eq!(o.query.len(), 2);
        assert_eq!(o.query[0].0, "filename");
        assert_eq!(o.query[0].1, " holiday a b.jpg ", "值原样保留（未预编码）");
        match o.raw_body.as_ref().expect("raw body 应已设置") {
            hermitix_net::RawBody::Bytes { .. } => panic!("post_file_query 应产 File 变体"),
            hermitix_net::RawBody::File { path, content_type } => {
                assert_eq!(path, Path::new("D:/photos/holiday.jpg"));
                assert_eq!(content_type, "application/octet-stream");
            }
        }
        assert!(o.raw_progress.is_some(), "File 体挂进度回调槽");

        let o = delete_opts("/api/vision/albums/{id}", Queue::Interactive);
        assert_eq!(o.method.as_str(), "DELETE");
        assert_eq!(o.path, "/api/vision/albums/{id}");
    }

    /// stream_get 的 opts 形态（VISION-05 裸字节端点）：stream=true、Background 队列、
    /// auth=Bearer（net 从 TokenStore 注入）；不经 JSON 信封。
    #[test]
    fn stream_get_opts_shape() {
        let o = stream_get_opts("/api/vision/photo/{id}/original");
        assert_eq!(o.method.as_str(), "GET");
        assert_eq!(o.path, "/api/vision/photo/{id}/original");
        assert!(o.stream, "stream=true：禁 total 超时、跳过信封解析");
        assert_eq!(o.queue, Queue::Background, "原图拉流走 Background 队列");
        assert_eq!(o.auth, AuthMode::Bearer, "Bearer 由 net 从 TokenStore 注入");
        assert!(o.body.is_none() && o.raw_body.is_none() && o.query.is_empty());
    }

    /// DELETE 204 无体回归（D10）：mockito 204 空响应（无 content-type，同 music/book
    /// 配法）→ `Ok(None)`。钉住 net Host 信封对 204 空体落 `Internal("（HTTP 204）")` 后
    /// 本层的回收口径——该兜底分支若被删，本测试转红。合成路径 `/api/vision/_probe-delete`
    /// （不指涉契约路由，仅测动词面信封行为）。
    #[tokio::test]
    async fn delete_req_204_no_content_maps_none() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("DELETE", "/api/vision/_probe-delete")
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let client = VisionClient::connect(server.url().as_str())
            .await
            .expect("client");
        seed_tokens(&client).await;
        let out: Option<serde_json::Value> = client
            .delete_req("/api/vision/_probe-delete", Queue::Interactive)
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
        let decode: Result<Option<serde_json::Value>, VisionError> =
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
        let internal_204: Result<Option<serde_json::Value>, VisionError> =
            settle_delete(Err(NetError::Internal(String::from("（HTTP 204）"))));
        assert!(internal_204.unwrap().is_none());
    }

    /// 测试装置：TokenStore 播种 access/refresh + UserInfo（Bearer 注入前置）。
    async fn seed_tokens(client: &VisionClient) {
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
