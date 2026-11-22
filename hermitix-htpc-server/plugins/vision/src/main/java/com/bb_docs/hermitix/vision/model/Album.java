package com.bb_docs.hermitix.vision.model;

import java.time.LocalDateTime;

/** Album：vision-plugin 表映射（普通类 setter，MyBatis 驼峰自动映射）。 */
public class Album {
    private String id;
    private String userId;
    private String name;
    private java.time.LocalDateTime createdAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
    public java.time.LocalDateTime getCreatedAt() { return createdAt; }
    private Integer photoCount;

    public Integer getPhotoCount() { return photoCount; }
    public void setPhotoCount(Integer photoCount) { this.photoCount = photoCount; }
    public void setCreatedAt(java.time.LocalDateTime createdAt) { this.createdAt = createdAt; }
}