package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.MusicPlayHistory;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 播放记录（COM-11 续播卡，对齐 media PlaybackMapper 形态）；SQL 见同包 MusicPlayHistoryMapper.xml。 */
public interface MusicPlayHistoryMapper {

    MusicPlayHistory find(@Param("userId") String userId, @Param("trackId") String trackId);

    /** 用户级播放行数（测试/运维计数；TrackRatingMapper.countByUser 同先例）。 */
    int countByUser(@Param("userId") String userId);

    /** 最近播放（last_played_at DESC，带曲目信息联查；已删曲目孤儿行经 inner join 自然脱落）。 */
    List<MusicPlayHistory> recentWithTrack(@Param("userId") String userId, @Param("limit") int limit);

    int insert(MusicPlayHistory r);

    int update(MusicPlayHistory r);

    /** 曲目随行删除（防孤儿行；TrackLyricMapper.deleteByTrackId 同纪律）。 */
    int deleteByTrackId(@Param("trackId") String trackId);
}