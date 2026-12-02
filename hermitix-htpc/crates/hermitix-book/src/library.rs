//! book.library：书库读侧业务模块（BOO-01 书库浏览 / BOO-24 想读清单 +
//! D-BOO-01/02 客户端兜底，M7-c 派工）。
//!
//! 范围（派工单口径，源=docs/交付方案/领域细分/书籍领域/契约盘点.md 6 路由 +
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

use std::path::Path;

use hermitix_net::{Queue, UserInfo};
use serde::Deserialize;
use sqlx::SqlitePool;
use tokio::fs;

use crate::client::{BookClient, BookError};
use crate::db::{
    books::{self, AuthorGroup, BookRow},
    wants::{self, WantRow},
};

/// db 错误 → BookError（DB 层失败归一 Internal，透传原文供排障；learn/vision/music
/// 同口径）。
pub fn db_err(e: sqlx::Error) -> BookError {
    BookError::Internal(format!("book db: {e}"))
}

/// 当前登录用户 id（TokenStore 快照=user_id 来源；未登录 → Validation，不透出网络细节）。
pub async fn current_user_id(client: &BookClient) -> Result<String, BookError> {
    client
        .tokens()
        .user()
        .await
        .map(|u: UserInfo| u.user_id)
        .ok_or_else(|| BookError::Validation(String::from("未登录，无法确定用户")))
}

/// 路径 id 本地前置校验（空白 id 服务端 400，盘点 §3；客户端先行收敛省一次必败往返）。
pub fn validate_id(id: &str, what: &str) -> Result<String, BookError> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err(BookError::Validation(format!("{what} id 不能为空")));
    }
    Ok(trimmed.to_string())
}

// ====== 上传本地预检（D-BOO-02 客户端纠偏 + 服务端口径客户端先行收敛） ======

/// 上传体积上限 100MB（契约=盘点 §3 upload 行；服务端 uploadMaxBytes 默认同值，
/// BookConfig.java 实证）。超限由服务端 400/422，客户端先行收敛省白读。
pub const MAX_UPLOAD_BYTES: u64 = 100 * 1024 * 1024;

/// 上传格式闭集两值（服务端 `normalizeFormat` 逐字同款；DB CHECK 同集；**无 cbz**，
/// 布局稿 CBZ 文字与 DDL 冲突以 DDL 为准，登记待裁）。
pub const UPLOAD_FORMATS: [&str; 2] = ["pdf", "epub"];

/// 书架滚动翻页步长（服务端 clamp 1..500 内取 100；music M6-c SEARCH_PAGE_LIMIT
/// 同值口径；响应无 total → 满批续翻/短批终止）。
pub const SHELF_PAGE_LIMIT: i64 = 100;

/// 本地快照整读上限（clamp 上限 500；镜像已滚动全量刷新，UI 深翻页走
/// `search_shelf_local` limit/offset）。
pub const LOCAL_SNAPSHOT_LIMIT: i64 = 500;

/// 409 文案兜底（D-BOO-02：服务端 dedup 全局查询跨用户误 409 → 客户端文案统一出口）。
pub const UPLOAD_CONFLICT_HINT: &str = "同名同大小的书籍已存在，请重命名或换格式重试";

/// 本地先行拒绝原因（文案禁带 file_path：只含题名/格式/字节数，§9 纪律）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalReject {
    /// 题名空白（服务端 requireNonBlank(title) → 400）。
    BlankTitle,
    /// 格式越界（仅 pdf/epub；DB CHECK 与服务端 normalizeFormat 同集）。
    BadFormat(String),
    /// 空文件（服务端「请求体为空」400 / 422 同语义）。
    EmptyFile,
    /// 超 100MB 上限（服务端 VALIDATION 422 同语义）。
    TooLarge(u64),
}

impl std::fmt::Display for LocalReject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LocalReject::BlankTitle => write!(f, "书籍题名不能为空"),
            LocalReject::BadFormat(fmt) => write!(f, "不支持的书籍格式（仅 pdf/epub）: {fmt}"),
            LocalReject::EmptyFile => write!(f, "书籍文件为空"),
            LocalReject::TooLarge(len) => {
                write!(f, "书籍文件超过 100MB 上限（{len} 字节）")
            }
        }
    }
}

/// 格式归一（trim + 小写 → pdf/epub 两值；越界返 None。服务端 normalizeFormat
/// 逐字同款，客户端先行收敛省必败往返）。
pub fn normalize_format(format: &str) -> Option<&'static str> {
    let s = format.trim().to_ascii_lowercase();
    UPLOAD_FORMATS.into_iter().find(|f| *f == s.as_str())
}

/// 上传前本地预检（None=放行）：题名非空、格式闭集 pdf/epub、体积 (0, MAX]。
/// size_bytes=None 表示取不到 metadata（体积项放行；P1-2 流式化后无读后兜底，
/// 空文件/超限的 metadata 不可得边角由服务端「请求体为空」400/422 收敛）。
pub fn local_precheck(title: &str, format: &str, size_bytes: Option<u64>) -> Option<LocalReject> {
    if title.trim().is_empty() {
        return Some(LocalReject::BlankTitle);
    }
    if normalize_format(format).is_none() {
        return Some(LocalReject::BadFormat(format.trim().to_string()));
    }
    if let Some(len) = size_bytes {
        if len == 0 {
            return Some(LocalReject::EmptyFile);
        }
        if len > MAX_UPLOAD_BYTES {
            return Some(LocalReject::TooLarge(len));
        }
    }
    None
}

