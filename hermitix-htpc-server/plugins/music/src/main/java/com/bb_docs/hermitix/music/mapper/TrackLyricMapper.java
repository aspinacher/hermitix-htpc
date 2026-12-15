package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.TrackLyric;
import org.apache.ibatis.annotations.Param;

/** 曲目歌词（MUS-15）；SQL 见同包 TrackLyricMapper.xml。属主校验在端点层（经 music_track 可见性）。 */
public interface TrackLyricMapper {

    TrackLyric findByTrackId(@Param("trackId") String trackId);

    int insert(TrackLyric lyric);

    /** 全量更新内容/格式/来源/语言/偏移（按主键 id；updated_at 由调用方置）。 */
    int update(TrackLyric lyric);

    /** 删曲目级联清理（DELETE /api/music/tracks/{id} 调用；防孤儿行）。 */
    int deleteByTrackId(@Param("trackId") String trackId);
}