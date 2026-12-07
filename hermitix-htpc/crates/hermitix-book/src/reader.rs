//! book.reader：阅读器业务模块（BOO-04 阅读进度/书签/笔记 + BOO-11 多格式渲染 +
//! BOO-12 排版 + BOO-13 翻页导航，M7-c 派工）。详见子模块头注释（rule-22 split）。

pub mod bookmark;
pub mod link;
pub mod progress;
pub mod typography;

pub use bookmark::{
    add_bookmark, edit_bookmark, is_valid_kind, list_bookmarks_all, list_bookmarks_by_book,
    new_bookmark_id, remove_bookmark, BOOKMARK_KINDS, BOOKMARK_KIND_BOOKMARK, BOOKMARK_KIND_NOTE,
};
pub use link::{
    ensure_renderable, is_renderable, link_needs_renew, link_ttl_unusable, now_epoch,
    offline_read_task, read_link, renew_decision, ReadLink, ReadLinkDto, RenewDecision,
    PRESIGN_TTL_FALLBACK_SECS,
};
pub use progress::{
    load_progress, save_progress, snapshot_from_dto, InMemoryProgressStore, ProgressAck,
    ProgressBody, ProgressDto, ProgressSnapshot, ReadingProgressStore,
};
pub use typography::{
    effective_font_size, is_large_text, normalize_typography, page_percent, turn_page, PageTurn,
    ReaderTheme, ReadingPosition, Typography, FONT_SIZE_MAX_PX, FONT_SIZE_MIN_PX,
};

#[path = "reader/tests.rs"]
#[cfg(test)]
mod tests;
