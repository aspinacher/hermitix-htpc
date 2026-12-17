package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.Track;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 收藏；SQL 见同包 FavoriteMapper.xml。 */
public interface FavoriteMapper {

    List<Track> listByUser(@Param("userId") String userId);

    long countByUser(@Param("userId") String userId, @Param("trackId") String trackId);

    int insert(@Param("id") String id, @Param("userId") String userId,
               @Param("trackId") String trackId);

    int delete(@Param("userId") String userId, @Param("trackId") String trackId);

    /** 曲目随行删除（防孤儿行；TrackLyricMapper.deleteByTrackId 同纪律；audit-286 I1-1）。 */
    int deleteByTrackId(@Param("trackId") String trackId);
}
