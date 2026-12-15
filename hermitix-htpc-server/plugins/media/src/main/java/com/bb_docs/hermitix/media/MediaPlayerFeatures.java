package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.server.api.http.Router;

/**
 * 播放器侧功能点路由装配（MED-05 收藏 / MED-13 字幕 / MED-14 音轨 / MED-25 跳片头片尾）。
 *
 * <p>**注册顺序硬约束**：必须在 {@link MediaEndpoints#register} 之前调用——
 * GET /api/media/favorites 若晚于 /api/media/{id} 注册会被其吞掉（宿主路由 first-match-wins，
 * 见 RouterImpl.invokeRoute；同机制先例：/api/transcode/profiles 先于 /api/transcode/{taskId}）。
 */
final class MediaPlayerFeatures {

    private MediaPlayerFeatures() {
    }

    static void register(Router router, MediaEndpoints.Ctx c) {
        MediaFavoriteEndpoints.register(router, c);
        MediaSubtitleEndpoints.register(router, c);
        MediaAudioEndpoints.register(router, c);
        MediaSkipMarkEndpoints.register(router, c);
    }
}