// ====== DTO（wire=camelCase 平铺；业务层自备 serde，client 层不识实体） ======

/// Book 实体 DTO（盘点 §3 upload/shelf/getBook 行：camelCase 八字段
/// `{id,userId,title,author,format,objectKey,fileSize,createdAt}`；
/// `updatedAt` 服务端 Book 实体不带（db 镜像 LWW 由 DB TXT_NOW 自管））。
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookDto {
    pub id: String,
    #[serde(default)]
    pub user_id: String,
    pub title: String,
    /// 可空（服务端 author 参数可空、实体可空；空串归一 None 见 `book_from_dto`）。
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub object_key: String,
    #[serde(default)]
    pub file_size: Option<i64>,
    #[serde(default)]
    pub created_at: Option<String>,
}

/// shelf 回包（`{items:[Book…],limit,offset}` **无 total**，T-BOO-05）。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct BookListDto {
    #[serde(default)]
    pub items: Vec<BookDto>,
    #[serde(default)]
    pub limit: i64,
    #[serde(default)]
    pub offset: i64,
}

// ====== DTO → 镜像行（本地不回滚语义，同 vision/music to_row 家族口径） ======

/// BookDto → 镜像行：服务端八列整体覆写（author 空串归一 None——不入作者分组）；
/// 本地列 offline（BOO-25 已下载标记）/ cover_thumb_id（本地派生）/ deleted /
/// deleted_at（tombstone）保留既有本地值，镜像刷新不清除。
pub fn book_from_dto(dto: &BookDto, existing: Option<&BookRow>) -> BookRow {
    let mut row = existing.cloned().unwrap_or_else(|| BookRow {
        id: dto.id.clone(),
        user_id: dto.user_id.clone(),
        title: dto.title.clone(),
        author: None,
        format: dto.format.clone(),
        object_key: dto.object_key.clone(),
        file_size: dto.file_size.unwrap_or(0),
        offline: false,
        cover_thumb_id: None,
        created_at: None,
        updated_at: None,
        deleted: false,
        deleted_at: None,
    });
    row.id = dto.id.clone();
    row.user_id = dto.user_id.clone();
    row.title = dto.title.clone();
    // 空串 author 归一 None（v_books_by_author 按 author IS NOT NULL 分组，
    // 空串会造出空作者组；服务端 author 可空，空串与 null 同义）。
    row.author = dto
        .author
        .as_ref()
        .filter(|a| !a.trim().is_empty())
        .cloned();
    row.format = dto.format.clone();
    row.object_key = dto.object_key.clone();
    row.file_size = dto.file_size.unwrap_or(0);
    row.created_at = dto.created_at.clone();
    row
}

// ====== 上传入库（BOO-01 上半；本地预检 → raw octet-stream → 200 实体 upsert） ======

/// 书籍上传入库（POST /api/books/upload）：
/// ① 本地预检（题名非空 + 格式闭集 + 体积上限，客户端先行收敛省必败往返）；
/// ② 开本机文件（错误文案禁夹带路径，§9 纪律；体积取句柄 metadata，dedup 键用）；
/// ③ D-BOO-02 本地 dedup 预检（同 user_id 下 title+format+file_size 近似即拒，
///    纠偏服务端全局跨用户误 409；体积不可得时跳过——服务端 409 文案兜底仍闭环）；
/// ④ query title/author/format + 文件分块流上传（**非 multipart**，
///    author 可空=空串传参，服务端同义处理；P1-2 禁整读堆，体经 net
///    `RawBody::File` 分块流转发）；
/// ⑤ 回 200 Book 实体 upsert 镜像（本地列保留）并回读落库行。
/// 服务端 409（他人同名同大小）→ Conflict 文案兜底「重命名或换格式重试」。
pub async fn upload_book(
    client: &BookClient,
    pool: &SqlitePool,
    title: &str,
    author: Option<&str>,
    format: &str,
    file_path: &Path,
) -> Result<BookRow, BookError> {
    // ① 本地预检（format 归一出静态闭集值，供后续 dedup 与上传同参）。
    let title = title.trim();
    if title.is_empty() {
        return Err(BookError::Validation(LocalReject::BlankTitle.to_string()));
    }
    let format = normalize_format(format).ok_or_else(|| {
        BookError::Validation(LocalReject::BadFormat(format.trim().to_string()).to_string())
    })?;
    // 体积先探 metadata（省超限文件整读；取不到放行、开后句柄兜底）。
    let size_hint = fs::metadata(file_path).await.ok().map(|m| m.len());
    if let Some(rej) = local_precheck(title, format, size_hint) {
        return Err(BookError::Validation(rej.to_string()));
    }
    let user_id = current_user_id(client).await?;
    // ② 开文件（raw octet-stream 体改为分块流转发；打开失败只报语义不带路径）。
    // 体积取开后句柄 metadata（dedup 作用域键）；句柄取不到回退路径探针，
    // 两处都取不到则跳本地 dedup（服务端全局 dedup + 409 文案兜底闭环）。
    let file = fs::File::open(file_path)
        .await
        .map_err(|_| BookError::Internal(String::from("本地书籍文件不可读")))?;
    let file_size = file
        .metadata()
        .await
        .ok()
        .map(|m| m.len() as i64)
        .or_else(|| size_hint.map(|s| s as i64));
    drop(file);
    // ③ D-BOO-02 本地 dedup 预检（禁跨用户比较——服务端 dedup 本就跨用户误判，
    // 客户端只做同属主近似；体积不可得时无从比较，放行由服务端口径兜底）。
    if let Some(size) = file_size {
        if books::find_upload_duplicate(pool, &user_id, title, format, size)
            .await
            .map_err(db_err)?
            .is_some()
        {
            return Err(BookError::Conflict(String::from(UPLOAD_CONFLICT_HINT)));
        }
    }
    // ④ 上传（query 元数据 + 文件分块流；author 空串=服务端可空同义）。
    let author_q = author
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .unwrap_or("");
    let dto: BookDto = match client
        .post_file_query(
            "/api/books/upload",
            &[("title", title), ("author", author_q), ("format", format)],
            file_path,
            "application/octet-stream",
            Queue::Background,
        )
        .await
    {
        Ok(dto) => dto,
        // D-BOO-02 服务端口径：同名同大小全局冲突（含他人书籍）→ 文案兜底。
        Err(BookError::Conflict(_)) => {
            return Err(BookError::Conflict(String::from(UPLOAD_CONFLICT_HINT)));
        }
        Err(e) => return Err(e),
    };
    // ⑤ 镜像 upsert + 回读落库行（offline/deleted 本地列保留）。
    let existing = books::get_book(pool, &dto.id).await.map_err(db_err)?;
    let row = book_from_dto(&dto, existing.as_ref());
    books::upsert_books(pool, std::slice::from_ref(&row))
        .await
        .map_err(db_err)?;
    Ok(row)
}

