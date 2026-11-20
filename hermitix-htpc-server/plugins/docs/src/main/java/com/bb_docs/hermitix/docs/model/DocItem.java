package com.bb_docs.hermitix.docs.model;

import java.time.LocalDateTime;

/** DocItem：docs-plugin 表映射（普通类 setter，MyBatis 驼峰自动映射）。 */
public class DocItem {
    private String id;
    private String userId;
    private String title;
    private String format;
    private String objectKey;
    private Long fileSize;
    private String contentText;
    private java.time.LocalDateTime createdAt;
    private String tags;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getTitle() { return title; }
    public void setTitle(String title) { this.title = title; }
    public String getFormat() { return format; }
    public void setFormat(String format) { this.format = format; }
    public String getObjectKey() { return objectKey; }
    public void setObjectKey(String objectKey) { this.objectKey = objectKey; }
    public Long getFileSize() { return fileSize; }
    public void setFileSize(Long fileSize) { this.fileSize = fileSize; }
    public String getContentText() { return contentText; }
    public void setContentText(String contentText) { this.contentText = contentText; }
    public java.time.LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(java.time.LocalDateTime createdAt) { this.createdAt = createdAt; }
    public String getTags() { return tags; }
    public void setTags(String tags) { this.tags = tags; }
}