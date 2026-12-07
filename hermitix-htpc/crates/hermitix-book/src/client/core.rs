// book client core (rule-22 split)
#[allow(unused_imports)]
use super::error::*;
#[allow(unused_imports)]
use super::opts::*;
use hermitix_net::discovery as net_discovery;
#[allow(unused_imports)]
use hermitix_net::{ApiClient, DomainLimiter, NetError, Queue, RequestOpts, TokenStore};
#[allow(unused_imports)]
use serde::Serialize;
#[allow(unused_imports)]
use std::path::Path;
#[allow(unused_imports)]
use std::sync::Arc;
#[allow(unused_imports)]
use url::Url;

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
pub fn settle_delete<T: serde::de::DeserializeOwned>(
    result: Result<serde_json::Value, NetError>,
) -> Result<Option<T>, BookError> {
    match result {
        Ok(data) if data.is_null() => Ok(None),
        Ok(data) => serde_json::from_value(data).map(Some).map_err(decode_err),
        Err(NetError::Internal(ref m)) if m == "（HTTP 204）" => Ok(None),
        Err(e) => Err(net_to_book(e)),
    }
}
