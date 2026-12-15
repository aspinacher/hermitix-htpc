package com.bb_docs.hermitix.music.mapper;

import com.bb_docs.hermitix.music.model.EntityLinkStats;
import com.bb_docs.hermitix.music.model.Track;
import com.bb_docs.hermitix.music.model.TrackFieldStats;
import org.apache.ibatis.annotations.Param;

import java.util.List;

/**
 * MUS-02 刮削完整率数据面：字段填充统计 + duration 补全（enrich）读写。
 * 独立 mapper 承载（不改 TrackMapper 既有 SQL——扫描链与 lyrics 批零扰动）；SQL 见同包 MusicMetadataMapper.xml。
 * 统计一律按请求者可见集（SEC-02 口径：曲目 user_id 直滤；艺术家/专辑经 music_track EXISTS 派生）。
 */
public interface MusicMetadataMapper {

    /** 曲目字段填充统计（单行聚合；空库 SUM 列为 null）。 */
    TrackFieldStats trackFieldStats(@Param("userId") String userId);

    /** 请求者可见艺术家的名称填充统计。 */
    EntityLinkStats artistStats(@Param("userId") String userId);

    /** 请求者可见专辑的名称/上级归属填充统计。 */
    EntityLinkStats albumStats(@Param("userId") String userId);

    /** 待补全曲目：请求者可见且 duration_seconds IS NULL（enrich 批量上限 limit）。 */
    List<Track> findMissingDurationVisible(@Param("userId") String userId, @Param("limit") int limit);

    /** 写入探测时长；WHERE 带 duration_seconds IS NULL 守卫（不覆盖既有值，DB 层不变量）。 */
    int updateDuration(@Param("id") String id, @Param("durationSeconds") int durationSeconds);
}
