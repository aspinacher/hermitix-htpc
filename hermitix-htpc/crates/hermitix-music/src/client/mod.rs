//! client（M6-b：music-client-worker 施工）：music 域客户端门面（net 收敛态）
//! = 五动词组 + auth（login/pair）+ discovery（候选薄化层）。
//! 范本 learn M5-b client/mod.rs / vision M4-b client/mod.rs（同构迁移）。
//!
//! 铁律 B1/B3：域禁 import reqwest/mdns-sd/tungstenite/libmpv/async-std；一切 HTTP
//! 经 `hermitix_net::ApiClient`（双信封解析 / 401 单飞刷新 / 四队列限流）。
//!
//! 契约锚点（事实来源=docs/需求文档/领域细分/音乐领域/契约盘点.md：注册 14 条 + gap 1）：
//! - 信封：14 注册路由全部 Host 宿主信封 `{code,message,data,traceId}`（成功 code="ok"），
//!   全部 Bearer；net `envelope_for_path` 已按域判定（/api/music/* 与 /api/auth/* 同判
//!   Host，net client.rs 单测钉死），本层不手动判信封。
//! - 动词面（依赖随真消费点进场纪律）：music 在役契约零裸字节上传 / 零 presign PUT
//!   消费点 → 通用动词只做五个：`get`/`get_query`/`post_json`/`put_json`/`delete_req`；
//!   **禁实现** post_raw/post_raw_query/stream_get/put_presigned（music 无 upload/raw
//!   端点；`GET /api/music/track/{id}/stream` 回 presign JSON
//!   `{trackId,url,expiresInSeconds}`——**非 206 二进制流**，Range 由客户端对 S3 直链
//!   自理 → 经 get_query 承接；音频二进制拉取归 M6-c 业务层 net::download）。
//! - SCAN：POST /api/music/scan → 同步回 MusicScanService.Result{prefix,objects,added,
//!   refreshed,skipped}（**非 202 异步态**；非法 JSON body→400）→ post_json 承接，
//!   T 由 M6-c 业务层自备 serde。
//! - 分页/检索（D-MUS-01）：tracks GET = `{items:[Track…],limit,offset}` **无 total**；
//!   limit 默认 50 clamp 1..500、offset 默认 0、q 为 title/artist/album LIKE 联查、
//!   无 user_id 过滤全库可见 → client 层不识分页/筛选语义，参数由调用方经 params
//!   传入只拼 query（同 vision limit/offset 口径精神）。
//! - 三级浏览：artists / artists/{id}/albums / albums/{id}/tracks 均回 data=[实体…]
//!   （空白 id→400；ORDER BY name / ORDER BY track_no,title）→ get/get_query 承接。
//! - 收藏：favorites GET 回 data=[Track…]（联查 favorite_time ORDER BY created_at
//!   DESC）；POST 回 **ack 非实体** `{favorited:true,trackId}`（入参 {trackId}，
//!   countByUser 判重后幂等静默；曲目不存在 404）；DELETE {trackId} → 204 无体。
//! - 播放列表：GET 回 data=[Playlist…]（ORDER BY created_at DESC）；POST 回
//!   **200 Playlist 实体（非 201）**（入参 {name} 无 track_ids）；DELETE {id} → 204
//!   无体（级联删曲目）；POST {id}/tracks 回 ack `{playlistId,trackId,position}`
//!   （position=max+1 从 1 递增；同一 trackId 可重复入队 D-MUS-03；歌单/曲目不存在
//!   各 404）；DELETE {id}/tracks/{trackId} → 204 无体（一次删全部同曲目行）。
//! - DELETE 双形态（盘点 §3 逐条核对）：204 无体 3 条（favorites/{trackId}、
//!   playlists/{id}、playlists/{id}/tracks/{trackId}）；music 在役 DELETE 全部 204，
//!   有体回包均走 POST（ack/实体）→ delete_req 只做通用双形态承接，具体语义归
//!   M6-c 业务层。
//! - 错误码集（盘点 §1）：400（空白 id/非法 body）/401/404；实测无 409/410/422，
//!   但 net_to_music 仍全映射防未知错。
//! - 登录态：一切经 TokenStore（net ApiClient 内部 401 单飞 refresh），不建第二套缓存；
//!   auth（login/pair）复用全域 /api/auth/* 路由（同 media/vision/learn 实证），music
//!   自身 14 路由无 auth 端点。
//! - planned 端点 5 条（服务端零端点 → 客户端**禁实现、禁预留死代码**，仅在此登记）：
//!   `GET /api/music/tracks/{id}/lyrics`（MUS-15 gap 行；客户端 LRC 内嵌/同目录兜底，
//!   详见 lib.rs）、`GET /api/music/playlists/{id}/tracks`（歌单内容读取；
//!   PlaylistMapper.listTracks 已实现未曝露）、`PUT /api/music/playlists/{id}/tracks`
//!   （批量 position 重排；delete+re-add 兜底具破坏性，D-MUS-03 语境更劣，不做无服务端
//!   假闭环）、`PUT /api/music/tracks/{id}/rating`（0~5；FM-MUS-06 客户端本地兜底）、
//!   `POST/DELETE /api/music/tracks/{id}/tags`（标签；Track 15 字段无 rating/tags）。

