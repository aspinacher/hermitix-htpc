package com.bb_docs.hermitix.music.model;

import java.time.LocalDateTime;

/** 曲目标签行（music_track_tag 表映射；MUS-04，T-MUS-05 planned 承载）。用户级：(user_id, track_id, tag) 唯一。 */
public class TrackTag {
    private String id;
    private String userId;
    private String trackId;
    private String tag;
    private LocalDateTime createdAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getTrackId() { return trackId; }
    public void setTrackId(String trackId) { this.trackId = trackId; }
    public String getTag() { return tag; }
    public void setTag(String tag) { this.tag = tag; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
}
