package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.MediaSubtitlePref;
import org.apache.ibatis.annotations.Param;

/** MED-13 字幕选择偏好；SQL 见同包 MediaSubtitlePrefMapper.xml。 */
public interface MediaSubtitlePrefMapper {

    MediaSubtitlePref findByUserItem(@Param("userId") String userId, @Param("itemId") String itemId);

    /** 存在则更新、不存在则插入（双方言单语句：INSERT ... ON DUPLICATE KEY UPDATE，主键 user_id+item_id）。 */
    int upsert(@Param("userId") String userId, @Param("itemId") String itemId, @Param("subtitleId") String subtitleId);

    int delete(@Param("userId") String userId, @Param("itemId") String itemId);

    /** 条目随行删除（防孤儿行；audit-286 I1-2 级联补齐；用户级偏好按 item 全量清）。 */
    int deleteByItemId(@Param("itemId") String itemId);

    /** 字幕被删除时清理指向它的偏好（防悬挂引用；同 MediaAudioPrefMapper.deleteByTrack 口径）。 */
    int deleteBySubtitle(@Param("subtitleId") String subtitleId);
}
