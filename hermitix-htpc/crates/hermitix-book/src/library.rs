//! book.library：书库读侧业务模块（BOO-01 书库浏览 / BOO-24 想读清单 +
//! D-BOO-01/02 客户端兜底，M7-c 派工）。
//!
//! 范围（派工单口径，源=docs/需求文档/领域细分/书籍领域/契约盘点.md 6 路由 +
//! 03 卷 §4.4 book.db）：
//! - 书架浏览：GET /api/books 滚动翻页 upsert 入 books 镜像（响应**无 total**，
//!   满批续翻/短批终止，BOO-G07/T-BOO-05）+ GET /api/books/{id} 单册；本地优先读、
//!   离线兜底（D-BOO-01 读路径无 userId 隔离 → 共享库呈现，client 照发不过滤，
//!   终裁后只改查询不改表）；
//! - 上传入库：POST /api/books/upload = query title/author/format + raw octet-stream
//!   （T-BOO-03 销项，**非 multipart**）→ 回 **200 Book 实体（非 201）** upsert；
//! - D-BOO-02 客户端兜底：上传前本地预检（同 user_id 下 title+format+file_size 近似，
//!   `books::find_upload_duplicate`）+ 服务端 409 提示「重命名或换格式重试」；
//! - 格式闭集 pdf/epub（03 §4.4 DDL CHECK + 服务端 `normalizeFormat` 两端同值；
//!   **无 cbz**——布局稿 §4.4「reader EPUB/CBZ 渲染」文字与 DDL 冲突以 DDL 为准，
//!   登记待裁）；
//! - 作者分组：v_books_by_author 本地派生视图（服务端无 authors 实体、planned；
//!   镜像刷新后天然暖缓存，不入 outbox）；
//! - 想读清单 BOO-24：book_wants 本地累积（想读端点 planned、服务端先行，
//!   T-BOO-04）——add/remove/is/list 本地优先，不同步、不入 outbox；
//! - items 六列视图聚合读口（COM-04/COM-11；读口落业务层内联 SQL，music M6-c
//!   library.rs:531 先例，db 层零改动）。
//!
//! 本地优先口径（14:26 存储裁决）：服务端 MySQL+S3 = 唯一事实来源，books 全表 =
//! 缓存镜像；镜像刷新走读路径直连 HTTP（book 域 sync_outbox 当前无登记同步实体，
//! T-VIS-07 同款先例）。字节拉取一律 net::download（B1 全域唯一下载），本模块
//! 零自建 HTTP、零裸 reqwest。
//!
//! 范本：hermitix-music src/library.rs（M6-c）、hermitix-vision src/upload.rs（M4-c）。
//!
//! planned 端点（书签/笔记 annotations 4 + bookmarks 3、想读清单 3、书籍维护 2）：
//! 服务端零端点，本模块禁实现、禁预留死代码，登记归 client/mod.rs 模块头；
//! 书籍本地优先累积（bookmarks/book_wants/book_downloads）归 reader/本模块业务编排。

pub mod common;
pub mod dto;
pub mod projection;

pub use common::{
    db_err, local_precheck, normalize_format, validate_id, LocalReject, LOCAL_SNAPSHOT_LIMIT,
    MAX_UPLOAD_BYTES, SHELF_PAGE_LIMIT, UPLOAD_CONFLICT_HINT, UPLOAD_FORMATS,
};
pub use dto::{BookDto, BookListDto};
pub use projection::{book_from_dto, ItemRow};

#[path = "library/tests.rs"]
#[cfg(test)]
mod tests;
