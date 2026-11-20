package com.bb_docs.hermitix.music.model;

import java.time.LocalDateTime;

/** Album：music-plugin 表映射（普通类 setter，MyBatis 驼峰自动映射）。 */
public class Album {
    private String id;
    private String artistId;
    private String name;
    private java.time.LocalDateTime createdAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getArtistId() { return artistId; }
    public void setArtistId(String artistId) { this.artistId = artistId; }
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
    public java.time.LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(java.time.LocalDateTime createdAt) { this.createdAt = createdAt; }
}