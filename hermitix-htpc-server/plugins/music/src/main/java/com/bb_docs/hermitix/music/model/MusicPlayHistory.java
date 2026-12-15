package com.bb_docs.hermitix.music.model;

import java.time.LocalDateTime;

/** 播放记录（music_play_history 表映射；COM-11 续播卡，对齐 media PlaybackRecord 形态）。
 *  title/artistName/albumName/durationSecondsOfTrack 为联查附加列（recentWithTrack 最近查询，
 *  Track.java artistName/albumName 联查附加列先例）。 */
public class MusicPlayHistory {
    private String id;
    private String userId;
    private String trackId;
    private Long positionSeconds;
    private Long durationSeconds;
    private LocalDateTime lastPlayedAt;
    // —— 联查附加列（recentWithTrack）——
    private String title;
    private String artistName;
    private String albumName;
    /** music_track.duration_seconds（曲目时长，续播卡进度分母用；与上报的 durationSeconds 区分）。 */
    private Integer durationSecondsOfTrack;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getTrackId() { return trackId; }
    public void setTrackId(String trackId) { this.trackId = trackId; }
    public Long getPositionSeconds() { return positionSeconds; }
    public void setPositionSeconds(Long positionSeconds) { this.positionSeconds = positionSeconds; }
    public Long getDurationSeconds() { return durationSeconds; }
    public void setDurationSeconds(Long durationSeconds) { this.durationSeconds = durationSeconds; }
    public LocalDateTime getLastPlayedAt() { return lastPlayedAt; }
    public void setLastPlayedAt(LocalDateTime lastPlayedAt) { this.lastPlayedAt = lastPlayedAt; }
    public String getTitle() { return title; }
    public void setTitle(String title) { this.title = title; }
    public String getArtistName() { return artistName; }
    public void setArtistName(String artistName) { this.artistName = artistName; }
    public String getAlbumName() { return albumName; }
    public void setAlbumName(String albumName) { this.albumName = albumName; }
    public Integer getDurationSecondsOfTrack() { return durationSecondsOfTrack; }
    public void setDurationSecondsOfTrack(Integer durationSecondsOfTrack) { this.durationSecondsOfTrack = durationSecondsOfTrack; }
}