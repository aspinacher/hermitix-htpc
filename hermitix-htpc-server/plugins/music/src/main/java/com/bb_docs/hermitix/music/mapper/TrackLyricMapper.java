package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.TrackLyric;
import org.apache.ibatis.annotations.Param;

import java.time.LocalDateTime;
import java.util.List;

/** 曲目歌词（MUS-15 + 媒体域批 1:N 多版本）；SQL 见同包 TrackLyricMapper.xml。属主校验在端点层（经 music_track 可见性）。 */
public interface TrackLyricMapper {

    /** 主版本（默认读）：lang IS NULL 的原文行优先，无原文取最早一行（created_at ASC，id 次序键保确定性）。 */
    TrackLyric findByTrackId(@Param("trackId") String trackId);

    /** 按语言定位版本行（lang=null → 原文行 lang IS NULL）；无该行返回 null。 */
    TrackLyric findByTrackIdAndLang(@Param("trackId") String trackId, @Param("lang") String lang);

    /** 全部版本行（主版本在前：lang IS NULL 优先，其余 created_at ASC）。 */
    List<TrackLyric> listByTrackId(@Param("trackId") String trackId);

    int insert(TrackLyric lyric);

    /** 全量更新内容/格式/来源/语言/偏移（按主键 id；updated_at 由调用方置）。 */
    int update(TrackLyric lyric);

    /** 曲目级校准偏移同步（多版本共享 offset_ms，Kodi/Navidrome 口径；updated_at 由调用方置）。 */
    int updateOffsetByTrack(@Param("trackId") String trackId, @Param("offsetMs") Long offsetMs,
                            @Param("updatedAt") LocalDateTime updatedAt);

    /** 删曲目级联清理（DELETE /api/music/tracks/{id} 调用；防孤儿行）。 */
    int deleteByTrackId(@Param("trackId") String trackId);

    /** 删单语言版本行（lang=null → 仅删原文行；DELETE /lyrics?lang= 调用）。 */
    int deleteByTrackIdAndLang(@Param("trackId") String trackId, @Param("lang") String lang);
}
