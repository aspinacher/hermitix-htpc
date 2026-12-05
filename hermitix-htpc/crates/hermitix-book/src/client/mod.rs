//! client（M7-b：book client 层施工）：book 域客户端门面（net 收敛态）
//! = 五动词冻结构 + post_file_query（上传链路）+ auth（login/pair）+ discovery（候选薄化层）。
//! 范本 music M6-b client/mod.rs（经 learn M5-b / vision M4-b 同款闭环迁移）。
//!
//! 铁律 B1/B3：域禁 import reqwest/mdns-sd/tungstenite/libmpv/async-std；一切 HTTP
//! 经 `hermitix_net::ApiClient`（双信封解析 / 401 单飞刷新 / 四队列限流）。
//!
//! 契约锚点（事实来源=docs/需求文档/领域细分/书籍领域/契约盘点.md，B10 盘点 6 路由
//! = 上传入库 1 / 书架检索 2 / 阅读直链 1 / 进度读写 2；2 verified / 4 diff / 0 gap）：
//! - 信封：6 条路由全部走 `e.response().json(...)`，即 Host 宿主信封
//!   `{code,message,data,traceId}`（成功 code="ok"，错误码大写枚举）；全部 Bearer
//!   （Authorization 头或 ?token= 双通道，net inject_auth 只认 Bearer 三态）。
//!   net `envelope_for_path` 已按域判定（/api/books/* 与 /api/auth/* 同判 Host，
//!   net client.rs 单测钉死），本层不手动判信封。
//! - 动词面统计：GET×4（shelf / getBook / read / progress GET）/ PUT×1
//!   （progress）/ POST×1（upload，裸字节）/ DELETE×0。通用动词 = learn 同款五动词
//!   冻结构 `get`/`get_query`/`post_json`/`put_json`/`delete_req` + 上传链路
//!   `post_file_query`；**禁实现** `post_raw`（裸形态无 query——upload 恒带
//!   title/author/format 元数据，无裸 POST 消费点）、`stream_get`（book 零裸字节读
//!   端点——read 回 presign JSON {bookId,format,url,expiresInSeconds}，非 206 二进制，
//!   Range 由客户端对 S3 直链自理，字节拉取归 M7-c 业务层 net::download）、
//!   `put_presigned`（零 presign PUT 消费点）。
//! - upload（BookEndpoints.java:54-93）：POST /api/books/upload = query 元数据
//!   `title`/`author`/`format` + octet-stream raw body（**非 multipart**，
//!   04 §9-16 books 笔已销项）；回 **200 Book 实体（非 201）**；上限
//!   uploadMaxBytes 默认 100MB；dedup 调 search 全局查询命中同名同大小即 409
//!   （D-BOO-02 跨用户误冲突）；错误码集 400/401/409/422。
//! - shelf（BookEndpoints.java:97-109）：GET /api/books = `{items:[Book…],limit,offset}`
//!   **无 total**（T-BOO-05）；`q` 为 title/author LIKE 匹配（通配前缀索引失效），
//!   `limit` 默认 50 clamp 1..500、`offset` 默认 0；search 无 user_id 过滤全库可见
//!   （D-BOO-01）→ client 层不识分页/筛选语义，参数由调用方经 params 传入只拼
//!   query（同 music/vision 口径精神）。
//! - getBook（BookEndpoints.java:111-119）：GET /api/books/{id} 回 Book 实体；
//!   书不存在 404 NOT_FOUND；空白 id→400。
//! - read（BookEndpoints.java:123-137）：GET /api/books/{id}/read 回 presign JSON
//!   `{bookId,format,url,expiresInSeconds}`（TTL 默认 900s 可配，BookConfig.java:54，
//!   T-BOO-02）；**非章节内容端点**——PDF 直开 / EPUB epubjs 渲染均客户端自理，
//!   position 串语义不解析（BOO-G03）；任意 id 可 presign（D-BOO-01 读路径三缺之一）。
//! - progress GET（BookEndpoints.java:141-147，verified）：无记录回
//!   `{bookId,position 空串,percent:0}`；有记录回 ReadingProgress
//!   `{id,userId,bookId,position,percent,updatedAt}`；find 按 user_id+book_id
//!   唯一键，属主隔离成立。
//! - progress PUT（BookEndpoints.java:149-170，verified）：回 ack 非实体
//!   `{bookId,saved:true}`；upsert 无则 insert 有则 update；入参
//!   `{position:str?,percent:i32?}`（无 cfi/chapter 字段，BOO-G03；不校验书籍从属，
//!   T-BOO-06）；错误码 400/401。
//! - 阅读进度投影落 meta.db §3.2 reading_progress（跨域进度唯一存储，book.db 不建
//!   第二份进度表）——DB 落点归 M7-c 业务层，client 层只承接 HTTP 动词。
//! - 登录态：一切经 TokenStore（net ApiClient 内部 401 单飞 refresh），不建第二套
//!   缓存；auth（login/pair）复用全域 /api/auth/* 路由（auth-plugin，同 media/vision/
//!   learn/music 实证），book 自身 6 路由无 auth 端点。
//! - D-BOO 客户端口径（盘点 §差异明细）：D-BOO-01 读路径无 userId 隔离 → 共享库呈现
//!   兜底（服务端 P0 修复或「家庭共享库」终裁后只改查询不改表）；D-BOO-02 上传 dedup
//!   跨用户误 409 → 客户端上传前本地预检（同 user_id 下 title+format+file_size 近似，
//!   归 M7-c 业务层）+ 409 提示「重命名或换格式重试」。
//! - planned 端点 12 条（服务端零端点 → 客户端**禁实现、禁预留死代码**，仅在此登记）：
//!   annotations 4（GET/POST/PUT/DELETE）、bookmarks 3（POST/GET/DELETE）、想读清单 3
//!   （GET/POST/DELETE，BOO-24 Should）、书籍维护 2（PUT/DELETE /api/books/{id}）——
//!   书籍域与文件管理域同属服务端先行；Must 级功能点闭环以服务端扩展交付为前置，
//!   本地累积（bookmarks/book_wants/book_downloads 表）归 M7-c 业务层。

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

