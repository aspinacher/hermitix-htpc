// book client request opts (rule-22 split)
#[allow(unused_imports)]
use super::error::BookError;
#[allow(unused_imports)]
use hermitix_net::{Queue, RequestOpts};
#[allow(unused_imports)]
use serde::Serialize;
#[allow(unused_imports)]
use std::path::Path;

/// 请求选项快捷构造（B1：域不直依赖 reqwest/http crate；`"GET"` 等字面量经 FromStr
/// 推断 Method 类型，同 lobby 口径）。auth 默认 `Bearer`（net 从 TokenStore 注入）。
pub fn verb_opts(verb: &str, path: &str, queue: Queue) -> RequestOpts {
    RequestOpts::new(verb.parse().expect("HTTP 方法字面量"), path, queue)
}

/// GET 选项（信封形态由 net::envelope_for_path 按 path 自动判定：/api/books/* → Host）。
pub fn get_opts(path: &str, queue: Queue) -> RequestOpts {
    verb_opts("GET", path, queue)
}

/// GET + query 选项（shelf 的 q/limit/offset 等参数由调用方传入，原样拼接不做语义解释；
/// 盘点 §3 shelf 行：limit 默认 50 clamp 1..500、offset 默认 0、q LIKE 匹配无 total）。
pub fn get_query_opts(path: &str, params: &[(&str, &str)], queue: Queue) -> RequestOpts {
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
pub fn post_json_opts<B: Serialize>(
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
pub fn put_json_opts<B: Serialize>(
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
pub fn post_file_query_opts(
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
pub fn delete_opts(path: &str, queue: Queue) -> RequestOpts {
    verb_opts("DELETE", path, queue)
}
