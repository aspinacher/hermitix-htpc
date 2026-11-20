package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** ReviewLog：learn-plugin 表映射（普通类 setter，MyBatis 驼峰自动映射）。 */
public class ReviewLog {
    private String id;
    private String cardId;
    private String userId;
    private Integer grade;
    private java.time.LocalDateTime reviewedAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getCardId() { return cardId; }
    public void setCardId(String cardId) { this.cardId = cardId; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public Integer getGrade() { return grade; }
    public void setGrade(Integer grade) { this.grade = grade; }
    public java.time.LocalDateTime getReviewedAt() { return reviewedAt; }
    public void setReviewedAt(java.time.LocalDateTime reviewedAt) { this.reviewedAt = reviewedAt; }
}