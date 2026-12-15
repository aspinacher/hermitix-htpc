package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** Exam：考试（G6 LMS E09；表 learn_exam）：duration_minutes/attempts_allowed/open_at/close_at；shuffle_questions。
 * <p>B1 数据层（G6 分册1 §2.1 E09；表 learn_exam）；枚举值校验/权限过滤/软删策略为端点层职责（B2），
 * 本类只做字段映射（MyBatis 驼峰自动映射）。</p> */
public class Exam {
    private String id;
    private String courseId;
    private String title;
    private String description;
    private Integer durationMinutes;
    private Integer maxScore;
    private Integer passScore;
    private Integer attemptsAllowed;
    private LocalDateTime openAt;
    private LocalDateTime closeAt;
    private Integer shuffleQuestions;
    private LocalDateTime updatedAt;
    private Integer rev;
    private LocalDateTime deletedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getCourseId() { return courseId; }
    public void setCourseId(String v) { this.courseId = v; }
    public String getTitle() { return title; }
    public void setTitle(String v) { this.title = v; }
    public String getDescription() { return description; }
    public void setDescription(String v) { this.description = v; }
    public Integer getDurationMinutes() { return durationMinutes; }
    public void setDurationMinutes(Integer v) { this.durationMinutes = v; }
    public Integer getMaxScore() { return maxScore; }
    public void setMaxScore(Integer v) { this.maxScore = v; }
    public Integer getPassScore() { return passScore; }
    public void setPassScore(Integer v) { this.passScore = v; }
    public Integer getAttemptsAllowed() { return attemptsAllowed; }
    public void setAttemptsAllowed(Integer v) { this.attemptsAllowed = v; }
    public LocalDateTime getOpenAt() { return openAt; }
    public void setOpenAt(LocalDateTime v) { this.openAt = v; }
    public LocalDateTime getCloseAt() { return closeAt; }
    public void setCloseAt(LocalDateTime v) { this.closeAt = v; }
    public Integer getShuffleQuestions() { return shuffleQuestions; }
    public void setShuffleQuestions(Integer v) { this.shuffleQuestions = v; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime v) { this.updatedAt = v; }
    public Integer getRev() { return rev; }
    public void setRev(Integer v) { this.rev = v; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime v) { this.deletedAt = v; }
}