pub mod auth;
pub mod discovery;

use std::sync::Arc;

use serde::Serialize;
use thiserror::Error;
use url::Url;

use hermitix_net::{
    discovery as net_discovery, ApiClient, DomainLimiter, NetError, Queue, RequestOpts, TokenStore,
};

/// music 域统一错误（盘点 §1 错误码表 → 域层变体；上层只 match 本枚举，
/// `user_message` 供 UI 直接展示，不解析 HTTP 细节）。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MusicError {
    /// 404 资源不存在（曲目/歌单/艺人/专辑不存在，空白 id→400 不在此列）：空态提示。
    #[error("资源不存在: {0}")]
    NotFound(String),
    /// 409 冲突：刷新重试（music 窄错误码集未实测 409，同族保留）。
    #[error("操作冲突: {0}")]
    Conflict(String),
    /// 400 参数错误：表单级，透传服务端 message（空白 id/非法 JSON body，盘点 §3）。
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
    /// 502 外部依赖失败：降级提示（音频字节拉取经 S3 直链，降级归业务层展示）。
    #[error("外部依赖失败: {message}")]
    External { service: String, message: String },
    /// 500 / 传输层 / 客户端内部：兜底提示（文案即 Display，见各变体构造点）。
    #[error("{0}")]
    Internal(String),
}

impl MusicError {
    /// 面向上层 UI 的文案（与 `NetError::user_message` 同口径：Display 即文案）。
    pub fn user_message(&self) -> String {
        self.to_string()
    }
}

/// net 错误 → music 域错误（盘点 §1 错误码表分类 → MusicError 变体；派工单冻结构口径，
/// 与 learn `net_to_learn` / vision `net_to_vision` 同族逐变体映射）：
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
/// 补充口径（冻结构表未列）：`UnknownEntity`（sync 域专用错，music 读路由 v1 全量直连
/// HTTP、实体未注册同步名单）归 `Validation("同步实体无法识别")`——防误入 Internal。
pub fn net_to_music(e: NetError) -> MusicError {
    match e {
        NetError::NotFound => MusicError::NotFound(String::from("资源不存在")),
        NetError::Conflict => MusicError::Conflict(String::from("操作冲突，请刷新后重试")),
        NetError::Validation(m) => MusicError::Validation(m),
        NetError::Unauthorized => MusicError::Unauthorized,
        NetError::Forbidden => MusicError::Forbidden,
        NetError::RateLimited { retry_after } => MusicError::RateLimited {
            retry_after_secs: retry_after,
        },
        NetError::External => MusicError::External {
            service: String::new(),
            message: String::from("外部依赖失败"),
        },
        NetError::Internal(m) => MusicError::Internal(m),
        NetError::Gone => MusicError::Validation(String::from("配对已过期，请重新发起")),
        NetError::Unreachable => MusicError::Internal(String::from("无法连接服务端")),
        NetError::Timeout => MusicError::Internal(String::from("连接超时")),
        NetError::Decode => MusicError::Internal(String::from("响应解析失败")),
        NetError::RefreshFailed => MusicError::Internal(String::from("登录状态已失效，请重新登录")),
        NetError::Aborted => MusicError::Internal(String::from("已取消")),
        NetError::Busy => MusicError::Internal(String::from("请求队列繁忙")),
        NetError::UnknownEntity => MusicError::Validation(String::from("同步实体无法识别")),
    }
}