/// 登录态失效规范文案（`NetError::RefreshFailed` 的 book 域 Display 口径）。
/// 401 单飞刷新失败是登录失效的**主通道**（Host 401 触发刷新，刷新端点失败/
/// 无 refresh 令牌 → RefreshFailed → 本文案）；`Unauthorized` 变体是刷成功后
/// 重试仍 401 的病态通道。两路都代表登录态失效，判据集中于
/// [`BookError::is_session_expired`]，禁止各调用点自行比对字符串。
pub const SESSION_EXPIRED_MESSAGE: &str = "登录状态已失效，请重新登录";

/// book 域统一错误（盘点 §1 错误码表 → 域层变体；上层只 match 本枚举，
/// `user_message` 供 UI 直接展示，不解析 HTTP 细节）。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BookError {
    /// 404 资源不存在（书不存在 404 NOT_FOUND）：空态提示。
    #[error("资源不存在: {0}")]
    NotFound(String),
    /// 409 冲突：上传 dedup 命中同名同大小（D-BOO-02）→ 提示重命名或换格式重试。
    #[error("操作冲突: {0}")]
    Conflict(String),
    /// 400/422 参数错误：表单级，透传服务端 message（空白 id / 非法 body）。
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
    /// 502 外部依赖失败（S3 presign 降级）：降级提示。
    #[error("外部依赖失败: {message}")]
    External { service: String, message: String },
    /// 500 / 传输层 / 客户端内部：兜底提示（文案即 Display，见各变体构造点）。
    #[error("{0}")]
    Internal(String),
}

impl BookError {
    /// 面向上层 UI 的文案（与 `NetError::user_message` 同口径：Display 即文案）。
    pub fn user_message(&self) -> String {
        self.to_string()
    }

    /// 登录态失效双通道判据：`Unauthorized`（401 单飞刷新成功但重试仍 401 的
    /// 病态路径）或 `Internal(SESSION_EXPIRED_MESSAGE)`（刷新失败主路径）。
    /// 读写业务层的「鉴权错不回落本地、必须上抛」分类以此为准（如 reader
    /// load_progress/save_progress）。
    pub fn is_session_expired(&self) -> bool {
        matches!(self, BookError::Unauthorized)
            || matches!(self, BookError::Internal(m) if m == SESSION_EXPIRED_MESSAGE)
    }
}

/// net 错误 → book 域错误（盘点 §1 错误码表分类 → BookError 变体；派工单冻结构口径，
/// 与 learn `net_to_learn` / vision `net_to_vision` / music `net_to_music` 同族逐变体映射）：
/// - `NotFound`/`Conflict`/`Validation(m)` → 同型（net 该两变体不带 message，落规范文案；
///   Validation 透传服务端 message）；
/// - `Unauthorized`/`Forbidden` → 同型；
/// - `RateLimited{retry_after}` → 同型**保留秒数**（退避首选依据）；
/// - `External` → `External{service:"", message:"外部依赖失败"}`（net 变体无 message 体；
///   book EXTERNAL 场景=对象存储降级）；
/// - `Internal(m)` → `Internal(m)`（traceId 上下文已在 net `with_context` 内拼入）；
/// - `Gone`（410，pair TTL 60s）→ `Validation("配对已过期，请重新发起")`；
/// - `Unreachable`/`Timeout`/`Decode`/`RefreshFailed`/`Aborted`/`Busy` →
///   `Internal("<中文语义>")`（文案 = NetError Display 口径）。
///
/// 补充口径（冻结构表未列）：`UnknownEntity`（sync 域专用错，book v1 无登记同步实体）
/// 归 `Validation("同步实体无法识别")`——防误入 Internal。
pub fn net_to_book(e: NetError) -> BookError {
    match e {
        NetError::NotFound => BookError::NotFound(String::from("资源不存在")),
        NetError::Conflict => BookError::Conflict(String::from("操作冲突，请刷新后重试")),
        NetError::Validation(m) => BookError::Validation(m),
        NetError::Unauthorized => BookError::Unauthorized,
        NetError::Forbidden => BookError::Forbidden,
        NetError::RateLimited { retry_after } => BookError::RateLimited {
            retry_after_secs: retry_after,
        },
        NetError::External => BookError::External {
            service: String::new(),
            message: String::from("外部依赖失败"),
        },
        NetError::Internal(m) => BookError::Internal(m),
        NetError::Gone => BookError::Validation(String::from("配对已过期，请重新发起")),
        NetError::Unreachable => BookError::Internal(String::from("无法连接服务端")),
        NetError::Timeout => BookError::Internal(String::from("连接超时")),
        NetError::Decode => BookError::Internal(String::from("响应解析失败")),
        NetError::RefreshFailed => BookError::Internal(String::from(SESSION_EXPIRED_MESSAGE)),
        NetError::Aborted => BookError::Internal(String::from("已取消")),
        NetError::Busy => BookError::Internal(String::from("请求队列繁忙")),
        NetError::UnknownEntity => BookError::Validation(String::from("同步实体无法识别")),
    }
}

/// 信封 data/Raw 顶层 → 域 DTO 反序列化失败（盘点 §1：实体由调用方 DTO 承接）。
/// 归 `Internal("响应解析失败: …")`（与 `NetError::Decode` 同语义，不冒泡 serde 细节）。
fn decode_err(e: serde_json::Error) -> BookError {
    BookError::Internal(format!("响应解析失败: {e}"))
}

