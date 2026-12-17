package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.MediaAudioTrack;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** MED-14 音轨登记；SQL 见同包 MediaAudioTrackMapper.xml。 */
public interface MediaAudioTrackMapper {

    List<MediaAudioTrack> listByItem(@Param("itemId") String itemId);

    MediaAudioTrack findById(@Param("id") String id);

    int insert(MediaAudioTrack track);

    /** 更新展示元数据（label/isDefault 终值写入）。 */
    int updateMeta(@Param("id") String id, @Param("label") String label, @Param("isDefault") Boolean isDefault);

    int deleteById(@Param("id") String id);

    /** 条目随行删除（防孤儿行；audit-286 I1-2 级联补齐）。 */
    int deleteByItemId(@Param("itemId") String itemId);
}
