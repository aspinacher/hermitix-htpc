package com.bb_docs.hermitix.music.model;

import java.time.LocalDateTime;

/** Playlist：music-plugin 表映射（普通类 setter，MyBatis 驼峰自动映射）。 */
public class Playlist {
    private String id;
    private String userId;
    private String name;
    private java.time.LocalDateTime createdAt;

    /** 第235轮：歌单绑定的对象存储（可空=域默认）。 */
    private String storageProfileId;
    private String storagePrefix;

    public String getStorageProfileId() { return storageProfileId; }
    public void setStorageProfileId(String v) { this.storageProfileId = v; }
    public String getStoragePrefix() { return storagePrefix; }
    public void setStoragePrefix(String v) { this.storagePrefix = v; }

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
    public java.time.LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(java.time.LocalDateTime createdAt) { this.createdAt = createdAt; }
}