/// 请求选项快捷构造（B1：域不直依赖 reqwest/http crate；`"GET"` 等字面量经 FromStr
/// 推断 Method 类型，同 lobby 口径）。auth 默认 `Bearer`（net 从 TokenStore 注入）。
fn verb_opts(verb: &str, path: &str, queue: Queue) -> RequestOpts {
    RequestOpts::new(verb.parse().expect("HTTP 方法字面量"), path, queue)
}

/// GET 选项（信封形态由 net::envelope_for_path 按 path 自动判定：/api/books/* → Host）。
fn get_opts(path: &str, queue: Queue) -> RequestOpts {
    verb_opts("GET", path, queue)
}

/// GET + query 选项（shelf 的 q/limit/offset 等参数由调用方传入，原样拼接不做语义解释；
/// 盘点 §3 shelf 行：limit 默认 50 clamp 1..500、offset 默认 0、q LIKE 匹配无 total）。
fn get_query_opts(path: &str, params: &[(&str, &str)], queue: Queue) -> RequestOpts {
    let mut opts = get_opts(path, queue);
    for &(key, value) in params {
        opts = opts.query(key, value);
    }
    opts
}

/// POST JSON 体选项（body 序列化失败 = 调用方 DTO 不可序列化，归 Internal）。
/// book 在役 6 路由**零 JSON POST 消费点**（upload 为裸字节；annotations/bookmarks/
/// 想读 POST 均 planned 禁实现端点，见模块头登记）——本动词为门面冻结构保留：服务端
/// 扩展后调用方透传即可，本层零改。
fn post_json_opts<B: Serialize>(
    path: &str,
    body: &B,
    queue: Queue,
) -> Result<RequestOpts, BookError> {
    let payload = serde_json::to_value(body)
        .map_err(|e| BookError::Internal(format!("请求体序列化失败: {e}")))?;
    Ok(verb_opts("POST", path, queue).body(payload))
}

/// PUT JSON 体选项（同 post_json_opts）。book 在役 PUT 消费点 = 进度保存
/// `/api/books/{id}/progress`（入参 {position:str?,percent:i32?}，回 ack）。
fn put_json_opts<B: Serialize>(
    path: &str,
    body: &B,
    queue: Queue,
) -> Result<RequestOpts, BookError> {
    let payload = serde_json::to_value(body)
        .map_err(|e| BookError::Internal(format!("请求体序列化失败: {e}")))?;
    Ok(verb_opts("PUT", path, queue).body(payload))
}

/// POST 文件流式体 + query 选项（upload 链路：title/author/format 走 query，body 为
/// 书籍文件分块流；契约=盘点 §3 upload 行：query 元数据 + raw octet-stream，**非
/// multipart**；回 200 Book 实体非 201）。P1-2 大文件上传禁整读堆（上限
/// uploadMaxBytes 默认 100MB，整读峰值=全文件）：体经 net `RawBody::File` 分块流
/// 转发（net send_once 文件分支逐 64KB 读出发送）。
fn post_file_query_opts(
    path: &str,
    params: &[(&str, &str)],
    file: &Path,
    content_type: &str,
    queue: Queue,
) -> RequestOpts {
    let mut opts = verb_opts("POST", path, queue);
    for &(key, value) in params {
        opts = opts.query(key, value);
    }
    opts.raw_file(file, content_type)
}

/// DELETE 选项（有无响应体由服务端端点决定，见 `delete_req` 双形态注释；book 在役
/// 6 路由零 DELETE，书籍维护 DELETE 属 planned 禁实现端点）。
fn delete_opts(path: &str, queue: Queue) -> RequestOpts {
    verb_opts("DELETE", path, queue)
}

/// book 域服务端客户端（net 收敛态）：内部持 `ApiClient`（+ TokenStore + DomainLimiter），
/// Host 信封解析 / 401 单飞刷新 / 四队列限流全部由 net 执行器负责。字段私有；透传逃逸口
/// 见 `api()`（M7-c 业务层自行组装 opts 的边缘场景）。
pub struct BookClient {
    api: ApiClient,
    tokens: Arc<TokenStore>,
}

impl BookClient {
    /// 构造（范本 lobby AuthAdapter::new）：地址经 `net::discovery::normalize_base_url`
    /// 补 scheme 与 B-11 默认端口 47850、去尾斜杠；**非法输入报 Validation**（不静默
    /// 回落默认地址）。TokenStore::new + DomainLimiter::new + ApiClient::new 装配。
    ///
    /// 自建令牌库的默认路径委托共享构造（RT-4：与 connect_with_tokens 同一装配）。
    pub async fn connect(base_url: &str) -> Result<Self, BookError> {
        Self::connect_with_tokens(base_url, Arc::new(TokenStore::new())).await
    }

    /// 以**既有令牌库**构造（RT-4 D-RT-12：登录会话共享——app 阅读桥把 lobby
    /// `AuthAdapter::tokens()` 的 `Arc<TokenStore>` 传入，book 域请求（read
    /// presign / progress 读写）与登录会话共用同一快照源；net 401 单飞刷新对
    /// 两个 ApiClient 同源生效。镜像批次 C-1 media `connect_with_tokens` 范式）。
    /// 每客户端仍持独立 `DomainLimiter`（限流器按域实例隔离，令牌才是会话共享面）。
    pub async fn connect_with_tokens(
        base_url: &str,
        tokens: Arc<TokenStore>,
    ) -> Result<Self, BookError> {
        let normalized = net_discovery::normalize_base_url(base_url)
            .ok_or_else(|| BookError::Validation(format!("服务端地址无法解析: {base_url}")))?;
        // Url 构造经 FromStr 推断（`use url::Url` 仅为冻结构 base_url()->&Url
        // 签名所需；url 依赖本批随 client 层补入，R2 域白名单内）。normalize 已
        // 保证可解析，parse 失败只可能是极端竞态，按 Validation 归一口径。
        let url = normalized
            .parse()
            .map_err(|_| BookError::Validation(format!("服务端地址无法解析: {normalized}")))?;
        let api = ApiClient::new(url, Arc::clone(&tokens), Arc::new(DomainLimiter::new()));
        Ok(BookClient { api, tokens })
    }

