package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** Card：learn-plugin 表映射（普通类 setter，MyBatis 驼峰自动映射）。 */
public class Card {
    private String id;
    private String deckId;
    private String userId;
    private String front;
    private String back;
    private Integer ease;
    private Integer intervalDays;
    private java.time.LocalDateTime dueAt;
    private java.time.LocalDateTime createdAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getDeckId() { return deckId; }
    public void setDeckId(String deckId) { this.deckId = deckId; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getFront() { return front; }
    public void setFront(String front) { this.front = front; }
    public String getBack() { return back; }
    public void setBack(String back) { this.back = back; }
    public Integer getEase() { return ease; }
    public void setEase(Integer ease) { this.ease = ease; }
    public Integer getIntervalDays() { return intervalDays; }
    public void setIntervalDays(Integer intervalDays) { this.intervalDays = intervalDays; }
    public java.time.LocalDateTime getDueAt() { return dueAt; }
    public void setDueAt(java.time.LocalDateTime dueAt) { this.dueAt = dueAt; }
    public java.time.LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(java.time.LocalDateTime createdAt) { this.createdAt = createdAt; }
}