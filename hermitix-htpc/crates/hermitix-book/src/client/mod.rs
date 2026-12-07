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

#[allow(unused_imports)]
use std::path::Path;
#[allow(unused_imports)]
use std::sync::Arc;

#[allow(unused_imports)]
use serde::Serialize;
#[allow(unused_imports)]
use thiserror::Error;
#[allow(unused_imports)]
use url::Url;

#[allow(unused_imports)]
use hermitix_net::{
    discovery as net_discovery, ApiClient, DomainLimiter, NetError, Queue, RequestOpts, TokenStore,
};

mod core;
mod error;
mod opts;

#[allow(unused_imports)]
pub use core::BookClient;
#[allow(unused_imports)]
pub use error::{net_to_book, BookError, SESSION_EXPIRED_MESSAGE};

#[path = "tests.rs"]
#[cfg(test)]
mod tests;
