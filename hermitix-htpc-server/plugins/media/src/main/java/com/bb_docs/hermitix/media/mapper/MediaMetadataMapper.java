package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.MediaMetadata;
import org.apache.ibatis.annotations.Param;

/** 元数据（TMDB/豆瓣采集）；SQL 见同包 MediaMetadataMapper.xml（U-3：mapper XML 为主）。 */
public interface MediaMetadataMapper {

    MediaMetadata findByItemId(@Param("itemId") String itemId);

    MediaMetadata findByTmdbId(@Param("tmdbId") long tmdbId);

    int insert(MediaMetadata meta);

    int update(MediaMetadata meta);
}
