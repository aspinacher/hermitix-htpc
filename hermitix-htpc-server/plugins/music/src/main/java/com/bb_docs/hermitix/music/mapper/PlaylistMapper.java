package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.Playlist;
import com.bb_docs.hermitix.music.model.Track;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/** 播放列表；SQL 见同包 PlaylistMapper.xml。 */
public interface PlaylistMapper {

    List<Playlist> listByUser(@Param("userId") String userId);

    Playlist findById(@Param("id") String id);

    /** 第239轮：设/改空间密码（Argon2id 散列由服务层算好）。 */
    int setPassword(@Param("id") String id, @Param("passwordHash") String passwordHash);

    /** 第239轮：取消空间密码。 */
    int clearPassword(@Param("id") String id);

    int insert(Playlist playlist);

    int delete(@Param("id") String id);

    int deleteTracks(@Param("playlistId") String playlistId);

    int insertTrack(@Param("id") String id, @Param("playlistId") String playlistId,
                    @Param("trackId") String trackId, @Param("position") int position);

    int deleteTrack(@Param("playlistId") String playlistId, @Param("trackId") String trackId);

    Integer maxPosition(@Param("playlistId") String playlistId);

    List<Track> listTracks(@Param("playlistId") String playlistId);
}
