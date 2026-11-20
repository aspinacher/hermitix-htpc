package com.bb_docs.hermitix.book.model;

import java.time.LocalDateTime;

/** Book：book-plugin 表映射（普通类 setter，MyBatis 驼峰自动映射）。 */
public class Book {
    private String id;
    private String userId;
    private String title;
    private String author;
    private String format;
    private String objectKey;
    private Long fileSize;
    private java.time.LocalDateTime createdAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getTitle() { return title; }
    public void setTitle(String title) { this.title = title; }
    public String getAuthor() { return author; }
    public void setAuthor(String author) { this.author = author; }
    public String getFormat() { return format; }
    public void setFormat(String format) { this.format = format; }
    public String getObjectKey() { return objectKey; }
    public void setObjectKey(String objectKey) { this.objectKey = objectKey; }
    public Long getFileSize() { return fileSize; }
    public void setFileSize(Long fileSize) { this.fileSize = fileSize; }
    public java.time.LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(java.time.LocalDateTime createdAt) { this.createdAt = createdAt; }
}