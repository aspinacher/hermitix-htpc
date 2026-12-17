package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.MediaMetadata;
import org.apache.ibatis.annotations.Param;

/** 元数据（TMDB/豆瓣采集）；SQL 见同包 MediaMetadataMapper.xml（U-3：mapper XML 为主）。 */
public interface MediaMetadataMapper {

    MediaMetadata findByItemId(@Param("itemId") String itemId);

    MediaMetadata findByTmdbId(@Param("tmdbId") long tmdbId);

    int insert(MediaMetadata meta);

    int update(MediaMetadata meta);

    /** V9：本地海报键缓存（纯新增语句，不影响既有 update）。 */
    int updatePosterKey(@Param("itemId") String itemId, @Param("posterKey") String posterKey);

    /** 条目随行删除（防孤儿行；audit-286 I1-2 级联补齐；item_id 主键单行）。 */
    int deleteByItemId(@Param("itemId") String itemId);
}