    /// 逃逸口：透传 `RequestOpts` 给 net 执行器（门面未覆盖的场景由调用方自行组装 opts）。
    pub fn api(&self) -> &ApiClient {
        &self.api
    }

    /// 令牌库句柄（net 401 单飞与 M7-c read presign 直链 ?token 场景共用同一快照源）。
    pub fn tokens(&self) -> Arc<TokenStore> {
        Arc::clone(&self.tokens)
    }

    /// 规范化后的 base_url（connect 归一结果；候选切换展示用）。
    pub fn base_url(&self) -> &Url {
        self.api.base_url()
    }

    /// 通用 GET（默认 Bearer；/api/books/* 一律 Host 信封由 net 自动判定）。
    /// 读侧 T 反序列化的是 Host data 实体（Book/ReadingProgress/presign JSON），
    /// DTO 由调用方（M7-c 业务层）自备 serde（实体 camelCase 平铺）。
    pub async fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        queue: Queue,
    ) -> Result<T, BookError> {
        let data = self
            .api
            .request(get_opts(path, queue))
            .await
            .map_err(net_to_book)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 GET + query（shelf 的 q/limit/offset 等筛选参数原样拼接；不识分页语义——
    /// 响应无 total，深翻页/计数兜底归 M7-c 业务层，T-BOO-05）。
    pub async fn get_query<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        queue: Queue,
    ) -> Result<T, BookError> {
        let data = self
            .api
            .request(get_query_opts(path, params, queue))
            .await
            .map_err(net_to_book)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 POST（JSON 体；冻结构保留）：book 在役 6 路由零 JSON POST 消费点
    /// （upload 为裸字节见 `post_file_query`；planned POST 端点禁实现）；服务端
    /// 扩展后调用方透传即可。
    pub async fn post_json<T: serde::de::DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
        queue: Queue,
    ) -> Result<T, BookError> {
        let opts = post_json_opts(path, body, queue)?;
        let data = self.api.request(opts).await.map_err(net_to_book)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 PUT（JSON 体）：book 在役 PUT 消费点 = 进度保存
    /// `/api/books/{id}/progress`（回 ack `{bookId,saved:true}` 非实体）。
    pub async fn put_json<T: serde::de::DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
        queue: Queue,
    ) -> Result<T, BookError> {
        let opts = put_json_opts(path, body, queue)?;
        let data = self.api.request(opts).await.map_err(net_to_book)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// POST 文件流式体 + query 传参（upload 链路：title/author/format → query，body 为
    /// 书籍文件分块流 + application/octet-stream；契约=盘点 §3 upload 行：query 元数据
    /// 加 raw octet-stream（非 multipart）；上限 uploadMaxBytes 默认 100MB——超限由
    /// 服务端拒 400/422；回 200 Book 实体）。P1-2：文件经 net `RawBody::File`
    /// 分块流转发，禁整读堆（读取与分片归 net 执行器，调用方只交路径）。
    pub async fn post_file_query<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        file: &Path,
        content_type: &str,
        queue: Queue,
    ) -> Result<T, BookError> {
        let data = self
            .api
            .request(post_file_query_opts(
                path,
                params,
                file,
                content_type,
                queue,
            ))
            .await
            .map_err(net_to_book)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// DELETE（冻结构保留）：book 在役 6 路由零 DELETE（书籍维护 DELETE 属 planned
    /// 禁实现端点）；服务端扩展后调用方透传即可。双形态承接：204 无体 → `Ok(None)`，
    /// 有体 → `Ok(Some(T))`。
    ///
    /// 注（Host 信封实测口径，勿照抄早期注释）：net `parse_host_envelope` **无**
    /// 2xx 空体分支（该分支只在 `parse_raw_envelope`，media Raw 域 MEDIA-33），
    /// 204 空体 JSON 解析失败 → 落 `classify_status` 兜底 `Internal("（HTTP 204）")`。
    /// 本层按 DELETE 幂等口径（不存在也 204=服务端视角已达成）回收为 `Ok(None)`，
    /// 与 learn/music/... 各域 DELETE 唯一收口同一实质；该 Internal 文案仅由 204
    /// 产生，无误收真内部错误之虞。传输层 `NetError::Decode`（响应体截断/分块编码
    /// 非法等，**状态码不可见**——Host 路径 `parse_host_envelope` 任何 JSON 失败都落
    /// `classify_status`，Decode 只能来自 net `map_send_error` 的 `e.is_decode()`）
    /// 按**真错误透传**（2026-11-29 D31 跨域修正）：早期「Decode 兜底只覆盖非空却
    /// 非法 JSON」的注释与 net 源码事实相反（该场景落 `Internal("（HTTP 200）")`），
    /// 且误回收会把「服务端 5xx 的响应体读失败」粉饰为删除成功假象；learn/music/
    /// vision 同款逐字复用，勿分叉。
    pub async fn delete_req<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        queue: Queue,
    ) -> Result<Option<T>, BookError> {
        settle_delete(self.api.request(delete_opts(path, queue)).await)
    }
}

