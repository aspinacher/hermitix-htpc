package com.bb_docs.hermitix.media.db.mapper;

import com.bb_docs.hermitix.media.model.PlaybackRecord;
import org.apache.ibatis.annotations.Insert;
import org.apache.ibatis.annotations.Param;
import org.apache.ibatis.annotations.Select;
import org.apache.ibatis.annotations.Update;

import java.util.List;

public interface PlaybackMapper {

    @Select("SELECT * FROM playback_record WHERE user_id = #{userId} AND item_id = #{itemId} LIMIT 1")
    PlaybackRecord find(@Param("userId") String userId, @Param("itemId") String itemId);

    @Select("SELECT * FROM playback_record WHERE user_id = #{userId} ORDER BY last_played_at DESC LIMIT #{limit}")
    List<PlaybackRecord> history(@Param("userId") String userId, @Param("limit") int limit);

    @Insert("INSERT INTO playback_record (id, user_id, item_id, position_seconds, duration_seconds, last_played_at) "
            + "VALUES (#{id}, #{userId}, #{itemId}, #{positionSeconds}, #{durationSeconds}, #{lastPlayedAt})")
    int insert(PlaybackRecord r);

    @Update("UPDATE playback_record SET position_seconds = #{positionSeconds}, duration_seconds = #{durationSeconds}, "
            + "last_played_at = #{lastPlayedAt} WHERE id = #{id}")
    int update(PlaybackRecord r);
}