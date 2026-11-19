package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;

/** 播放记录（多端续播） */
public class PlaybackRecord {
    private String id;
    private String userId;
    private String itemId;
    private Long positionSeconds;
    private Long durationSeconds;
    private LocalDateTime lastPlayedAt;

    public PlaybackRecord() {
    }

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getItemId() { return itemId; }
    public void setItemId(String itemId) { this.itemId = itemId; }
    public Long getPositionSeconds() { return positionSeconds; }
    public void setPositionSeconds(Long positionSeconds) { this.positionSeconds = positionSeconds; }
    public Long getDurationSeconds() { return durationSeconds; }
    public void setDurationSeconds(Long durationSeconds) { this.durationSeconds = durationSeconds; }
    public LocalDateTime getLastPlayedAt() { return lastPlayedAt; }
    public void setLastPlayedAt(LocalDateTime lastPlayedAt) { this.lastPlayedAt = lastPlayedAt; }
}
