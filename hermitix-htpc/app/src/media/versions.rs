//! 版本列表桥接（rule-22 按主题拆分；app/src/media.rs 母册留指针）。
//!
//! 内容：㊷轮（Q-P17b）**同影片多文件版本**（服务端 `GET /api/media/{id}/versions`）。
//!
//! 纪律：
//! - UI 自持结构 `MediaVersionData` 由 app 从域 DTO 转换（UI 零依赖域 crate）；
//! - **纯服务端数据**（无 tmdb_id → 服务端回空列表，客户端原样呈现，禁本地臆造版本）；
//! - 未登录 / 无服务端地址 → **显式失败**（禁静默无反应）。

use super::*;

/// ㊷轮（Q-P17b）：加载某媒体的**版本列表**（服务端；复用请求通道已构造的 client）。
pub(super) async fn load_versions(
    client: &MediaClient,
    label: &str,
    media_id: &str,
) -> Vec<MediaEvent> {
    match hermitix_media::detail::list_versions(client, media_id).await {
        Ok(dto) => {
            let versions = dto
                .versions
                .into_iter()
                .map(|version| MediaVersionData {
                    item_id: version.item_id,
                    title: version.title,
                    file_size: version.file_size,
                    width: version.width,
                    height: version.height,
                    codec_video: version.codec_video,
                    codec_audio: version.codec_audio,
                    duration: version.duration,
                    is_current: version.is_current,
                })
                .collect();
            vec![MediaEvent::VersionsLoaded {
                media_id: media_id.to_string(),
                versions,
            }]
        }
        Err(error) => vec![failed(label, &error.user_message())],
    }
}
