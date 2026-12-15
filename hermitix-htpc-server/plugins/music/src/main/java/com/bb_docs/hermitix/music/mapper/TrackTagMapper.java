package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.TrackTag;
import org.apache.ibatis.annotations.Param;

/** MUS-04 曲目标签；SQL 见同包 TrackTagMapper.xml。用户级 (user_id, track_id, tag) 唯一（V6 唯一键）。 */
public interface TrackTagMapper {

    TrackTag findByUserAndTrackAndTag(@Param("userId") String userId, @Param("trackId") String trackId,
                                      @Param("tag") String tag);

    int insert(TrackTag tag);

    /** 移除标签（幂等：无行也返回 0；硬删，对齐 music V1~V5 惯例）。 */
    int delete(@Param("userId") String userId, @Param("trackId") String trackId, @Param("tag") String tag);

    long countByUserAndTrack(@Param("userId") String userId, @Param("trackId") String trackId);
}