/// 信封 data/Raw 顶层 → 域 DTO 反序列化失败（盘点 §1：实体由调用方 DTO 承接）。
/// 归 `Internal("响应解析失败: …")`（与 `NetError::Decode` 同语义，不冒泡 serde 细节）。
fn decode_err(e: serde_json::Error) -> MusicError {
    MusicError::Internal(format!("响应解析失败: {e}"))
}

/// 请求选项快捷构造（B1：域不直依赖 reqwest/http crate；`"GET"` 等字面量经 FromStr
/// 推断 Method 类型，同 lobby 口径）。auth 默认 `Bearer`（net 从 TokenStore 注入）。
fn verb_opts(verb: &str, path: &str, queue: Queue) -> RequestOpts {
    RequestOpts::new(verb.parse().expect("HTTP 方法字面量"), path, queue)
}

/// GET 选项（信封形态由 net::envelope_for_path 按 path 自动判定：/api/music/* → Host）。
fn get_opts(path: &str, queue: Queue) -> RequestOpts {
    verb_opts("GET", path, queue)
}

/// GET + query 选项（tracks 的 limit/offset/q 等参数由调用方传入，原样拼接不做语义解释；
/// 盘点 §3：limit 默认 50 clamp 1..500、offset 默认 0、q LIKE 联查全库可见 D-MUS-01）。
fn get_query_opts(path: &str, params: &[(&str, &str)], queue: Queue) -> RequestOpts {
    let mut opts = get_opts(path, queue);
    for &(key, value) in params {
        opts = opts.query(key, value);
    }
    opts
}

/// POST JSON 体选项（body 序列化失败 = 调用方 DTO 不可序列化，归 Internal）。
/// music POST 消费点：/scan（同步扫描回 Result）、/favorites（ack）、/playlists
/// （200 实体）、/playlists/{id}/tracks（ack position）。
fn post_json_opts<B: Serialize>(
    path: &str,
    body: &B,
    queue: Queue,
) -> Result<RequestOpts, MusicError> {
    let payload = serde_json::to_value(body)
        .map_err(|e| MusicError::Internal(format!("请求体序列化失败: {e}")))?;
    Ok(verb_opts("POST", path, queue).body(payload))
}

/// PUT JSON 体选项（同 post_json_opts）。music 在役 14 路由**零 PUT 消费点**（rating
/// PUT 属 planned 禁实现端点，见模块头登记）——本动词为门面冻结构保留：服务端扩展 PUT
/// 路由后调用方透传即可，本层零改。
fn put_json_opts<B: Serialize>(
    path: &str,
    body: &B,
    queue: Queue,
) -> Result<RequestOpts, MusicError> {
    let payload = serde_json::to_value(body)
        .map_err(|e| MusicError::Internal(format!("请求体序列化失败: {e}")))?;
    Ok(verb_opts("PUT", path, queue).body(payload))
}