// ====== 书架浏览（BOO-01 下半；滚动翻页镜像刷新 + 本地优先读 + 离线兜底） ======

/// 书架镜像刷新（滚动翻页 upsert；返回累计 DTO 条数）。响应**无 total** →
/// 空批或短批（items.len() < limit）即终止（BOO-G07/T-BOO-05 同款口径）；
/// q 为服务端 title/author LIKE 匹配（通配前缀不走索引，服务端口径客户端不优化）。
pub async fn refresh_shelf_with(
    client: &BookClient,
    pool: &SqlitePool,
    q: Option<&str>,
    page_limit: i64,
) -> Result<usize, BookError> {
    let limit = books::clamp_limit(page_limit);
    let limit_s = limit.to_string();
    let mut offset = books::clamp_offset(0);
    let mut total: usize = 0;
    loop {
        let offset_s = offset.to_string();
        let mut params: Vec<(&str, &str)> =
            vec![("limit", limit_s.as_str()), ("offset", offset_s.as_str())];
        if let Some(q) = q.filter(|s| !s.trim().is_empty()) {
            params.push(("q", q));
        }
        let page: BookListDto = client
            .get_query("/api/books", &params, Queue::Interactive)
            .await?;
        let n = page.items.len() as i64;
        if n == 0 {
            break; // 空批终止
        }
        let mut rows = Vec::with_capacity(page.items.len());
        for dto in &page.items {
            let existing = books::get_book(pool, &dto.id).await.map_err(db_err)?;
            rows.push(book_from_dto(dto, existing.as_ref()));
        }
        books::upsert_books(pool, &rows).await.map_err(db_err)?;
        total += page.items.len();
        offset += n;
        if n < limit {
            break; // 短批终止（最后一页）
        }
    }
    Ok(total)
}

/// 书架镜像刷新（默认分页步长 `SHELF_PAGE_LIMIT`）。
pub async fn refresh_shelf(
    client: &BookClient,
    pool: &SqlitePool,
    q: Option<&str>,
) -> Result<usize, BookError> {
    refresh_shelf_with(client, pool, q, SHELF_PAGE_LIMIT).await
}

/// BOO-01 书架浏览（本地优先：先滚动刷新镜像，失败=离线可读本地快照照出）。
/// 本地读上限 `LOCAL_SNAPSHOT_LIMIT`（镜像已全量刷新；深翻页走 `search_shelf_local`）。
/// 注：本地 q 检索只覆盖 title（服务端 q=title/author LIKE 匹配，盘点 §3 shelf 行）——
/// 离线兜底近似，全量匹配以服务端刷新为准。
pub async fn browse_shelf(
    client: &BookClient,
    pool: &SqlitePool,
    q: Option<&str>,
) -> Result<Vec<BookRow>, BookError> {
    if let Err(e) = refresh_shelf(client, pool, q).await {
        eprintln!("[book-library] shelf refresh skipped: {e}");
    }
    let rows = match q.filter(|s| !s.trim().is_empty()) {
        Some(q) => books::search_books(pool, q, LOCAL_SNAPSHOT_LIMIT, 0)
            .await
            .map_err(db_err)?,
        None => books::list_books(pool, LOCAL_SNAPSHOT_LIMIT, 0)
            .await
            .map_err(db_err)?,
    };
    Ok(rows)
}

/// BOO-01 单册浏览（GET /api/books/{id}；本地优先 + 离线兜底）：
/// 在线 → upsert 镜像回读；网络失败或 404 → 回落本地镜像行，镜像也没有才上抛原错
/// （本地优先缓存口径；服务端无删除端点，本地陈旧行只可能来自离线差）。
pub async fn browse_book(
    client: &BookClient,
    pool: &SqlitePool,
    id: &str,
) -> Result<BookRow, BookError> {
    let id = validate_id(id, "书籍")?;
    match client
        .get::<BookDto>(&format!("/api/books/{id}"), Queue::Interactive)
        .await
    {
        Ok(dto) => {
            let existing = books::get_book(pool, &dto.id).await.map_err(db_err)?;
            let row = book_from_dto(&dto, existing.as_ref());
            books::upsert_books(pool, std::slice::from_ref(&row))
                .await
                .map_err(db_err)?;
            Ok(row)
        }
        Err(e) => {
            if let Some(row) = books::get_book(pool, &id).await.map_err(db_err)? {
                return Ok(row);
            }
            Err(e)
        }
    }
}

