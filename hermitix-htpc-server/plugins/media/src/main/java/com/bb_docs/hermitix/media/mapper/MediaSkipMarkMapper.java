package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.MediaSkipMark;
import org.apache.ibatis.annotations.Param;

/** MED-25 跳片头片尾标记；SQL 见同包 MediaSkipMarkMapper.xml。 */
public interface MediaSkipMarkMapper {

    MediaSkipMark findByItem(@Param("itemId") String itemId);

    /** 存在则更新、不存在则插入（双方言单语句：INSERT ... ON DUPLICATE KEY UPDATE，主键 item_id）。 */
    int upsert(MediaSkipMark mark);

    int deleteByItem(@Param("itemId") String itemId);
}