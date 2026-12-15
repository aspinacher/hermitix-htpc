package com.bb_docs.hermitix.book.model;

import java.time.LocalDateTime;

/**
 * BookNote：BOO-04 笔记表映射（普通类 setter，MyBatis 驼峰自动映射）。
 * 独立笔记（客户端本地优先模型同构：position+text 自含，不锚定书签）；
 * 同位置允许多条笔记（无唯一约束）。text 上限 10240 字符（应用层校验，列宽同值）。
 */
public class BookNote {
    private String id;
    private String userId;
    private String bookId;
    private String position;
    private String text;
    private LocalDateTime createdAt;
    private LocalDateTime updatedAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getBookId() { return bookId; }
    public void setBookId(String bookId) { this.bookId = bookId; }
    public String getPosition() { return position; }
    public void setPosition(String position) { this.position = position; }
    public String getText() { return text; }
    public void setText(String text) { this.text = text; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
}
