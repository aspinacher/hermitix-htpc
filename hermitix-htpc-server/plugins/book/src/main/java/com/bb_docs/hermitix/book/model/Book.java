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
    // BOO-24（V6）：阅读状态闭集 want|reading|finished；NULL=未标记
    private String readStatus;
    // BOO-02（V7）：元数据四列（可空；PUT /api/books/{id}/metadata 录入）
    private String isbn;
    private String publisher;
    private Integer publishedYear;
    private String summary;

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
    public String getReadStatus() { return readStatus; }
    public void setReadStatus(String readStatus) { this.readStatus = readStatus; }
    public String getIsbn() { return isbn; }
    public void setIsbn(String isbn) { this.isbn = isbn; }
    public String getPublisher() { return publisher; }
    public void setPublisher(String publisher) { this.publisher = publisher; }
    public Integer getPublishedYear() { return publishedYear; }
    public void setPublishedYear(Integer publishedYear) { this.publishedYear = publishedYear; }
    public String getSummary() { return summary; }
    public void setSummary(String summary) { this.summary = summary; }
}