/// DELETE 选项（有无响应体由服务端端点决定，见 `delete_req` 双形态注释；music 在役
/// DELETE 三条全部 204 无体）。
fn delete_opts(path: &str, queue: Queue) -> RequestOpts {
    verb_opts("DELETE", path, queue)
}

/// music 域服务端客户端（net 收敛态）：内部持 `ApiClient`（+ TokenStore + DomainLimiter），
/// Host 信封解析 / 401 单飞刷新 / 四队列限流全部由 net 执行器负责。字段私有；透传逃逸口
/// 见 `api()`（M6-c 业务层自行组装 opts 的边缘场景）。
pub struct MusicClient {
    api: ApiClient,
    tokens: Arc<TokenStore>,
}

impl MusicClient {
    /// 构造（范本 lobby AuthAdapter::new）：地址经 `net::discovery::normalize_base_url`
    /// 补 scheme 与 B-11 默认端口 47850、去尾斜杠；**非法输入报 Validation**（不静默
    /// 回落默认地址）。TokenStore::new + DomainLimiter::new + ApiClient::new 装配。
    pub async fn connect(base_url: &str) -> Result<Self, MusicError> {
        // 自建令牌库的默认路径委托共享构造（2026-12-05 音乐域 app 曲库桥；
        // 与 connect_with_tokens 同一装配，mirror media/vision 范式）。
        Self::connect_with_tokens(base_url, Arc::new(TokenStore::new())).await
    }

    /// 以**既有令牌库**构造（2026-12-05：登录会话共享——app 音乐桥把 lobby
    /// AuthAdapter::tokens() 的 Arc<TokenStore> 传入，music 域请求与登录会话
    /// 共用同一快照源；net 401 单飞刷新对两个 ApiClient 同源生效）。
    /// 每客户端仍持独立 DomainLimiter（限流器按域实例隔离，令牌才是会话共享面）。
    pub async fn connect_with_tokens(
        base_url: &str,
        tokens: Arc<TokenStore>,
    ) -> Result<Self, MusicError> {
        let normalized = net_discovery::normalize_base_url(base_url)
            .ok_or_else(|| MusicError::Validation(format!("服务端地址无法解析: {base_url}")))?;
        // Url 构造经 FromStr 推断（url 依赖 M6-b 随 client 层补入，R2 域白名单内）。
        // normalize 已保证可解析，parse 失败只可能是极端竞态，按 Validation 归一口径。
        let url = normalized
            .parse()
            .map_err(|_| MusicError::Validation(format!("服务端地址无法解析: {normalized}")))?;
        let api = ApiClient::new(url, Arc::clone(&tokens), Arc::new(DomainLimiter::new()));
        Ok(MusicClient { api, tokens })
    }

    /// 逃逸口：透传 `RequestOpts` 给 net 执行器（门面未覆盖的场景由调用方自行组装 opts）。
    pub fn api(&self) -> &ApiClient {
        &self.api
    }

    /// 令牌库句柄（net 401 单飞与 M6-c 直链 ?token 场景共用同一快照源）。
    pub fn tokens(&self) -> Arc<TokenStore> {
        Arc::clone(&self.tokens)
    }

    /// 规范化后的 base_url（connect 归一结果；候选切换展示用）。
    pub fn base_url(&self) -> &Url {
        self.api.base_url()
    }

