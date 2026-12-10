//! 位置型书签桥接（rule-22 按主题拆分；app/src/media.rs 母册留指针）。
//!
//! 内容：㊲轮（Q-P17d）**位置型书签**本地表读写（详情页「书签」Tab 数据源）。
//!
//! 纪律：
//! - **纯本地**（服务端无书签端点/专表）→ 不发网络请求，**不入 sync_outbox**；
//! - 文案判据落 core（`bookmark_time_text` / `bookmark_title_text`），app 只送事实；
//! - UI 自持结构 `BookmarkData` 由 app 从域行转换（UI 零依赖域 crate）。

use super::*;

/// ㊲轮（Q-P17d）：加载某媒体的**位置型书签**（本地表；详情页「书签」Tab 数据源）。
///
/// 纯本地读（服务端无书签端点）→ 不发网络请求。
pub(super) async fn load_bookmarks(
    shared: &BridgeShared,
    label: &str,
    media_id: &str,
) -> Vec<MediaEvent> {
    let Ok(pool) = ensure_pool(shared).await else {
        return vec![failed(label, "media.db 初始化失败")];
    };
    match hermitix_media::detail::list_bookmarks_local(&pool, media_id).await {
        Ok(rows) => {
            let bookmarks = rows
                .into_iter()
                .map(|row| BookmarkData {
                    id: row.id,
                    media_id: row.media_id,
                    position_secs: row.position_secs,
                    title: row.title,
                })
                .collect();
            vec![MediaEvent::BookmarksLoaded {
                media_id: media_id.to_string(),
                bookmarks,
            }]
        }
        Err(error) => vec![failed(label, &error.user_message())],
    }
}

/// ㊳轮（Q-P17d）：**播放器内添加书签**（位置由 UI 侧当前播放位置给出；纯本地写）。
///
/// 写后回该条目的列表（详情页「书签」Tab 同步刷新）。
pub(super) async fn add_bookmark(
    shared: &BridgeShared,
    label: &str,
    media_id: &str,
    position_secs: i64,
) -> Vec<MediaEvent> {
    let Ok(pool) = ensure_pool(shared).await else {
        return vec![failed(label, "media.db 初始化失败")];
    };
    match hermitix_media::detail::add_bookmark_local(&pool, media_id, position_secs, None).await {
        Ok(_) => load_bookmarks(shared, label, media_id).await,
        Err(error) => vec![failed(label, &error.user_message())],
    }
}

/// ㊲轮（Q-P17d）：删除位置型书签（按 id；0 行=不存在 → 幂等，仍回列表刷新）。
pub(super) async fn delete_bookmark(
    shared: &BridgeShared,
    label: &str,
    media_id: &str,
    id: i64,
) -> Vec<MediaEvent> {
    let Ok(pool) = ensure_pool(shared).await else {
        return vec![failed(label, "media.db 初始化失败")];
    };
    match hermitix_media::detail::delete_bookmark_local(&pool, id).await {
        Ok(_) => load_bookmarks(shared, label, media_id).await,
        Err(error) => vec![failed(label, &error.user_message())],
    }
}
