package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;

/** MED-14 音轨选择偏好（用户×条目 → 音轨）；SQL 见同包 mapper/MediaAudioPrefMapper.xml。 */
public class MediaAudioPref {

    private String userId;
    private String itemId;
    private String trackId;
    private LocalDateTime updatedAt;

    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getItemId() { return itemId; }
    public void setItemId(String itemId) { this.itemId = itemId; }
    public String getTrackId() { return trackId; }
    public void setTrackId(String trackId) { this.trackId = trackId; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
}