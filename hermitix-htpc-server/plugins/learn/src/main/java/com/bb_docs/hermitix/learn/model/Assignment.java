package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** Assignment：作业（G6 LMS E07；表 learn_assignment）：submission_type=text/file/url/none；due_at/max_score/allow_late。
 * <p>B1 数据层（G6 分册1 §2.1 E07；表 learn_assignment）；枚举值校验/权限过滤/软删策略为端点层职责（B2），
 * 本类只做字段映射（MyBatis 驼峰自动映射）。</p> */
public class Assignment {
    private String id;
    private String courseId;
    private String lessonId;
    private String title;
    private String description;
    private String submissionType;
    private LocalDateTime dueAt;
    private Integer maxScore;
    private Integer allowLate;
    private LocalDateTime updatedAt;
    private Integer rev;
    private LocalDateTime deletedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getCourseId() { return courseId; }
    public void setCourseId(String v) { this.courseId = v; }
    public String getLessonId() { return lessonId; }
    public void setLessonId(String v) { this.lessonId = v; }
    public String getTitle() { return title; }
    public void setTitle(String v) { this.title = v; }
    public String getDescription() { return description; }
    public void setDescription(String v) { this.description = v; }
    public String getSubmissionType() { return submissionType; }
    public void setSubmissionType(String v) { this.submissionType = v; }
    public LocalDateTime getDueAt() { return dueAt; }
    public void setDueAt(LocalDateTime v) { this.dueAt = v; }
    public Integer getMaxScore() { return maxScore; }
    public void setMaxScore(Integer v) { this.maxScore = v; }
    public Integer getAllowLate() { return allowLate; }
    public void setAllowLate(Integer v) { this.allowLate = v; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime v) { this.updatedAt = v; }
    public Integer getRev() { return rev; }
    public void setRev(Integer v) { this.rev = v; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime v) { this.deletedAt = v; }
}
