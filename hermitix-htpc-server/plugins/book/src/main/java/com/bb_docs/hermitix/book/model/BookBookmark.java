package com.bb_docs.hermitix.book.model;

import java.time.LocalDateTime;

/**
 * BookBookmark：BOO-04 书签表映射（普通类 setter，MyBatis 驼峰自动映射）。
 * position=不透明串（EPUB=CFI、PDF=页码；BOO-G03 无语义标定→原样存取）。
 * 幂等口径：同 user×book×position 唯一（服务端 uk_book_bookmark_pos）。
 */
public class BookBookmark {
    private String id;
    private String userId;
    private String bookId;
    private String position;
    private String label;
    private LocalDateTime createdAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getBookId() { return bookId; }
    public void setBookId(String bookId) { this.bookId = bookId; }
    public String getPosition() { return position; }
    public void setPosition(String position) { this.position = position; }
    public String getLabel() { return label; }
    public void setLabel(String label) { this.label = label; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
}
