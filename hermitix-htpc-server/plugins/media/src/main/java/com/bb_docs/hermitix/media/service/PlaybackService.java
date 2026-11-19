package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.mapper.PlaybackMapper;
import com.bb_docs.hermitix.media.model.PlaybackRecord;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

/**
 * 续播（多端）：按 user_id + item_id upsert 播放位置；历史按最近播放倒序。
 *
 * <p>user_id 由端点层取 Principal.userId()（鉴权开启）或缺省 'local'（auth.required=false）；
 * uk_playback_user_item 唯一键保证同用户同条目只更新不重复插。
 */
public final class PlaybackService {

    private final DataAccess data;

    public PlaybackService(DataAccess data) {
        this.data = data;
    }

    /** 上报播放位置：已存在则更新位置/时长/时间戳，否则插入；返回落库记录 */
    public PlaybackRecord record(String userId, String itemId, Long positionSeconds, Long durationSeconds) {
        String owner = userId == null || userId.isBlank() ? "local" : userId;
        return data.inTxReturning(() -> {
            PlaybackMapper mapper = data.mapper(PlaybackMapper.class);
            PlaybackRecord existing = mapper.find(owner, itemId);
            LocalDateTime now = LocalDateTime.now();
            if (existing == null) {
                PlaybackRecord fresh = new PlaybackRecord();
                fresh.setId(UUID.randomUUID().toString());
                fresh.setUserId(owner);
                fresh.setItemId(itemId);
                fresh.setPositionSeconds(positionSeconds == null ? 0L : positionSeconds);
                fresh.setDurationSeconds(durationSeconds);
                fresh.setLastPlayedAt(now);
                mapper.insert(fresh);
                return fresh;
            }
            existing.setPositionSeconds(positionSeconds == null
                    ? existing.getPositionSeconds() : positionSeconds);
            existing.setDurationSeconds(durationSeconds == null
                    ? existing.getDurationSeconds() : durationSeconds);
            existing.setLastPlayedAt(now);
            mapper.update(existing);
            return existing;
        });
    }

    /** 续播历史（按最近播放倒序） */
    public List<PlaybackRecord> history(String userId, int limit) {
        String owner = userId == null || userId.isBlank() ? "local" : userId;
        int max = limit > 0 ? Math.min(limit, 500) : 50;
        return data.mapper(PlaybackMapper.class).history(owner, max);
    }
}
