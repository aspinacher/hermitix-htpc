package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.TrackRating;
import org.apache.ibatis.annotations.Param;

import java.time.LocalDateTime;

/** MUS-04 曲目评分；SQL 见同包 TrackRatingMapper.xml。用户级 (user_id, track_id) 唯一（V5 唯一键）。 */
public interface TrackRatingMapper {

    TrackRating findByUserAndTrack(@Param("userId") String userId, @Param("trackId") String trackId);

    int insert(TrackRating rating);

    int updateRating(@Param("id") String id, @Param("rating") int rating,
                     @Param("updatedAt") LocalDateTime updatedAt);

    /** 清除评分（rating=0 语义=删行回到未评分基线；幂等：无行也返回 0）。 */
    int delete(@Param("userId") String userId, @Param("trackId") String trackId);

    /** 曲目随行删除（防孤儿行；audit-286 I1-1 级联补齐；用户级行按 track_id 全量清）。 */
    int deleteByTrackId(@Param("trackId") String trackId);

    long countByUser(@Param("userId") String userId);
}
