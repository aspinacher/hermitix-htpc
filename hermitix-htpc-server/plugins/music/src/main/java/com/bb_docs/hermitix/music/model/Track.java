package com.bb_docs.hermitix.music.model;

import java.time.LocalDateTime;

/** 曲目：music_track 表映射；artistName/albumName/favoriteTime/playlistPosition 为联查附加列。 */
public class Track {
    private String id;
    private String albumId;
    private String userId;
    private String objectKey;
    private Long fileSize;
    private String title;
    private Integer trackNo;
    private String format;
    private Integer durationSeconds;
    private LocalDateTime createdAt;
    private String artistName;
    private String albumName;
    private LocalDateTime favoriteTime;
    private Integer playlistPosition;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getAlbumId() { return albumId; }
    public void setAlbumId(String albumId) { this.albumId = albumId; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getObjectKey() { return objectKey; }
    public void setObjectKey(String objectKey) { this.objectKey = objectKey; }
    public Long getFileSize() { return fileSize; }
    public void setFileSize(Long fileSize) { this.fileSize = fileSize; }
    public String getTitle() { return title; }
    public void setTitle(String title) { this.title = title; }
    public Integer getTrackNo() { return trackNo; }
    public void setTrackNo(Integer trackNo) { this.trackNo = trackNo; }
    public String getFormat() { return format; }
    public void setFormat(String format) { this.format = format; }
    public Integer getDurationSeconds() { return durationSeconds; }
    public void setDurationSeconds(Integer durationSeconds) { this.durationSeconds = durationSeconds; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
    public String getArtistName() { return artistName; }
    public void setArtistName(String artistName) { this.artistName = artistName; }
    public String getAlbumName() { return albumName; }
    public void setAlbumName(String albumName) { this.albumName = albumName; }
    public LocalDateTime getFavoriteTime() { return favoriteTime; }
    public void setFavoriteTime(LocalDateTime favoriteTime) { this.favoriteTime = favoriteTime; }
    public Integer getPlaylistPosition() { return playlistPosition; }
    public void setPlaylistPosition(Integer playlistPosition) { this.playlistPosition = playlistPosition; }
}
