package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.PlaybackRecord;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 播放记录（多端续播）；SQL 见同包 PlaybackMapper.xml（U-3：mapper XML 为主）。 */
public interface PlaybackMapper {

    PlaybackRecord find(@Param("userId") String userId, @Param("itemId") String itemId);

    List<PlaybackRecord> history(@Param("userId") String userId, @Param("limit") int limit);

    int insert(PlaybackRecord r);

    int update(PlaybackRecord r);

    /** 条目随行删除（防孤儿行；audit-286 I1-2 级联补齐；多端记录按 item 全量清）。 */
    int deleteByItemId(@Param("itemId") String itemId);
}
