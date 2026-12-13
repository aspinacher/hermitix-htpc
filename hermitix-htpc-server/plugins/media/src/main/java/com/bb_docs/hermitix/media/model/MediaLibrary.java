package com.bb_docs.hermitix.media.model;

import java.time.LocalDateTime;

/** 媒体库 */
public class MediaLibrary {
    private String id;
    private String userId;
    private String name;
    private String type;
    private String storagePath;
    private String scanCron;
    private LocalDateTime createdAt;

    /** V8（第 160 轮）：多级树父库；null = 根库（旧行全部视为根）。 */
    private String parentId;

    /** V8：树形响应用子库列表（不落库；仅 buildTree 填充后序列化）。 */
    /** 第239轮·§3：空间密码（Argon2id 散列；null=无密码）。API 永不回显。 */
    @com.fasterxml.jackson.annotation.JsonIgnore
    private String passwordHash;

    public String getPasswordHash() { return passwordHash; }
    public void setPasswordHash(String v) { this.passwordHash = (v == null || v.isBlank()) ? null : v; }
    public boolean isPasswordEnabled() { return passwordHash != null && !passwordHash.isEmpty(); }

    /** 第234轮：绑定的对象存储配置（可空=域默认）。 */
    private String storageProfileId;

    public String getStorageProfileId() { return storageProfileId; }
    public void setStorageProfileId(String storageProfileId) { this.storageProfileId = storageProfileId; }

    private final java.util.List<MediaLibrary> children = new java.util.ArrayList<>();

    public MediaLibrary() {
    }

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
    public String getType() { return type; }
    public void setType(String type) { this.type = type; }
    public String getStoragePath() { return storagePath; }
    public void setStoragePath(String storagePath) { this.storagePath = storagePath; }
    public String getScanCron() { return scanCron; }
    public void setScanCron(String scanCron) { this.scanCron = scanCron; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }

    public String getParentId() { return parentId; }
    public void setParentId(String parentId) { this.parentId = parentId; }
    public java.util.List<MediaLibrary> getChildren() { return children; }
}
