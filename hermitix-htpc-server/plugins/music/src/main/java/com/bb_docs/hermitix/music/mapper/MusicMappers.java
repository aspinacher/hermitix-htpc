package com.bb_docs.hermitix.music.mapper;

import java.util.List;

/**
 * music-plugin 全部 mapper（M-2 惯例：启动期 registerMappers + assertMappersRegistered 全量断言，
 * 杜绝漏注册导致运行期 BindingException）。
 */
public final class MusicMappers {

    public static final List<Class<?>> ALL = List.of(
            ArtistMapper.class,
            AlbumMapper.class,
            TrackMapper.class,
            FavoriteMapper.class,
            PlaylistMapper.class,
            TrackLyricMapper.class,
            TrackRatingMapper.class,
            TrackTagMapper.class,
            MusicMetadataMapper.class,
            MusicPlayHistoryMapper.class);

    private MusicMappers() {
    }

    public static List<Class<?>> all() {
        return ALL;
    }
}