/// DELETE 双形态结果落定（Host 信封；learn/music/vision 同款收敛，勿分叉）：
/// `Ok(Null)` 与 `Internal("（HTTP 204）")`（Host 204 空体兜底）同按 DELETE 幂等
/// 口径回收 `Ok(None)`；其余一切——含传输层 `NetError::Decode`——按真错误透传
/// （判定依据见 `delete_req` 注释与回归 `settle_delete_transport_decode_surfaces_error`）。
fn settle_delete<T: serde::de::DeserializeOwned>(
    result: Result<serde_json::Value, NetError>,
) -> Result<Option<T>, BookError> {
    match result {
        Ok(data) if data.is_null() => Ok(None),
        Ok(data) => serde_json::from_value(data).map(Some).map_err(decode_err),
        Err(NetError::Internal(ref m)) if m == "（HTTP 204）" => Ok(None),
        Err(e) => Err(net_to_book(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // 仅测试断言之用（默认 auth 形态断言）：生产构建不经此路径。
    use hermitix_net::AuthMode;
    use hermitix_net::UserInfo;

    /// Host 信封（net parse_host_envelope：成功 code="ok"，data=业务体）。
    fn envelope(data: serde_json::Value) -> String {
        serde_json::json!({"code":"ok","message":"","traceId":"t-book","data":data}).to_string()
    }

    /// 错误信封（Host 失败态：大写错误码 + message + traceId，04 §2.1）。
    fn err_envelope(code: &str, message: &str) -> String {
        serde_json::json!({"code":code,"message":message,"traceId":"t-book-err"}).to_string()
    }

    /// 回填测试令牌（Bearer 注入；mockito 请求带 Authorization 头）。
    async fn seed_tokens(client: &BookClient) {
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

    /// net_to_book 全变体映射表（盘点 §1 错误码表 → BookError；实测枚举逐变体断言）。
    #[test]
    fn net_error_maps_full_variant_table() {
        assert_eq!(
            net_to_book(NetError::NotFound),
            BookError::NotFound(String::from("资源不存在"))
        );
        assert_eq!(
            net_to_book(NetError::Conflict),
            BookError::Conflict(String::from("操作冲突，请刷新后重试"))
        );
        assert_eq!(
            net_to_book(NetError::Validation(String::from("书籍 id 不能为空"))),
            BookError::Validation(String::from("书籍 id 不能为空"))
        );
        assert_eq!(net_to_book(NetError::Unauthorized), BookError::Unauthorized);
        assert_eq!(net_to_book(NetError::Forbidden), BookError::Forbidden);
        assert_eq!(
            net_to_book(NetError::RateLimited {
                retry_after: Some(9)
            }),
            BookError::RateLimited {
                retry_after_secs: Some(9)
            }
        );
        assert_eq!(
            net_to_book(NetError::RateLimited { retry_after: None }),
            BookError::RateLimited {
                retry_after_secs: None
            }
        );
        // 429 秒数必须保留（Retry-After 退避首选依据）
        assert_eq!(
            net_to_book(NetError::External),
            BookError::External {
                service: String::new(),
                message: String::from("外部依赖失败")
            }
        );
        assert_eq!(
            net_to_book(NetError::Internal(String::from("boom（traceId t1）"))),
            BookError::Internal(String::from("boom（traceId t1）"))
        );
        // pair TTL 60s：410 → Validation「配对已过期」（book 错误码集无 410，仍映射防未知错）
        assert_eq!(
            net_to_book(NetError::Gone),
            BookError::Validation(String::from("配对已过期，请重新发起"))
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
            let mapped = net_to_book(net_err.clone());
            assert_eq!(
                mapped,
                BookError::Internal(String::from(want)),
                "{net_err:?} 应落 Internal({want})"
            );
        }
        // 补充口径：UnknownEntity（sync 域专用；book v1 无登记同步实体）
        // → Validation
        assert_eq!(
            net_to_book(NetError::UnknownEntity),
            BookError::Validation(String::from("同步实体无法识别"))
        );
    }

    /// 登录态失效双通道判据：Unauthorized 病态路 + Internal(规范文案) 主路均判
    /// 失效；其余 Internal（普通传输错）不误判。
    #[test]
    fn session_expired_predicate_covers_both_channels() {
        assert!(BookError::Unauthorized.is_session_expired());
        assert!(
            net_to_book(NetError::RefreshFailed).is_session_expired(),
            "RefreshFailed 主通道应判登录态失效"
        );
        assert!(
            !net_to_book(NetError::Unreachable).is_session_expired(),
            "普通传输错不得误判登录态失效"
        );
        assert!(
            !BookError::Internal(String::from("响应解析失败")).is_session_expired(),
            "非规范文案 Internal 不得误判"
        );
        assert!(!BookError::NotFound(String::from("资源不存在")).is_session_expired());
        assert!(
            !BookError::Forbidden.is_session_expired(),
            "403 非登录态失效"
        );
    }

    /// user_message = Display（UI 直接展示，不解析内部结构）。
    #[test]
    fn user_message_is_display_text() {
        assert_eq!(
            BookError::NotFound(String::from("书籍不存在")).user_message(),
            "资源不存在: 书籍不存在"
        );
        assert_eq!(
            BookError::Conflict(String::from("操作冲突，请刷新后重试")).user_message(),
            "操作冲突: 操作冲突，请刷新后重试"
        );
        assert_eq!(
            BookError::RateLimited {
                retry_after_secs: Some(3)
            }
            .user_message(),
            "请求过于频繁，请稍后重试"
        );
        assert_eq!(
            BookError::Internal(String::from("无法连接服务端")).user_message(),
            "无法连接服务端"
        );
    }

    /// connect 的 URL 归一（B-11：补 scheme + 47850 默认端口、去尾斜杠）。
    #[tokio::test]
    async fn connect_normalizes_base_url() {
        let client = BookClient::connect("192.168.1.10").await.expect("connect");
        assert_eq!(client.base_url().as_str(), "http://192.168.1.10:47850/");
        let tls = BookClient::connect("https://nas.example/")
            .await
            .expect("connect");
        assert_eq!(tls.base_url().as_str(), "https://nas.example/");
        let custom = BookClient::connect("  http://10.0.0.5:8080 ")
            .await
            .expect("connect");
        assert_eq!(custom.base_url().as_str(), "http://10.0.0.5:8080/");
    }

    /// connect 对非法/空输入报 Validation（不静默回落默认地址）。
    #[tokio::test]
    async fn connect_rejects_garbage_with_validation() {
        for bad in ["   ", ":::", "http://"] {
            // ApiClient 无 Debug（reqwest 客户端句柄），用 err() 取错不要求 Ok 型 Debug
            let err = BookClient::connect(bad).await.err().expect("坏地址应报错");
            assert!(
                matches!(err, BookError::Validation(ref m) if m.contains("无法解析")),
                "{bad:?} → {err:?}"
            );
        }
    }

    /// connect_with_tokens 与 connect 同一装配，且共享入参令牌库（RT-4 D-RT-12：
    /// app 阅读桥共享登录会话令牌快照源的前提——指针相等即同一分配）。
    #[tokio::test]
    async fn connect_with_tokens_shares_store() {
        let shared = Arc::new(TokenStore::new());
        let client = BookClient::connect_with_tokens("192.168.1.10", Arc::clone(&shared))
            .await
            .expect("connect_with_tokens");
        // tokens() 句柄与入参同一分配（共享登录会话快照源）。
        assert!(Arc::ptr_eq(&client.tokens(), &shared));
        assert_eq!(client.base_url().as_str(), "http://192.168.1.10:47850/");
        // connect 仍自建独立库（默认路径与共享路径共用装配）。
        let solo = BookClient::connect("192.168.1.10").await.expect("connect");
        assert!(
            !Arc::ptr_eq(&solo.tokens(), &shared),
            "connect 自建新库（不与共享库混用）"
        );
    }

    /// 请求选项助手组装的 opts 形态（method/path/queue/auth/body/raw_body/query）：
    /// upload 行=query 元数据 + 裸字节体（非 multipart）；shelf 行=q/limit/offset；
    /// progress PUT 行=JSON 体；DELETE 为冻结构保留零契约路由。
    #[test]
    fn request_opts_helpers_shape() {
        let o = get_opts("/api/books/b1", Queue::Interactive);
        assert_eq!(o.method.as_str(), "GET");
        assert_eq!(o.path, "/api/books/b1");
        assert_eq!(o.queue, Queue::Interactive);
        assert_eq!(o.auth, AuthMode::Bearer, "默认 Bearer（net 自动注入）");
        assert!(o.body.is_none() && o.raw_body.is_none() && o.query.is_empty() && !o.stream);

        // 盘点 §3 shelf 行：limit 默认 50 clamp 1..500、offset 默认 0、q LIKE 匹配
        // 无 total（T-BOO-05）——调用方透传，client 层只按传入序拼 query 不识语义
        let o = get_query_opts(
            "/api/books",
            &[("q", "三体"), ("limit", "50"), ("offset", "100")],
            Queue::Interactive,
        );
        assert_eq!(o.method.as_str(), "GET");
        assert_eq!(
            o.query,
            vec![
                (String::from("q"), String::from("三体")),
                (String::from("limit"), String::from("50")),
                (String::from("offset"), String::from("100")),
            ],
            "query 按传入序拼接（编码在 net build_url 才发生）"
        );

        // 盘点 §3 upload 行：query 元数据 title/author/format + raw octet-stream body
        // （P1-2 流式化：体为文件分块流，非整读 Vec）。
        let o = post_file_query_opts(
            "/api/books/upload",
            &[("title", "三体"), ("author", "刘慈欣"), ("format", "epub")],
            std::path::Path::new("/books/三体.epub"),
            "application/octet-stream",
            Queue::Background,
        );
        assert_eq!(o.method.as_str(), "POST");
        assert_eq!(o.queue, Queue::Background);
        assert_eq!(
            o.query,
            vec![
                (String::from("title"), String::from("三体")),
                (String::from("author"), String::from("刘慈欣")),
                (String::from("format"), String::from("epub")),
            ]
        );
        let raw = o.raw_body.as_ref().expect("upload 必须带裸字节体");
        match raw {
            hermitix_net::RawBody::File { path, content_type } => {
                assert_eq!(path, std::path::Path::new("/books/三体.epub"));
                assert_eq!(content_type, "application/octet-stream");
            }
            hermitix_net::RawBody::Bytes { .. } => panic!("book 上传当前产 File 变体"),
        }
        assert!(o.body.is_none(), "raw 与 JSON body 互斥（同给时 raw 优先）");

        // 盘点 §3 progress PUT 行：JSON 体 {position,percent}
        let o = put_json_opts(
            "/api/books/b1/progress",
            &serde_json::json!({"position": "chap-3", "percent": 42}),
            Queue::Interactive,
        )
        .expect("put opts");
        assert_eq!(o.method.as_str(), "PUT");
        assert_eq!(
            o.body
                .as_ref()
                .and_then(|b| b.get("position"))
                .and_then(|t| t.as_str()),
            Some("chap-3")
        );

        // 在役 6 路由零 DELETE 消费点（书籍维护 DELETE 属 planned 禁实现端点）——
        // delete_opts 为冻结构保留，opts 形态以合成路径抽验，不指涉任何契约路由
        let o = delete_opts("/api/books/_frozen-verb", Queue::Interactive);
        assert_eq!(o.method.as_str(), "DELETE");
        assert_eq!(o.path, "/api/books/_frozen-verb");
    }

    /// 门面动词冻结构（编译期存在性佐证）：引用即存在；async 泛型方法作 fn item
    /// 取值不触发生成代码。四禁词动词（裸 POST / 流式 GET / presign PUT / 裸形态
    /// post_raw）若被实现即违背派工单，禁词实现的 grep/编译期佐证见下一测试。
    #[test]
    fn frozen_verb_surface_compiles() {
        let _ = BookClient::get::<serde_json::Value>;
        let _ = BookClient::get_query::<serde_json::Value>;
        let _ = BookClient::post_json::<serde_json::Value, serde_json::Value>;
        let _ = BookClient::put_json::<serde_json::Value, serde_json::Value>;
        let _ = BookClient::post_file_query::<serde_json::Value>;
        let _ = BookClient::delete_req::<serde_json::Value>;
    }

    /// 禁词零命中自证：client 三文件源码（include_str 编译期载入）不得出现四禁词动词的
    /// **实现**（`fn <verb>` 形态；doc 注释登记 planned 除外），也不得出现本批禁用语样
    /// （拼接构造见下，防自检自命中）。
    /// 检索针以拼接构造，防本测试自源码命中 include_str 自检。
    #[test]
    fn sources_carry_no_forbidden_verb_impls() {
        // 检索针拼接构造（防本测试自源码命中 include_str 自检；针样 = 三禁词动词的
        // fn 定义形态，注释与 doc 登记不涉 fn 故不复述其完整拼写）。
        // 口径：裸字节 POST 只禁**不带 query 的形态**；合法的上传动词签名以
        // query 后缀结尾，不会被本针误伤。
        let needles = [
            format!("fn {}{}", "post", "_raw("),
            format!("fn {}{}", "stream", "_get("),
            format!("fn {}{}", "put", "_presigned("),
        ];
        for src in [
            include_str!("mod.rs"),
            include_str!("auth.rs"),
            include_str!("discovery.rs"),
        ] {
            for needle in &needles {
                assert!(!src.contains(needle.as_str()), "禁词实现不得出现: {needle}");
            }
            // 禁词以拼接构造（防本测试自源码命中 include_str 自检）
            let banned = concat!("客户端", "权威");
            assert!(!src.contains(banned), "禁词不得出现");
        }
        // planned 端点注册须留在模块 doc（服务端零端点，禁实现禁预留死代码）
        assert!(include_str!("mod.rs").contains("planned 端点"));
    }

    /// upload 链路契约回归（盘点 §3 upload 行）：POST /api/books/upload = query 元数据
    /// （title/author/format）+ raw octet-stream body → 200 Host data=Book 实体
    /// （camelCase 八字段）。P1-2 流式化：体为文件分块流（net RawBody::File），
    /// mockito 双匹配（query 三元组 + 完整字节体）防 query/body 形态漂移
    /// （如复活 multipart）；fixture 落政策临时目录（R8）。
    #[tokio::test]
    async fn upload_file_query_returns_book_entity() {
        let mut server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("book-upload-fixture"))
            .expect("tempdir in policy dir");
        let file = dir.path().join("fake.epub");
        std::fs::write(&file, b"PK\x03\x04fake-epub-bytes").expect("write fixture");
        let m = server
            .mock("POST", "/api/books/upload")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("title".into(), "三体".into()),
                mockito::Matcher::UrlEncoded("author".into(), "刘慈欣".into()),
                mockito::Matcher::UrlEncoded("format".into(), "epub".into()),
            ]))
            .match_body(mockito::Matcher::Exact(
                String::from_utf8_lossy(b"PK\x03\x04fake-epub-bytes").into_owned(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "id": "b1",
                "userId": "u1",
                "title": "三体",
                "author": "刘慈欣",
                "format": "epub",
                "objectKey": "books/b1.epub",
                "fileSize": 4242,
                "createdAt": "2026-11-29T10:00:00Z"
            })))
            .expect(1)
            .create_async()
            .await;
        let client = BookClient::connect(server.url().as_str())
            .await
            .expect("client");
        seed_tokens(&client).await;
        let book: serde_json::Value = client
            .post_file_query(
                "/api/books/upload",
                &[("title", "三体"), ("author", "刘慈欣"), ("format", "epub")],
                &file,
                "application/octet-stream",
                Queue::Background,
            )
            .await
            .expect("upload 回 200 Book 实体");
        assert_eq!(book.get("id").and_then(|v| v.as_str()), Some("b1"));
        assert_eq!(book.get("title").and_then(|v| v.as_str()), Some("三体"));
        assert_eq!(book.get("fileSize").and_then(|v| v.as_i64()), Some(4242));
        m.assert_async().await;
    }

    /// upload dedup 跨用户误冲突（D-BOO-02）：409 CONFLICT 信封 → BookError::Conflict
    /// （上层据此提示「重命名或换格式重试」）。
    #[tokio::test]
    async fn upload_conflict_maps_409() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/books/upload")
            // mockito path 匹配走 path_and_query（含 query）：无 match_query 时带
            // query 的请求将不匹配而落 501——本测试关注 409 映射，query 任意。
            .match_query(mockito::Matcher::Any)
            .with_status(409)
            .with_header("content-type", "application/json")
            .with_body(err_envelope("CONFLICT", "同名同大小书籍已存在"))
            .expect(1)
            .create_async()
            .await;
        let client = BookClient::connect(server.url().as_str())
            .await
            .expect("client");
        seed_tokens(&client).await;
        let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("book-upload-fixture"))
            .expect("tempdir in policy dir");
        let file = dir.path().join("dup.epub");
        std::fs::write(&file, b"dup").expect("write fixture");
        let err = client
            .post_file_query::<serde_json::Value>(
                "/api/books/upload",
                &[("title", "三体"), ("author", "刘慈欣"), ("format", "epub")],
                &file,
                "application/octet-stream",
                Queue::Background,
            )
            .await
            .expect_err("dedup 命中应 409");
        assert!(
            matches!(err, BookError::Conflict(ref m) if m.contains("操作冲突")),
            "实际: {err:?}"
        );
        m.assert_async().await;
    }

    /// shelf 检索契约回归（盘点 §3 shelf 行）：GET /api/books?q/limit/offset →
    /// Host data={items:[Book…],limit,offset}（**无 total**）。query 三元组匹配钉死
    /// 传参形态；响应原样反序列化（client 层不识分页语义，深翻页归 M7-c）。
    #[tokio::test]
    async fn shelf_get_query_returns_items_without_total() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/books")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("q".into(), "三体".into()),
                mockito::Matcher::UrlEncoded("limit".into(), "2".into()),
                mockito::Matcher::UrlEncoded("offset".into(), "0".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "items": [
                    {"id":"b1","userId":"u1","title":"三体","author":"刘慈欣","format":"epub","objectKey":"books/b1.epub","fileSize":4242,"createdAt":"2026-11-29T10:00:00Z"},
                    {"id":"b2","userId":"u1","title":"三体II·黑暗森林","author":"刘慈欣","format":"epub","objectKey":"books/b2.epub","fileSize":5151,"createdAt":"2026-11-28T10:00:00Z"}
                ],
                "limit": 2,
                "offset": 0
            })))
            .expect(1)
            .create_async()
            .await;
        let client = BookClient::connect(server.url().as_str())
            .await
            .expect("client");
        seed_tokens(&client).await;
        let page: serde_json::Value = client
            .get_query(
                "/api/books",
                &[("q", "三体"), ("limit", "2"), ("offset", "0")],
                Queue::Interactive,
            )
            .await
            .expect("shelf 检索");
        let items = page.get("items").and_then(|v| v.as_array()).expect("items");
        assert_eq!(items.len(), 2);
        assert!(page.get("total").is_none(), "响应无 total（T-BOO-05）");
        assert_eq!(
            page.get("limit").and_then(|v| v.as_i64()),
            Some(2),
            "limit 原样回包"
        );
        m.assert_async().await;
    }

    /// read 直链契约回归（盘点 §3 read 行）：GET /api/books/{id}/read → Host data=
    /// presign JSON `{bookId,format,url,expiresInSeconds}`（TTL 900s；非 206 二进制，
    /// Range 客户端自理）。
    #[tokio::test]
    async fn read_returns_presign_json() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/books/b1/read")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "bookId": "b1",
                "format": "epub",
                "url": "https://s3.example/books/b1.epub?X-Amz-Signature=abc",
                "expiresInSeconds": 900
            })))
            .expect(1)
            .create_async()
            .await;
        let client = BookClient::connect(server.url().as_str())
            .await
            .expect("client");
        seed_tokens(&client).await;
        let link: serde_json::Value = client
            .get("/api/books/b1/read", Queue::Interactive)
            .await
            .expect("read presign JSON");
        assert_eq!(link.get("bookId").and_then(|v| v.as_str()), Some("b1"));
        assert_eq!(
            link.get("expiresInSeconds").and_then(|v| v.as_i64()),
            Some(900),
            "TTL 900s（T-BOO-02）"
        );
        assert!(link
            .get("url")
            .and_then(|v| v.as_str())
            .is_some_and(|u| u.starts_with("https://")));
        m.assert_async().await;
    }

    /// progress GET 无记录默认形态（盘点 §3 progress GET 行，verified）：Host data=
    /// `{bookId,position 空串,percent:0}`（非 404，非错误）——客户端按默认零进度呈现。
    #[tokio::test]
    async fn progress_get_default_when_unread() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/books/b2/progress")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "bookId": "b2",
                "position": "",
                "percent": 0
            })))
            .expect(1)
            .create_async()
            .await;
        let client = BookClient::connect(server.url().as_str())
            .await
            .expect("client");
        seed_tokens(&client).await;
        let progress: serde_json::Value = client
            .get("/api/books/b2/progress", Queue::Interactive)
            .await
            .expect("progress 默认态");
        assert_eq!(progress.get("percent").and_then(|v| v.as_i64()), Some(0));
        assert_eq!(
            progress.get("position").and_then(|v| v.as_str()),
            Some(""),
            "无记录 position 空串"
        );
        m.assert_async().await;
    }

    /// progress PUT 契约回归（盘点 §3 progress PUT 行，verified）：JSON 体
    /// `{position,percent}` → Host data=ack 非实体 `{bookId,saved:true}`。
    #[tokio::test]
    async fn progress_put_ack_non_entity() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("PUT", "/api/books/b1/progress")
            .match_body(mockito::Matcher::PartialJson(serde_json::json!({
                "position": "chap-3",
                "percent": 42
            })))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "bookId": "b1",
                "saved": true
            })))
            .expect(1)
            .create_async()
            .await;
        let client = BookClient::connect(server.url().as_str())
            .await
            .expect("client");
        seed_tokens(&client).await;
        let ack: serde_json::Value = client
            .put_json(
                "/api/books/b1/progress",
                &serde_json::json!({"position": "chap-3", "percent": 42}),
                Queue::Interactive,
            )
            .await
            .expect("progress PUT ack");
        assert_eq!(ack.get("saved").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(ack.get("bookId").and_then(|v| v.as_str()), Some("b1"));
        m.assert_async().await;
    }

    /// 204 无体回归（DELETE 冻结构动词）：mockito 204 空响应（无 content-type，同
    /// learn/music 配法）→ `Ok(None)`。钉住 net Host 信封对 204 空体落
    /// `Internal("（HTTP 204）")` 后本层的回收口径——该分支若被删，本测试转红。
    /// 合成路径 `/api/books/_frozen-verb`（book 在役零 DELETE，不指涉契约路由）。
    #[tokio::test]
    async fn delete_req_204_no_content_maps_none() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("DELETE", "/api/books/_frozen-verb")
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let client = BookClient::connect(server.url().as_str())
            .await
            .expect("client");
        seed_tokens(&client).await;
        let out: Option<serde_json::Value> = client
            .delete_req("/api/books/_frozen-verb", Queue::Interactive)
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
        let decode: Result<Option<serde_json::Value>, BookError> =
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
        let internal_204: Result<Option<serde_json::Value>, BookError> =
            settle_delete(Err(NetError::Internal(String::from("（HTTP 204）"))));
        assert!(internal_204.unwrap().is_none());
    }
}
