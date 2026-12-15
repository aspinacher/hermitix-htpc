package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** Lesson：课时（G6 LMS E03；表 learn_lesson）：最小学习单元；kind 七值 reading/video/audio/quiz/assignment/exam/external；course_id 冗余免 JOIN。
 * <p>B1 数据层（G6 分册1 §2.1 E03；表 learn_lesson）；枚举值校验/权限过滤/软删策略为端点层职责（B2），
 * 本类只做字段映射（MyBatis 驼峰自动映射）。</p> */
public class Lesson {
    private String id;
    private String chapterId;
    private String courseId;
    private String title;
    private String kind;
    private Integer sortIndex;
    private Integer durationMinutes;
    private Integer required;
    private LocalDateTime updatedAt;
    private Integer rev;
    private LocalDateTime deletedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getChapterId() { return chapterId; }
    public void setChapterId(String v) { this.chapterId = v; }
    public String getCourseId() { return courseId; }
    public void setCourseId(String v) { this.courseId = v; }
    public String getTitle() { return title; }
    public void setTitle(String v) { this.title = v; }
    public String getKind() { return kind; }
    public void setKind(String v) { this.kind = v; }
    public Integer getSortIndex() { return sortIndex; }
    public void setSortIndex(Integer v) { this.sortIndex = v; }
    public Integer getDurationMinutes() { return durationMinutes; }
    public void setDurationMinutes(Integer v) { this.durationMinutes = v; }
    public Integer getRequired() { return required; }
    public void setRequired(Integer v) { this.required = v; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime v) { this.updatedAt = v; }
    public Integer getRev() { return rev; }
    public void setRev(Integer v) { this.rev = v; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime v) { this.deletedAt = v; }
}
