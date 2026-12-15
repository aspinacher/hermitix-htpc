package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.MediaSubtitle;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** MED-13 字幕；SQL 见同包 MediaSubtitleMapper.xml。 */
public interface MediaSubtitleMapper {

    List<MediaSubtitle> listByItem(@Param("itemId") String itemId);

    MediaSubtitle findById(@Param("id") String id);

    int insert(MediaSubtitle subtitle);

    /** 更新展示元数据（label/lang 终值写入；null=清空）。 */
    int updateMeta(@Param("id") String id, @Param("label") String label, @Param("lang") String lang);

    int deleteById(@Param("id") String id);
}