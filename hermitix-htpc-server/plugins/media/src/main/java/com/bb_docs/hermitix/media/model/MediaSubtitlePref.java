package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;

/** MED-13 字幕选择偏好（用户×条目 → 默认字幕）；SQL 见同包 mapper/MediaSubtitlePrefMapper.xml。 */
public class MediaSubtitlePref {

    private String userId;
    private String itemId;
    private String subtitleId;
    private LocalDateTime updatedAt;

    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getItemId() { return itemId; }
    public void setItemId(String itemId) { this.itemId = itemId; }
    public String getSubtitleId() { return subtitleId; }
    public void setSubtitleId(String subtitleId) { this.subtitleId = subtitleId; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
}
