// media library common (rule-22 split)
#[allow(unused_imports)]
use crate::client::MediaError;

/// MEDIA-19：size 契约默认 50（服务端非数字静默回落默认值，客户端同默认）。
pub const DEFAULT_PAGE_SIZE: i64 = 50;

/// 分页拉全量的页数防呆上限：200 页 × 50 条 = 10000 条（防服务端 count 异常空转）。
pub const MAX_FETCH_PAGES: u32 = 200;

/// 分类树扁平化最大深度（旧仓 pc-windows 口径提额）：超深链剪断，残节点由补扫兜底。
pub const MAX_CATEGORY_DEPTH: usize = 16;

/// sqlx 错误 → MediaError（DB 层失败归一 Internal，透传原文供排障）。
pub fn db_err(e: sqlx::Error) -> MediaError {
    MediaError::Internal(e.to_string())
}