    /// 通用 GET（默认 Bearer；/api/music/* 一律 Host 信封由 net 自动判定）。
    /// 读侧 T 反序列化的是 Host data 实体（Artist/Album/Track/Playlist/List<实体>），
    /// DTO 由调用方（M6-c 业务层）自备 serde（实体 camelCase 平铺）。
    pub async fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        queue: Queue,
    ) -> Result<T, MusicError> {
        let data = self
            .api
            .request(get_opts(path, queue))
            .await
            .map_err(net_to_music)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 GET + query（tracks 的 limit/offset/q 等筛选参数原样拼接；不识分页语义——
    /// limit 默认 50 clamp 1..500、offset 默认 0 均为服务端口径，D-MUS-01）。
    pub async fn get_query<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        params: &[(&str, &str)],
        queue: Queue,
    ) -> Result<T, MusicError> {
        let data = self
            .api
            .request(get_query_opts(path, params, queue))
            .await
            .map_err(net_to_music)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 POST（JSON 体）：/scan 同步回 Scan Result（非 202 异步态）、/favorites 回
    /// ack `{favorited:true,trackId}`、/playlists 回 200 Playlist 实体（非 201）、
    /// /playlists/{id}/tracks 回 ack `{playlistId,trackId,position}`。
    pub async fn post_json<T: serde::de::DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
        queue: Queue,
    ) -> Result<T, MusicError> {
        let opts = post_json_opts(path, body, queue)?;
        let data = self.api.request(opts).await.map_err(net_to_music)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// 通用 PUT（JSON 体；冻结构保留）：music 在役 14 路由零 PUT 消费点（rating 属
    /// planned 禁实现端点，见模块头登记）；服务端扩展后调用方透传即可。
    pub async fn put_json<T: serde::de::DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
        queue: Queue,
    ) -> Result<T, MusicError> {
        let opts = put_json_opts(path, body, queue)?;
        let data = self.api.request(opts).await.map_err(net_to_music)?;
        serde_json::from_value(data).map_err(decode_err)
    }

    /// DELETE（盘点 §3 双形态逐条核对）：music 在役 DELETE 三条——
    /// favorites/{trackId}、playlists/{id}、playlists/{id}/tracks/{trackId}——
    /// 均 **204 无体**（后两者幂等：不存在也 204）→ `Ok(None)`；双形态的 `Some(T)`
    /// 分支为通用承接（服务端后续若有体回包时调用方按 T 解析，本层零改）。
    ///
    /// 注（Host 信封实测口径，勿照抄早期注释）：net `parse_host_envelope` **无**
    /// 2xx 空体分支（该分支只在 `parse_raw_envelope`，media Raw 域 MEDIA-33），
    /// 204 空体 JSON 解析失败 → 落 `classify_status` 兜底 `Internal("（HTTP 204）")`。
    /// 本层按 DELETE 幂等口径（不存在也 204=服务端视角已达成）回收为 `Ok(None)`，
    /// 调用方零重复；该 Internal 文案仅由 204 产生，无误收真内部错误之虞。
    /// 传输层 `NetError::Decode`（响应体截断/分块编码非法等，**状态码不可见**——
    /// Host 路径 `parse_host_envelope` 任何 JSON 失败都落 `classify_status`，
    /// Decode 只能来自 net `map_send_error` 的 `e.is_decode()`）按**真错误透传**：
    /// 误回收为 `Ok(None)` 会把「服务端 5xx 的响应体读失败」粉饰为删除成功假象
    /// （2026-11-29 跨域修正，learn/book/vision 同款收敛；media 为 Raw 信封，
    /// `parse_raw_envelope` 的 Decode 恒在 2xx 分支内、语义不同故保留）。
    pub async fn delete_req<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        queue: Queue,
    ) -> Result<Option<T>, MusicError> {
        settle_delete(self.api.request(delete_opts(path, queue)).await)
    }
}

