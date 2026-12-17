package com.bb_docs.hermitix.media.mapper;

import java.util.List;

/**
 * 本插件全部 mapper（S1 修复 M-2：启动期 registerMappers + assertMappersRegistered 全量断言，
 * 杜绝旧 media UserMapper/RememberTokenMapper 漏注册 → 运行期 BindingException 的故障模式）。
 * 身份相关 mapper 不在此列（归 auth-plugin）。
 */
public final class MediaMappers {

    public static final List<Class<?>> ALL = List.of(
            CategoryMapper.class,
            MediaLibraryMapper.class,
            MediaItemMapper.class,
            MediaProbeCacheMapper.class,
            MediaMetadataMapper.class,
            PlaybackMapper.class,
            TranscodeMapper.class,
            TranscodeProfileMapper.class,
            // 播放器侧功能点（MED-05/13/14/25）：收藏/字幕/音轨/音轨选择/跳片头片尾
            MediaFavoriteMapper.class,
            MediaSubtitleMapper.class,
            MediaSubtitlePrefMapper.class,
            MediaAudioTrackMapper.class,
            MediaAudioPrefMapper.class,
            MediaSkipMarkMapper.class);

    private MediaMappers() {
    }

    public static List<Class<?>> all() {
        return ALL;
    }
}