/// 本地书架检索读口（title LIKE '%q%'；limit clamp 1..500 默认 50 + offset；
/// 离线亦可检索既有镜像，重连经 `refresh_shelf` 收敛）。
pub async fn search_shelf_local(
    pool: &SqlitePool,
    q: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<BookRow>, BookError> {
    books::search_books(pool, q, limit, offset)
        .await
        .map_err(db_err)
}

// ====== 作者分组（本地派生视图暖缓存；服务端无 authors 实体、planned） ======

/// 作者分组读口（v_books_by_author 本地派生；**暖缓存=镜像刷新后天然就绪**——
/// 视图按 books 表现聚合，无独立刷新动作；禁入 outbox）。
pub async fn list_author_groups(pool: &SqlitePool) -> Result<Vec<AuthorGroup>, BookError> {
    books::list_author_groups(pool).await.map_err(db_err)
}

// ====== 想读清单（BOO-24；book_wants 本地累积，端点 planned 服务端先行） ======

/// 想读清单（本地累积读口；user_id 经 TokenStore 快照归一；不同步、不入 outbox）。
pub async fn list_wants(client: &BookClient, pool: &SqlitePool) -> Result<Vec<WantRow>, BookError> {
    let user_id = current_user_id(client).await?;
    wants::list_by_user(pool, &user_id).await.map_err(db_err)
}

/// 想读（幂等判重 PK(user_id,book_id)；返 1=新想读 / 0=已存在）。
pub async fn add_want(pool: &SqlitePool, user_id: &str, book_id: &str) -> Result<u64, BookError> {
    let book_id = validate_id(book_id, "书籍")?;
    wants::add_want(pool, user_id, &book_id)
        .await
        .map_err(db_err)
}

/// 取消想读（幂等，不存在返 0）。
pub async fn remove_want(
    pool: &SqlitePool,
    user_id: &str,
    book_id: &str,
) -> Result<u64, BookError> {
    let book_id = validate_id(book_id, "书籍")?;
    wants::remove_want(pool, user_id, &book_id)
        .await
        .map_err(db_err)
}

/// 想读判重（user_id × book_id；空白 id 本地先行拒收，同 add/remove 口径）。
pub async fn is_want(pool: &SqlitePool, user_id: &str, book_id: &str) -> Result<bool, BookError> {
    let book_id = validate_id(book_id, "书籍")?;
    wants::is_want(pool, user_id, &book_id)
        .await
        .map_err(db_err)
}

// ====== items 视图聚合读（COM-04/COM-11 六列契约；读口落业务层内联 SQL） ======

/// items 视图行（六列契约定型：id/title/domain/cover_thumb_id/updated_at/deleted；
/// domain 恒 'book'，cover_thumb_id←books 本地派生列；03 §4.4 items 视图逐字）。
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ItemRow {
    pub id: String,
    pub title: String,
    pub domain: String,
    pub cover_thumb_id: Option<String>,
    pub updated_at: String,
    pub deleted: bool,
}

/// items 聚合清单（排 deleted；updated_at 倒序 + id tiebreak；limit/offset 同
/// books 口径；music M6-c 先例=业务层内联 SQL，db 层零改动）。
pub async fn list_items(
    pool: &SqlitePool,
    limit: i64,
    offset: i64,
) -> Result<Vec<ItemRow>, BookError> {
    let rows: Vec<ItemRow> = sqlx::query_as(
        "SELECT id, title, domain, cover_thumb_id, updated_at, deleted FROM items \
         WHERE deleted = 0 ORDER BY updated_at DESC, id LIMIT ? OFFSET ?",
    )
    .bind(books::clamp_limit(limit))
    .bind(books::clamp_offset(offset))
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    Ok(rows)
}

/// items 单条（含 tombstone 行，供 UI 层兜底；不存在返 None）。
pub async fn get_item(pool: &SqlitePool, id: &str) -> Result<Option<ItemRow>, BookError> {
    let row: Option<ItemRow> = sqlx::query_as(
        "SELECT id, title, domain, cover_thumb_id, updated_at, deleted FROM items WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(db_err)?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::run_migrations;
    use hermitix_net::UserInfo;

    async fn pool() -> SqlitePool {
        let pool = crate::db::connect("sqlite::memory:").await.unwrap();
        run_migrations(&pool).await.unwrap();
        pool
    }

    /// mockito server + 已登录客户端（Bearer 由 TokenStore 注入，mock 不校验令牌；
    /// user_id=u1 供上传/dedup 与想读清单的 current_user_id 溯源）。
    async fn logged_client(server: &mockito::Server) -> BookClient {
        let client = BookClient::connect(server.url().as_str())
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
        client
    }

    /// Host 信封（net parse_host_envelope：成功 code="ok"，data=业务体）。
    fn envelope(data: serde_json::Value) -> String {
        serde_json::json!({"code":"ok","message":"","traceId":"t-book","data":data}).to_string()
    }

    /// Host 错误信封（失败态：大写错误码 + message + traceId，04 §2.1）。
    fn err_envelope(code: &str, message: &str) -> String {
        serde_json::json!({"code":code,"message":message,"traceId":"t-book-err"}).to_string()
    }

    fn book_row(id: &str, title: &str, author: Option<&str>, format: &str, size: i64) -> BookRow {
        BookRow {
            id: id.into(),
            user_id: "u1".into(),
            title: title.into(),
            author: author.map(str::to_string),
            format: format.into(),
            object_key: format!("books/{id}.{format}"),
            file_size: size,
            offline: false,
            cover_thumb_id: None,
            created_at: Some("2026-10-01T00:00:00.000Z".into()),
            updated_at: None,
            deleted: false,
            deleted_at: None,
        }
    }

    fn book_dto_json(
        id: &str,
        title: &str,
        author: Option<&str>,
        format: &str,
        size: i64,
    ) -> serde_json::Value {
        serde_json::json!({
            "id": id,
            "userId": "u1",
            "title": title,
            "author": author,
            "format": format,
            "objectKey": format!("books/{id}.{format}"),
            "fileSize": size,
            "createdAt": "2026-11-29T10:00:00.000Z"
        })
    }

    /// 临时目录落盘 fixture（C 盘临时目录禁令 R8：tempdir_in 落政策目录
    /// hermitix_core::tmp（解析序 HERMITIX_TMPDIR→exe 祖先 target/tmp→相对 tmp，
    /// 故意不含 OS temp）；TempDir drop 即清理，本测试只用相对文件名语义）。
    fn temp_fixture(name: &str, bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("book-upload-fixture"))
            .expect("tempdir in policy dir");
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).expect("write fixture");
        (dir, path)
    }

    /// 纯函数：validate_id 空白拒收 + trim 归一（本地前置收敛省必败往返）。
    #[test]
    fn validate_id_rejects_blank_and_trims() {
        assert_eq!(validate_id("  b1 ", "书籍").unwrap(), "b1");
        assert!(matches!(
            validate_id("   ", "书籍"),
            Err(BookError::Validation(_))
        ));
        assert!(matches!(
            validate_id("", "书籍"),
            Err(BookError::Validation(_))
        ));
    }

    /// 格式归一矩阵：trim+小写 → pdf/epub；其余（cbz/txt/空）越界返 None
    /// （DB CHECK 与服务端 normalizeFormat 两端同集）。
    #[test]
    fn normalize_format_lowercases_and_closes() {
        assert_eq!(normalize_format("pdf"), Some("pdf"));
        assert_eq!(normalize_format("PDF"), Some("pdf"));
        assert_eq!(normalize_format(" Epub "), Some("epub"));
        assert_eq!(normalize_format("cbz"), None);
        assert_eq!(normalize_format("txt"), None);
        assert_eq!(normalize_format(""), None);
        assert_eq!(normalize_format("  "), None);
    }

    /// 本地预检矩阵：题名/格式/空文件/超限全拒；恰达上限与未知体积放行；
    /// 拒绝文案禁带 file_path（§9 纪律：只含格式/字节数）。
    #[test]
    fn local_precheck_matrix() {
        assert_eq!(
            local_precheck("", "pdf", Some(10)),
            Some(LocalReject::BlankTitle)
        );
        assert_eq!(
            local_precheck("   ", "pdf", None),
            Some(LocalReject::BlankTitle)
        );
        assert_eq!(
            local_precheck("三体", "cbz", Some(10)),
            Some(LocalReject::BadFormat("cbz".into()))
        );
        assert_eq!(
            local_precheck("三体", "", None),
            Some(LocalReject::BadFormat(String::new()))
        );
        assert_eq!(
            local_precheck("三体", "pdf", Some(0)),
            Some(LocalReject::EmptyFile)
        );
        assert_eq!(
            local_precheck("三体", "pdf", Some(MAX_UPLOAD_BYTES + 1)),
            Some(LocalReject::TooLarge(MAX_UPLOAD_BYTES + 1))
        );
        assert_eq!(local_precheck("三体", "pdf", Some(MAX_UPLOAD_BYTES)), None);
        assert_eq!(local_precheck("三体", "epub", None), None, "未知体积放行");
        // 文案精确钉死（§9 纪律：只含格式/字节数，无路径可能）。
        assert_eq!(
            LocalReject::BadFormat("cbz".into()).to_string(),
            "不支持的书籍格式（仅 pdf/epub）: cbz"
        );
        assert_eq!(
            LocalReject::TooLarge(MAX_UPLOAD_BYTES + 1).to_string(),
            format!("书籍文件超过 100MB 上限（{} 字节）", MAX_UPLOAD_BYTES + 1)
        );
    }

    /// DTO→镜像行：服务端八列整体覆写（author 空串归一 None）；本地列
    /// offline/cover_thumb_id/deleted/deleted_at 保留既有值，镜像刷新不清除。
    #[test]
    fn book_from_dto_preserves_local_columns() {
        let mut existing = book_row("b1", "旧标题", Some("夜鹿"), "pdf", 4096);
        existing.offline = true;
        existing.cover_thumb_id = Some("cover-b1".into());
        existing.deleted = true;
        existing.deleted_at = Some("2026-11-01T00:00:00.000Z".into());
        let dto: BookDto =
            serde_json::from_value(book_dto_json("b1", "新标题", Some(""), "epub", 99)).unwrap();
        let row = book_from_dto(&dto, Some(&existing));
        assert_eq!(row.title, "新标题", "服务端列覆写");
        assert_eq!(row.format, "epub");
        assert_eq!(row.file_size, 99);
        assert_eq!(row.author, None, "空串 author 归一 None（不入作者分组）");
        assert!(row.offline, "BOO-25 本地 offline 列保留");
        assert_eq!(row.cover_thumb_id.as_deref(), Some("cover-b1"));
        assert!(row.deleted, "本地 tombstone 保留");
        assert_eq!(row.deleted_at.as_deref(), Some("2026-11-01T00:00:00.000Z"));
        // 无既有行 → 本地列缺省。
        let fresh = book_from_dto(&dto, None);
        assert!(!fresh.offline && fresh.cover_thumb_id.is_none() && !fresh.deleted);
        assert_eq!(fresh.author, None);
    }

    /// 上传 happy 路径：本地预检放行 → raw octet-stream + query 三元组 →
    /// 200 Book 实体 upsert 镜像并回读落库行（format 大写归一小写）。
    #[tokio::test]
    async fn upload_book_upserts_returned_entity() {
        let mut server = mockito::Server::new_async().await;
        let body_bytes = b"PK\x03\x04fake-epub-bytes";
        let m = server
            .mock("POST", "/api/books/upload")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("title".into(), "三体".into()),
                mockito::Matcher::UrlEncoded("author".into(), "刘慈欣".into()),
                mockito::Matcher::UrlEncoded("format".into(), "epub".into()),
            ]))
            .match_body(mockito::Matcher::Exact(
                String::from_utf8_lossy(body_bytes).into_owned(),
            ))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(book_dto_json(
                "b1",
                "三体",
                Some("刘慈欣"),
                "epub",
                body_bytes.len() as i64,
            )))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let (_dir, path) = temp_fixture("santi.epub", body_bytes);
        let row = upload_book(&client, &p, "三体", Some("刘慈欣"), "EPUB", &path)
            .await
            .expect("upload 回 200 Book 实体");
        assert_eq!(row.id, "b1");
        assert_eq!(row.format, "epub", "format 归一小写后上传与落库");
        assert_eq!(row.file_size, body_bytes.len() as i64);
        // 镜像落库（本地列缺省态）。
        let stored = books::get_book(&p, "b1").await.unwrap().expect("应落库");
        assert_eq!(stored.title, "三体");
        assert!(!stored.offline && stored.cover_thumb_id.is_none() && !stored.deleted);
        m.assert_async().await;
    }

    /// 上传文件缺失：本地预检放行（metadata 取不到）→ 开文件失败落 Internal
    /// （本地语义，不触网）；§9 文案禁带路径。零 mock 服务器佐证无往返。
    #[tokio::test]
    async fn upload_book_missing_file_maps_internal_without_path() {
        let server = mockito::Server::new_async().await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let dir = tempfile::tempdir_in(hermitix_core::tmp::unique("book-upload-fixture"))
            .expect("tempdir in policy dir");
        let ghost = dir.path().join("ghost.epub");
        let err = upload_book(&client, &p, "三体", Some("刘慈欣"), "epub", &ghost)
            .await
            .expect_err("文件不存在应本地失败");
        match err {
            BookError::Internal(msg) => {
                assert_eq!(msg, "本地书籍文件不可读", "§9：只报语义");
                assert!(!msg.contains("ghost"), "§9：文案不带路径: {msg}");
            }
            other => panic!("应落 Internal，实为 {other:?}"),
        }
    }

    /// 上传 author 可空：None → 空串传参（服务端 requireNonBlank 不含 author）；
    /// 回包 author null → 镜像 None。
    #[tokio::test]
    async fn upload_book_author_optional_empty_param() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/books/upload")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("title".into(), "无名之书".into()),
                mockito::Matcher::UrlEncoded("author".into(), "".into()),
                mockito::Matcher::UrlEncoded("format".into(), "pdf".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(book_dto_json("b9", "无名之书", None, "pdf", 12)))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let (_dir, path) = temp_fixture("anon.pdf", b"%PDF-1.7 fake");
        let row = upload_book(&client, &p, "无名之书", None, "pdf", &path)
            .await
            .expect("author 可空应放行");
        assert_eq!(row.author, None);
        m.assert_async().await;
    }

    /// D-BOO-02 服务端 409 跨用户误冲突 → Conflict 文案兜底「重命名或换格式重试」。
    #[tokio::test]
    async fn upload_book_conflict_409_maps_hint() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("POST", "/api/books/upload")
            // mockito path 匹配走 path_and_query（含 query）：无 match_query 时带
            // query 的请求不匹配而落 501——本测试关注 409 映射，query 任意。
            .match_query(mockito::Matcher::Any)
            .with_status(409)
            .with_header("content-type", "application/json")
            .with_body(err_envelope("CONFLICT", "同名同大小的书已存在: other"))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let (_dir, path) = temp_fixture("dup.epub", b"PK\x03\x04dup");
        let err = upload_book(&client, &p, "三体", Some("刘慈欣"), "epub", &path)
            .await
            .expect_err("dedup 命中应 409");
        assert!(
            matches!(err, BookError::Conflict(ref m) if m.contains("重命名或换格式重试")),
            "实际: {err:?}"
        );
        m.assert_async().await;
    }

    /// D-BOO-02 本地 dedup 预检：同 user_id 下 title+format+file_size 近似命中 →
    /// 发请求前即拒（零 mock 服务器佐证无往返）；换 format/体积不命中。
    #[tokio::test]
    async fn upload_book_local_dedup_blocks_before_request() {
        let server = mockito::Server::new_async().await; // 零 mock：若发请求必落非 200
        let client = logged_client(&server).await;
        let p = pool().await;
        let bytes = b"PK\x03\x04same-bytes";
        books::upsert_books(
            &p,
            &[book_row(
                "b1",
                "三体",
                Some("刘慈欣"),
                "epub",
                bytes.len() as i64,
            )],
        )
        .await
        .unwrap();
        let (_dir, path) = temp_fixture("same.epub", bytes);
        let err = upload_book(&client, &p, "三体", Some("刘慈欣"), "epub", &path)
            .await
            .expect_err("本地 dedup 应先行拦截");
        assert!(
            matches!(err, BookError::Conflict(ref m) if m.contains("重命名或换格式重试")),
            "实际: {err:?}"
        );
        // 同题名换格式不算近似（预检放行 → 发请求 → 零 mock 落非 200 错误，非 Conflict）。
        let (_dir2, path2) = temp_fixture("same.pdf", bytes);
        let err2 = upload_book(&client, &p, "三体", Some("刘慈欣"), "pdf", &path2)
            .await
            .expect_err("无 mock 应失败");
        assert!(
            !matches!(err2, BookError::Conflict(_)),
            "换格式不该撞本地 dedup: {err2:?}"
        );
    }

    /// 上传本地预检先行拒：格式越界（cbz）/ 题名空白均在发请求前收敛
    /// （零 mock 服务器佐证无往返）。
    #[tokio::test]
    async fn upload_book_local_precheck_rejects_before_request() {
        let server = mockito::Server::new_async().await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let (_dir, path) = temp_fixture("comic.cbz", b"PK\x03\x04cbz");
        let err = upload_book(&client, &p, "漫画", None, "cbz", &path)
            .await
            .expect_err("cbz 不在 DDL 闭集");
        assert!(
            matches!(err, BookError::Validation(ref m) if m.contains("不支持的书籍格式")),
            "实际: {err:?}"
        );
        let err2 = upload_book(&client, &p, "   ", None, "pdf", &path)
            .await
            .expect_err("空白题名应拒");
        assert!(
            matches!(err2, BookError::Validation(ref m) if m.contains("题名")),
            "实际: {err2:?}"
        );
    }

    /// 书架滚动翻页：满批续翻、短批终止（无 total，BOO-G07/T-BOO-05）；
    /// 返回累计 DTO 条数；镜像落库 + browse 读本地快照。
    #[tokio::test]
    async fn refresh_shelf_with_scrolls_until_short_batch() {
        let mut server = mockito::Server::new_async().await;
        let page1 = server
            .mock("GET", "/api/books")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("limit".into(), "2".into()),
                mockito::Matcher::UrlEncoded("offset".into(), "0".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "items":[
                    book_dto_json("b1","三体",Some("刘慈欣"),"epub",4242),
                    book_dto_json("b2","黑暗森林",Some("刘慈欣"),"epub",5151)
                ],
                "limit":2,"offset":0
            })))
            .expect(1)
            .create_async()
            .await;
        let page2 = server
            .mock("GET", "/api/books")
            .match_query(mockito::Matcher::AllOf(vec![
                mockito::Matcher::UrlEncoded("limit".into(), "2".into()),
                mockito::Matcher::UrlEncoded("offset".into(), "2".into()),
            ]))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(serde_json::json!({
                "items":[book_dto_json("b3","死神永生",Some("刘慈欣"),"epub",6810)],
                "limit":2,"offset":2
            })))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        assert_eq!(refresh_shelf_with(&client, &p, None, 2).await.unwrap(), 3);
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM books")
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(n, 3, "镜像全量落库");
        // browse：刷新（默认步长 100 的请求无 mock 匹配→跳过）后读本地快照。
        let rows = browse_shelf(&client, &p, None).await.unwrap();
        assert_eq!(rows.len(), 3);
        // q 本地检索（title LIKE 兜底近似）。
        let hits = search_shelf_local(&p, "三体", 10, 0).await.unwrap();
        assert_eq!(hits.len(), 1);
        page1.assert_async().await;
        page2.assert_async().await;
    }

    /// 离线兜底：零 mock 服务器（刷新失败被跳过）→ browse 仍出本地快照，离线可读。
    #[tokio::test]
    async fn browse_shelf_offline_falls_back_to_local() {
        let server = mockito::Server::new_async().await;
        let client = logged_client(&server).await;
        let p = pool().await;
        books::upsert_books(
            &p,
            &[
                book_row("b1", "夜行", Some("夜鹿"), "pdf", 4096),
                book_row("b2", "黎明", None, "epub", 2048),
            ],
        )
        .await
        .unwrap();
        let rows = browse_shelf(&client, &p, None).await.unwrap();
        assert_eq!(rows.len(), 2);
        let hits = browse_shelf(&client, &p, Some("夜")).await.unwrap();
        assert_eq!(hits.len(), 1, "q 本地 title LIKE 兜底");
    }

    /// 单册浏览：在线 upsert 回读；空白 id 本地前置 Validation（不发请求）；
    /// 离线（零 mock）回落本地镜像行。
    #[tokio::test]
    async fn browse_book_upserts_then_offline_fallback() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/books/b1")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(envelope(book_dto_json(
                "b1",
                "三体",
                Some("刘慈欣"),
                "epub",
                4242,
            )))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        // 空白 id 前置拒（不发请求；expect(1) 不受影响）。
        assert!(matches!(
            browse_book(&client, &p, "  ").await,
            Err(BookError::Validation(_))
        ));
        let row = browse_book(&client, &p, "b1").await.unwrap();
        assert_eq!(row.title, "三体");
        assert!(books::get_book(&p, "b1").await.unwrap().is_some());
        m.assert_async().await;
        // 离线：零 mock server + 同一 pool → 本地镜像行照出。
        let offline = mockito::Server::new_async().await;
        let client2 = logged_client(&offline).await;
        let row2 = browse_book(&client2, &p, "b1").await.unwrap();
        assert_eq!(row2.id, "b1");
    }

    /// 单册不存在（404 且本地无镜像）→ NotFound 上抛（不造行、不吞错）。
    #[tokio::test]
    async fn browse_book_not_found_propagates() {
        let mut server = mockito::Server::new_async().await;
        let m = server
            .mock("GET", "/api/books/ghost")
            .with_status(404)
            .with_header("content-type", "application/json")
            .with_body(err_envelope("NOT_FOUND", "书不存在: ghost"))
            .expect(1)
            .create_async()
            .await;
        let client = logged_client(&server).await;
        let p = pool().await;
        let err = browse_book(&client, &p, "ghost")
            .await
            .expect_err("不存在应上抛");
        assert!(matches!(err, BookError::NotFound(_)), "实际: {err:?}");
        m.assert_async().await;
    }

    /// 未登录 → current_user_id 报 Validation（不透出网络细节）。
    #[tokio::test]
    async fn current_user_id_requires_login() {
        let server = mockito::Server::new_async().await;
        let client = BookClient::connect(server.url().as_str())
            .await
            .expect("client");
        assert!(matches!(
            current_user_id(&client).await,
            Err(BookError::Validation(_))
        ));
    }

    /// 想读清单本地累积（BOO-24；端点 planned、不同步）：add 幂等 / is / list /
    /// remove 幂等 + 用户隔离 + 空白 id 前置拒。
    #[tokio::test]
    async fn wants_crud_local_accumulation() {
        let server = mockito::Server::new_async().await;
        let client = logged_client(&server).await;
        let p = pool().await;
        assert!(!is_want(&p, "u1", "b1").await.unwrap());
        assert_eq!(add_want(&p, "u1", "b1").await.unwrap(), 1);
        assert_eq!(add_want(&p, "u1", "b1").await.unwrap(), 0, "重复想读静默");
        assert!(is_want(&p, "u1", "b1").await.unwrap());
        let rows = list_wants(&client, &p).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].book_id, "b1");
        assert_eq!(add_want(&p, "u2", "b1").await.unwrap(), 1, "跨用户各一行");
        assert!(matches!(
            add_want(&p, "u1", "  ").await,
            Err(BookError::Validation(_))
        ));
        // is_want 同族口径：空白 id 也本地先行拒（不与 add/remove 二态）。
        assert!(matches!(
            is_want(&p, "u1", "  ").await,
            Err(BookError::Validation(_))
        ));
        assert_eq!(remove_want(&p, "u1", "b1").await.unwrap(), 1);
        assert_eq!(remove_want(&p, "u1", "b1").await.unwrap(), 0, "幂等");
        assert!(list_wants(&client, &p).await.unwrap().is_empty());
        assert!(is_want(&p, "u2", "b1").await.unwrap(), "不动他人行");
    }

    /// 作者分组本地派生视图读口：author 聚合 + 排除无 author/deleted
    /// （暖缓存=镜像刷新后天然就绪，无独立刷新动作）。
    #[tokio::test]
    async fn author_groups_local_view_read() {
        let p = pool().await;
        books::upsert_books(
            &p,
            &[
                book_row("b1", "春序", Some("夜鹿"), "pdf", 4096),
                book_row("b2", "夏记", Some("夜鹿"), "epub", 2048),
                book_row("b3", "无名", None, "pdf", 1024),
            ],
        )
        .await
        .unwrap();
        books::soft_delete(&p, "b2").await.unwrap();
        let groups = list_author_groups(&p).await.unwrap();
        assert_eq!(groups.len(), 1, "无 author 不入分组、deleted 不入分组");
        assert_eq!(groups[0].author, "夜鹿");
        assert_eq!(groups[0].book_count, 1);
    }

    /// items 六列视图聚合读口：排 deleted、domain 恒 'book'、updated_at 倒序 +
    /// id tiebreak；get_item 含 tombstone 行供 UI 兜底。
    #[tokio::test]
    async fn items_view_lists_and_gets_including_tombstone() {
        let p = pool().await;
        books::upsert_books(
            &p,
            &[
                book_row("b1", "夜行", Some("夜鹿"), "pdf", 4096),
                book_row("b2", "黎明", None, "epub", 2048),
            ],
        )
        .await
        .unwrap();
        let mut tomb = book_row("b3", "白页", Some("周迅"), "pdf", 1024);
        tomb.deleted = true;
        books::upsert_books(&p, &[tomb]).await.unwrap();
        let rows = list_items(&p, 10, 0).await.unwrap();
        assert_eq!(rows.len(), 2, "排 deleted");
        assert!(rows.iter().all(|r| r.domain == "book"));
        assert!(rows.iter().all(|r| r.cover_thumb_id.is_none()));
        let single = get_item(&p, "b3").await.unwrap();
        assert!(single.unwrap().deleted, "tombstone 可读（UI 兜底）");
        assert!(get_item(&p, "nope").await.unwrap().is_none());
    }
}
