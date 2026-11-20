package com.bb_docs.hermitix.book.model;

import java.time.LocalDateTime;

/** ReadingProgress：book-plugin 表映射（普通类 setter，MyBatis 驼峰自动映射）。 */
public class ReadingProgress {
    private String id;
    private String userId;
    private String bookId;
    private String position;
    private Integer percent;
    private java.time.LocalDateTime updatedAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getBookId() { return bookId; }
    public void setBookId(String bookId) { this.bookId = bookId; }
    public String getPosition() { return position; }
    public void setPosition(String position) { this.position = position; }
    public Integer getPercent() { return percent; }
    public void setPercent(Integer percent) { this.percent = percent; }
    public java.time.LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(java.time.LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
}