/// DELETE 双形态结果落定（Host 信封；learn/book/vision 同款收敛，勿分叉）：
/// `Ok(Null)`（Raw 域 204 直出/有体 null）与 `Internal("（HTTP 204）")`（Host 204
/// 空体兜底）同按 DELETE 幂等口径回收 `Ok(None)`；其余一切——含传输层
/// `NetError::Decode`——按真错误透传（判定依据见 `delete_req` 注释与回归
/// `settle_delete_transport_decode_surfaces_error`）。
fn settle_delete<T: serde::de::DeserializeOwned>(
    result: Result<serde_json::Value, NetError>,
) -> Result<Option<T>, MusicError> {
    match result {
        Ok(data) if data.is_null() => Ok(None),
        Ok(data) => serde_json::from_value(data).map(Some).map_err(decode_err),
        Err(NetError::Internal(ref m)) if m == "（HTTP 204）" => Ok(None),
        Err(e) => Err(net_to_music(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // 仅测试断言之用（默认 auth 形态断言）：生产构建不经此路径。
    use hermitix_net::AuthMode;
    use hermitix_net::UserInfo;

    /// net_to_music 全变体映射表（盘点 §1 错误码表 → MusicError；实测枚举逐变体断言）。
    #[test]
    fn net_error_maps_full_variant_table() {
        assert_eq!(
            net_to_music(NetError::NotFound),
            MusicError::NotFound(String::from("资源不存在"))
        );
        assert_eq!(
            net_to_music(NetError::Conflict),
            MusicError::Conflict(String::from("操作冲突，请刷新后重试"))
        );
        assert_eq!(
            net_to_music(NetError::Validation(String::from("专辑 id 不能为空"))),
            MusicError::Validation(String::from("专辑 id 不能为空"))
        );
        assert_eq!(
            net_to_music(NetError::Unauthorized),
            MusicError::Unauthorized
        );
        assert_eq!(net_to_music(NetError::Forbidden), MusicError::Forbidden);
        assert_eq!(
            net_to_music(NetError::RateLimited {
                retry_after: Some(9)
            }),
            MusicError::RateLimited {
                retry_after_secs: Some(9)
            }
        );
        assert_eq!(
            net_to_music(NetError::RateLimited { retry_after: None }),
            MusicError::RateLimited {
                retry_after_secs: None
            }
        );
        // 429 秒数必须保留（Retry-After 退避首选依据）
        assert_eq!(
            net_to_music(NetError::External),
            MusicError::External {
                service: String::new(),
                message: String::from("外部依赖失败")
            }
        );
        assert_eq!(
            net_to_music(NetError::Internal(String::from("boom（traceId t1）"))),
            MusicError::Internal(String::from("boom（traceId t1）"))
        );
        // pair TTL 60s：410 → Validation「配对已过期」（music 错误码集无 410，仍映射防未知错）
        assert_eq!(
            net_to_music(NetError::Gone),
            MusicError::Validation(String::from("配对已过期，请重新发起"))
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
            let mapped = net_to_music(net_err.clone());
            assert_eq!(
                mapped,
                MusicError::Internal(String::from(want)),
                "{net_err:?} 应落 Internal({want})"
            );
        }
        // 补充口径：UnknownEntity（sync 域专用；music 读路由 v1 全量直连 HTTP）
        // → Validation
        assert_eq!(
            net_to_music(NetError::UnknownEntity),
            MusicError::Validation(String::from("同步实体无法识别"))
        );
    }

    /// user_message = Display（UI 直接展示，不解析内部结构）。
    #[test]
    fn user_message_is_display_text() {
        assert_eq!(
            MusicError::NotFound(String::from("歌单不存在")).user_message(),
            "资源不存在: 歌单不存在"
        );
        assert_eq!(
            MusicError::RateLimited {
                retry_after_secs: Some(3)
            }
            .user_message(),
            "请求过于频繁，请稍后重试"
        );
        assert_eq!(
            MusicError::Internal(String::from("无法连接服务端")).user_message(),
            "无法连接服务端"
        );
    }

    /// connect 的 URL 归一（B-11：补 scheme + 47850 默认端口、去尾斜杠）。
    #[tokio::test]
    async fn connect_normalizes_base_url() {
        let client = MusicClient::connect("192.168.1.10").await.expect("connect");
        assert_eq!(client.base_url().as_str(), "http://192.168.1.10:47850/");
        let tls = MusicClient::connect("https://nas.example/")
            .await
            .expect("connect");
        assert_eq!(tls.base_url().as_str(), "https://nas.example/");
        let custom = MusicClient::connect("  http://10.0.0.5:8080 ")
            .await
            .expect("connect");
        assert_eq!(custom.base_url().as_str(), "http://10.0.0.5:8080/");
    }

    /// connect 对非法/空输入报 Validation（不静默回落默认地址）。
    #[tokio::test]
    async fn connect_rejects_garbage_with_validation() {
        for bad in ["   ", ":::", "http://"] {
            // ApiClient 无 Debug（reqwest 客户端句柄），用 err() 取错不要求 Ok 型 Debug
            let err = MusicClient::connect(bad).await.err().expect("坏地址应报错");
            assert!(
                matches!(err, MusicError::Validation(ref m) if m.contains("无法解析")),
                "{bad:?} → {err:?}"
            );
        }
    }

    /// 请求选项助手组装的 opts 形态（method/path/queue/auth/body/query；music 五动词面，
    /// 零 raw/stream 形态——raw_body/stream 恒缺位）。
    #[test]
    fn request_opts_helpers_shape() {
        let o = get_opts("/api/music/artists", Queue::Interactive);
        assert_eq!(o.method.as_str(), "GET");
        assert_eq!(o.path, "/api/music/artists");
        assert_eq!(o.queue, Queue::Interactive);
        assert_eq!(o.auth, AuthMode::Bearer, "默认 Bearer（net 自动注入）");
        assert!(o.body.is_none() && o.raw_body.is_none() && o.query.is_empty() && !o.stream);

        // 盘点 §3 tracks 行：limit 默认 50 clamp 1..500、offset 默认 0、q LIKE 联查
        // 全库可见（D-MUS-01）——调用方透传，client 层只按传入序拼 query 不识语义
        let o = get_query_opts(
            "/api/music/tracks",
            &[("limit", "50"), ("offset", "100"), ("q", "周杰伦")],
            Queue::Interactive,
        );
        assert_eq!(o.method.as_str(), "GET");
        assert_eq!(
            o.query,
            vec![
                (String::from("limit"), String::from("50")),
                (String::from("offset"), String::from("100")),
                (String::from("q"), String::from("周杰伦")),
            ],
            "query 按传入序拼接（编码在 net build_url 才发生）"
        );

        // 盘点 §3 scan 行：同步回 Result（非 202 异步态）
        let o = post_json_opts(
            "/api/music/scan",
            &serde_json::json!({"prefix": "music/"}),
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
            Some("music/")
        );

        // 盘点 §3 playlists POST 行：入参 {name} 无 track_ids，回 200 实体（非 201）
        let o = post_json_opts(
            "/api/music/playlists",
            &serde_json::json!({"name": "夜跑"}),
            Queue::Interactive,
        )
        .expect("post opts");
        assert_eq!(o.method.as_str(), "POST");
        assert!(o.body.is_some());

        // 在役 14 路由零 PUT 消费点（rating PUT 属 planned 禁实现端点）——put_json 为冻
        // 结构动词保留，opts 形态以合成路径抽验，不指涉任何契约路由
        let o = put_json_opts(
            "/api/music/_frozen-verb",
            &serde_json::json!({"name": "x"}),
            Queue::Interactive,
        )
        .expect("put opts");
        assert_eq!(o.method.as_str(), "PUT");
        assert!(o.body.is_some());

        // 在役 DELETE 三条全部 204 无体（favorites/{trackId}、playlists/{id}、
        // playlists/{id}/tracks/{trackId}）
        let o = delete_opts("/api/music/favorites/{trackId}", Queue::Interactive);
        assert_eq!(o.method.as_str(), "DELETE");
        assert_eq!(o.path, "/api/music/favorites/{trackId}");
        let o = delete_opts("/api/music/playlists/{id}", Queue::Interactive);
        assert_eq!(o.path, "/api/music/playlists/{id}");
        let o = delete_opts(
            "/api/music/playlists/{id}/tracks/{trackId}",
            Queue::Interactive,
        );
        assert_eq!(o.path, "/api/music/playlists/{id}/tracks/{trackId}");
    }

    /// 门面五动词冻结构（编译期存在性佐证）：引用即存在；async 泛型方法作 fn item
    /// 取值不触发生成代码。四禁词动词（裸字节/上传/流式/presign PUT）若被实现即违背
    /// 派工单，禁词实现的 grep/编译期佐证见下一测试。
    #[test]
    fn frozen_five_verb_surface_compiles() {
        let _ = MusicClient::get::<serde_json::Value>;
        let _ = MusicClient::get_query::<serde_json::Value>;
        let _ = MusicClient::post_json::<serde_json::Value, serde_json::Value>;
        let _ = MusicClient::put_json::<serde_json::Value, serde_json::Value>;
        let _ = MusicClient::delete_req::<serde_json::Value>;
    }

    /// 禁词零命中自证：client 三文件源码（include_str 编译期载入）不得出现四禁词动词的
    /// **实现**（`fn <verb>` 形态；doc 注释登记 planned 除外），也不得出现本批禁用语样
    /// （拼接构造见下，防自检自命中）。
    /// 检索针以拼接构造，防本测试自源码命中 include_str 自检。
    #[test]
    fn sources_carry_no_forbidden_verb_impls() {
        // 检索针拼接（防自检自命中；针样 = 四禁词动词名，注释不复述其完整拼写）
        let verbs = ["post", "_raw_query", "stream", "_presigned"];
        let needles = [
            format!("fn {}_raw", verbs[0]),
            format!("fn {}{}", verbs[0], verbs[1]),
            format!("fn {}_get", verbs[2]),
            format!("fn {}{}", verbs[2], verbs[3]),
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

    /// 204 无体回归（music 在役 DELETE 三条全 204）：mockito 204 空响应（无
    /// content-type，同 learn 配法）→ `Ok(None)`。钉住 net Host 信封对 204 空体
    /// 落 `Internal("（HTTP 204）")` 后本层的回收口径——该分支若被删，本测试转红。
    #[tokio::test]
    async fn delete_req_204_no_content_maps_none() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("DELETE", "/api/music/favorites/t1")
            .with_status(204)
            .expect(1)
            .create_async()
            .await;
        let client = MusicClient::connect(server.url().as_str())
            .await
            .expect("client");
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
        let out: Option<serde_json::Value> = client
            .delete_req("/api/music/favorites/t1", Queue::Interactive)
            .await
            .expect("204 无体应映射 Ok(None)，非 Err");
        assert!(out.is_none());
        m.assert_async().await;
    }

    /// D31 回归（Host DELETE 传输层 Decode 不得假成功）：`settle_delete` 纯函数
    /// 直击——`Err(NetError::Decode)`（net `map_send_error` 的 `e.is_decode()`，
    /// 响应体截断/分块非法、**状态码不可见**）必须透传为 `Err`，禁回收 Ok(None)
    /// （否则服务端 5xx 的响应体读失败被粉饰为删除成功）。Null 回收口径同测不变式。
    #[test]
    fn settle_delete_transport_decode_surfaces_error() {
        let decode: Result<Option<serde_json::Value>, MusicError> =
            settle_delete(Err(NetError::Decode));
        assert!(
            decode.is_err(),
            "传输层 Decode 状态码不可见，必须按真错误透传（禁 Ok(None) 假成功）"
        );
        // Null/204 两路径的 Ok(None) 回收口径保持（防改动误伤双形态承接）。
        assert!(
            settle_delete::<serde_json::Value>(Ok(serde_json::Value::Null))
                .unwrap()
                .is_none()
        );
        let internal_204: Result<Option<serde_json::Value>, MusicError> =
            settle_delete(Err(NetError::Internal(String::from("（HTTP 204）"))));
        assert!(internal_204.unwrap().is_none());
    }
}
