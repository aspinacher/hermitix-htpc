package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** LessonProgress：课时进度（G6 LMS E06；表 learn_lesson_progress）：uk(enrollment_id,lesson_id)；status=not_started/in_progress/completed 三态+position_str；同步白名单实体（v1 停发 push，B4 接线）。
 * <p>B1 数据层（G6 分册1 §2.1 E06；表 learn_lesson_progress）；枚举值校验/权限过滤/软删策略为端点层职责（B2），
 * 本类只做字段映射（MyBatis 驼峰自动映射）。</p> */
public class LessonProgress {
    private String id;
    private String enrollmentId;
    private String lessonId;
    private String status;
    private Integer progressPercent;
    private String positionStr;
    private LocalDateTime startedAt;
    private LocalDateTime completedAt;
    private LocalDateTime updatedAt;
    private Integer rev;
    private LocalDateTime deletedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getEnrollmentId() { return enrollmentId; }
    public void setEnrollmentId(String v) { this.enrollmentId = v; }
    public String getLessonId() { return lessonId; }
    public void setLessonId(String v) { this.lessonId = v; }
    public String getStatus() { return status; }
    public void setStatus(String v) { this.status = v; }
    public Integer getProgressPercent() { return progressPercent; }
    public void setProgressPercent(Integer v) { this.progressPercent = v; }
    public String getPositionStr() { return positionStr; }
    public void setPositionStr(String v) { this.positionStr = v; }
    public LocalDateTime getStartedAt() { return startedAt; }
    public void setStartedAt(LocalDateTime v) { this.startedAt = v; }
    public LocalDateTime getCompletedAt() { return completedAt; }
    public void setCompletedAt(LocalDateTime v) { this.completedAt = v; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime v) { this.updatedAt = v; }
    public Integer getRev() { return rev; }
    public void setRev(Integer v) { this.rev = v; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime v) { this.deletedAt = v; }
}
