//! 章节列表桥接（rule-22 按主题拆分；app/src/media.rs 母册留指针）。
//!
//! 内容：㊿+3轮（Q-P17c-B）**章节列表**（服务端 `GET /api/media/{id}/chapters`；
//! 服务端 ffprobe **实时探测**）。
//!
//! 纪律：
//! - UI 自持结构 `ChapterData` 由 app 从域 DTO 转换（UI 零依赖域 crate）；
//! - **纯服务端数据**（容器无章节 → 服务端回空列表，客户端原样呈现，禁本地臆造章节）；
//! - 探测失败（服务端 503）→ **显式失败**（禁静默无反应、禁假空列表）；
//! - 未登录 / 无服务端地址 → **显式失败**。

use super::*;

/// ㊿+3轮（Q-P17c-B）：加载某媒体的**章节列表**（服务端；复用请求通道已构造的 client）。
pub(super) async fn load_chapters(
    client: &MediaClient,
    label: &str,
    media_id: &str,
) -> Vec<MediaEvent> {
    match hermitix_media::detail::list_chapters(client, media_id).await {
        Ok(dto) => {
            let chapters = dto
                .chapters
                .into_iter()
                .map(|chapter| ChapterData {
                    index: chapter.index,
                    title: chapter.title,
                    start_seconds: chapter.start_seconds,
                    end_seconds: chapter.end_seconds,
                })
                .collect();
            vec![MediaEvent::ChaptersLoaded {
                media_id: media_id.to_string(),
                chapters,
            }]
        }
        Err(error) => vec![failed(label, &error.user_message())],
    }
}
