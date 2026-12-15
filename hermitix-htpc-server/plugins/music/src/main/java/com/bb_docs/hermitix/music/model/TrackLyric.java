package com.bb_docs.hermitix.music.model;

import java.time.LocalDateTime;

/**
 * 曲目歌词（MUS-15，music_track_lyric 表映射）：每曲目一条（唯一键 track_id，PUT 幂等 upsert）。
 * content 内联存储（歌词小文本 ≤256KiB，不依赖对象存储）；offset_ms=用户校准偏移（毫秒）。
 */
public class TrackLyric {
    private String id;
    private String trackId;
    private String format;
    private String content;
    private String source;
    private String lang;
    private Long offsetMs;
    private LocalDateTime createdAt;
    private LocalDateTime updatedAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getTrackId() { return trackId; }
    public void setTrackId(String trackId) { this.trackId = trackId; }
    public String getFormat() { return format; }
    public void setFormat(String format) { this.format = format; }
    public String getContent() { return content; }
    public void setContent(String content) { this.content = content; }
    public String getSource() { return source; }
    public void setSource(String source) { this.source = source; }
    public String getLang() { return lang; }
    public void setLang(String lang) { this.lang = lang; }
    public Long getOffsetMs() { return offsetMs; }
    public void setOffsetMs(Long offsetMs) { this.offsetMs = offsetMs; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
}