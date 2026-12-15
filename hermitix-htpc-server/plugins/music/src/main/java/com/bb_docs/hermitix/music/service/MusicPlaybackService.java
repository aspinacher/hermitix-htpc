package com.bb_docs.hermitix.music.service;

import com.bb_docs.hermitix.music.mapper.MusicPlayHistoryMapper;
import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.model.MusicPlayHistory;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.DataAccess;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * 播放记录（COM-11 续播卡 music 域数据面；对齐 media PlaybackService 形态）：
 * 按 (user_id, track_id) upsert 播放位置（uk_music_play_history 唯一键保证同用户同曲目只更新不重复插）；
 * 最近查询按 last_played_at 倒序带曲目信息（续播卡 music 域数据源）。
 *
 * <p>user_id 由端点层取 MusicGuard.userIdOf（Principal.userId()，auth.required=false 时缺省 'local'）；
 * 写前曲目可见性校验（findByIdVisible；非属主=不可见=404，music SEC-02 同口径——media recordPlayback
 * 无可见性校验，此处按 music 域本地纪律收紧，偏差已披露主会话）。
 */
public final class MusicPlaybackService {

    private final DataAccess data;

    public MusicPlaybackService(DataAccess data) {
        this.data = data;
    }

    /** 上报播放：已存在则更新位置/时长/时间戳，否则插入；返回落库记录。曲目不可见=404（不落库）。 */
    public MusicPlayHistory record(String userId, String trackId, Long positionSeconds, Long durationSeconds) {
        String owner = userId == null || userId.isBlank() ? "local" : userId;
        if (data.mapper(TrackMapper.class).findByIdVisible(trackId, owner) == null) {
            throw new ApiException(ErrorCode.NOT_FOUND, "曲目不存在: " + trackId);
        }
        return data.inTxReturning(() -> {
            MusicPlayHistoryMapper mapper = data.mapper(MusicPlayHistoryMapper.class);
            MusicPlayHistory existing = mapper.find(owner, trackId);
            LocalDateTime now = LocalDateTime.now();
            if (existing == null) {
                MusicPlayHistory fresh = new MusicPlayHistory();
                fresh.setId(UUID.randomUUID().toString());
                fresh.setUserId(owner);
                fresh.setTrackId(trackId);
                fresh.setPositionSeconds(positionSeconds);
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

    /**
     * 最近播放 top N（last_played_at 倒序）。视图契约（信封 data 部分为数组，行字段）：
     * trackId/title/artistName/albumName（曲目联查，title 可能为 null=未命名）、
     * positionSeconds（最近上报播放位置秒，未上报=0）、durationSeconds（曲目时长秒，music_track，可空）、
     * lastPlayedAt（ISO 时间串）。
     */
    public List<Map<String, Object>> recent(String userId, int limit) {
        String owner = userId == null || userId.isBlank() ? "local" : userId;
        int max = limit > 0 ? Math.min(limit, 500) : 50;
        List<MusicPlayHistory> rows = data.mapper(MusicPlayHistoryMapper.class).recentWithTrack(owner, max);
        List<Map<String, Object>> out = new ArrayList<>(rows.size());
        for (MusicPlayHistory row : rows) {
            Map<String, Object> view = new LinkedHashMap<>();
            view.put("trackId", row.getTrackId());
            view.put("title", row.getTitle());
            view.put("artistName", row.getArtistName());
            view.put("albumName", row.getAlbumName());
            view.put("positionSeconds", row.getPositionSeconds() == null ? 0L : row.getPositionSeconds());
            view.put("durationSeconds", row.getDurationSecondsOfTrack());
            view.put("lastPlayedAt", row.getLastPlayedAt());
            out.add(view);
        }
        return out;
    }
}