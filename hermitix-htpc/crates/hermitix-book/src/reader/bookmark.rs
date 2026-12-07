// book reader bookmark (rule-22 split)
#[allow(unused_imports)]
use crate::client::BookError;
#[allow(unused_imports)]
use crate::db::bookmarks::{self, BookmarkRow};
#[allow(unused_imports)]
use crate::library::db_err;
#[allow(unused_imports)]
use crate::library::validate_id;
#[allow(unused_imports)]
use sqlx::SqlitePool;

/// kind 闭集两值（DB CHECK 同集；越界本地先行拒，同 music lyrics source 口径）。
pub const BOOKMARK_KIND_BOOKMARK: &str = "bookmark";
pub const BOOKMARK_KIND_NOTE: &str = "note";
pub const BOOKMARK_KINDS: [&str; 2] = [BOOKMARK_KIND_BOOKMARK, BOOKMARK_KIND_NOTE];

/// kind 本地闭集校验（与 DB CHECK 同口径；非法源不进库、不上抛 SQL 细节）。
pub fn is_valid_kind(kind: &str) -> bool {
    BOOKMARK_KINDS.contains(&kind)
}

/// 客户端 UUIDv4（P6：bookmarks.id 无服务端 id 可镜像；依赖无关实现同 learn
/// review.rs 范式——std `RandomState`（OS 熵密钥）+ 单调序号派生 122 随机位，
/// 按 RFC 4122 version-4 / variant-0b10 布局格式化；用途仅本地幂等键，
/// 若后续域内引入 uuid crate 可整体替换为零改调用点）。
pub fn new_bookmark_id() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    // 两次独立 SipHash 输出（RandomState 每实例 OS 随机密钥）各 64 位 = 128 位熵源。
    let entropy = |salt: u64| -> u64 {
        let state = RandomState::new();
        let mut hasher = state.build_hasher();
        hasher.write_u64(salt ^ seq);
        hasher.write_u64(seq.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        hasher.finish()
    };
    let hi = entropy(0x9E37_79B9_7F4A_7C15) as u128;
    let lo = entropy(0x0123_4567_89AB_CDEF) as u128;
    let mut bits = (hi << 64) | lo;
    // version 4：第 12 个十六进制位（bit 76..79）= 0100。
    bits &= !(0xF_u128 << 76);
    bits |= 4_u128 << 76;
    // variant：bit 62..63 = 0b10。
    bits &= !(0x3_u128 << 62);
    bits |= 0x2_u128 << 62;
    let hex = format!("{bits:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// 新增书签/笔记（本地累积；kind 闭集本地先行校验；position 不透明串原样存取；
/// annotations/bookmarks 端点 planned——T-BOO-04，不同步、不入 outbox）。
/// 返落库行（id=客户端 UUIDv4）。
pub async fn add_bookmark(
    pool: &SqlitePool,
    user_id: &str,
    book_id: &str,
    kind: &str,
    position: Option<&str>,
    note: Option<&str>,
    color: Option<&str>,
) -> Result<BookmarkRow, BookError> {
    let book_id = validate_id(book_id, "书籍")?;
    if !is_valid_kind(kind) {
        return Err(BookError::Validation(format!(
            "书签类型 {kind} 不在闭集（bookmark/note）"
        )));
    }
    let row = BookmarkRow {
        id: new_bookmark_id(),
        user_id: user_id.to_string(),
        book_id,
        kind: kind.to_string(),
        position: position.map(str::to_string),
        note: note.map(str::to_string),
        color: color.map(str::to_string),
        deleted_at: None,
        created_at: None,
        updated_at: None,
    };
    bookmarks::upsert_bookmark(pool, &row)
        .await
        .map_err(db_err)?;
    Ok(row)
}

/// 编辑书签/笔记（同 id upsert；本地优先=末次编辑为准；user_id/book_id 保留原行，
/// updated_at 交 DB LWW MAX 自管）。**属主隔离**：仅当 `user_id` 为行属主可编辑；
/// 不存在、非属主或已删（tombstone）→ NotFound（不泄露存在性，同 wants 用户隔离口径；
/// tombstone 行对读口不可见，编辑它会造成「Ok 但不生效」的假象，故一并拒）。
pub async fn edit_bookmark(
    pool: &SqlitePool,
    user_id: &str,
    id: &str,
    kind: &str,
    position: Option<&str>,
    note: Option<&str>,
    color: Option<&str>,
) -> Result<BookmarkRow, BookError> {
    let existing = bookmarks::get_bookmark(pool, id)
        .await
        .map_err(db_err)?
        .filter(|row| row.user_id == user_id && row.deleted_at.is_none())
        .ok_or_else(|| BookError::NotFound(format!("书签不存在: {id}")))?;
    if !is_valid_kind(kind) {
        return Err(BookError::Validation(format!(
            "书签类型 {kind} 不在闭集（bookmark/note）"
        )));
    }
    let mut row = existing;
    row.kind = kind.to_string();
    row.position = position.map(str::to_string);
    row.note = note.map(str::to_string);
    row.color = color.map(str::to_string);
    row.updated_at = None; // LWW 由 DB MAX(excluded, bookmarks) 自管
    bookmarks::upsert_bookmark(pool, &row)
        .await
        .map_err(db_err)?;
    Ok(row)
}

/// 书内书签/笔记读口（排 tombstone；updated_at 倒序）。
pub async fn list_bookmarks_by_book(
    pool: &SqlitePool,
    book_id: &str,
) -> Result<Vec<BookmarkRow>, BookError> {
    bookmarks::list_by_book(pool, book_id).await.map_err(db_err)
}

/// 用户全部书签/笔记读口（排 tombstone；updated_at 倒序）。
pub async fn list_bookmarks_all(
    pool: &SqlitePool,
    user_id: &str,
) -> Result<Vec<BookmarkRow>, BookError> {
    bookmarks::list_by_user(pool, user_id).await.map_err(db_err)
}

/// 本地删除书签/笔记（deleted_at tombstone；**属主隔离**：仅属主行可删，非属主/
/// 不存在同返 0 幂等；服务端点落地后随 ADR 一并处理同步与真删）。
pub async fn remove_bookmark(pool: &SqlitePool, user_id: &str, id: &str) -> Result<u64, BookError> {
    bookmarks::soft_delete(pool, user_id, id)
        .await
        .map_err(db_err)
}

// ====== 阅读器四旋钮（BOO-12：05 §368 Aa 面板；客户端视图态，无写端点） ======
