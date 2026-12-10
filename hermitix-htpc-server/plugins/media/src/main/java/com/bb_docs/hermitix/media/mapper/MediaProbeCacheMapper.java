package com.bb_docs.hermitix.media.mapper;

import com.bb_docs.hermitix.media.model.MediaProbeCache;
import org.apache.ibatis.annotations.Param;

/** Probe cache rows (Q-P17c-C1: cross-process cache; SQL in MediaProbeCacheMapper.xml). */
public interface MediaProbeCacheMapper {

    /** Cached row for one object key (null when absent). */
    MediaProbeCache findByKey(@Param("objectKey") String objectKey);

    /** Insert or replace one row. */
    int upsert(@Param("objectKey") String objectKey,
               @Param("payload") String payload,
               @Param("expiresAt") long expiresAt);

    /** Drop expired rows (housekeeping; returns deleted count). */
    int deleteExpired(@Param("nowMillis") long nowMillis);

    /** Drop the row for one object key (called when the media is deleted). */
    int deleteByKey(@Param("objectKey") String objectKey);
}
