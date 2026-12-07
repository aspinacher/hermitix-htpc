// book library projection (rule-22 split)
#[allow(unused_imports)]
use super::common::*;
#[allow(unused_imports)]
use super::dto::{BookDto, BookListDto};
#[allow(unused_imports)]
use crate::client::{BookClient, BookError};
#[allow(unused_imports)]
use crate::db::{
    books::{self, AuthorGroup, BookRow},
    wants::{self, WantRow},
};
#[allow(unused_imports)]
use hermitix_net::{Queue, UserInfo};
#[allow(unused_imports)]
use sqlx::SqlitePool;
#[allow(unused_imports)]
use std::path::Path;
#[allow(unused_imports)]
use tokio::fs;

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
