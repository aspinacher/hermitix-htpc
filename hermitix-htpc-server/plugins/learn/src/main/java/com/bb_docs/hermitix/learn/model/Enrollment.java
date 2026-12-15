package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** Enrollment：报名（G6 LMS E05；表 learn_enrollment）：用户×课程参与关系；uk(course_id,user_id)；status=active/completed/dropped；progress_percent=派生值（客户端算回写不同步，0001_init.sql:76）。
 * <p>B1 数据层（G6 分册1 §2.1 E05；表 learn_enrollment）；枚举值校验/权限过滤/软删策略为端点层职责（B2），
 * 本类只做字段映射（MyBatis 驼峰自动映射）。</p> */
public class Enrollment {
    private String id;
    private String courseId;
    private String userId;
    private String status;
    private LocalDateTime enrolledAt;
    private LocalDateTime completedAt;
    private LocalDateTime updatedAt;
    private Integer rev;
    private LocalDateTime deletedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getCourseId() { return courseId; }
    public void setCourseId(String v) { this.courseId = v; }
    public String getUserId() { return userId; }
    public void setUserId(String v) { this.userId = v; }
    public String getStatus() { return status; }
    public void setStatus(String v) { this.status = v; }
    public LocalDateTime getEnrolledAt() { return enrolledAt; }
    public void setEnrolledAt(LocalDateTime v) { this.enrolledAt = v; }
    public LocalDateTime getCompletedAt() { return completedAt; }
    public void setCompletedAt(LocalDateTime v) { this.completedAt = v; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime v) { this.updatedAt = v; }
    public Integer getRev() { return rev; }
    public void setRev(Integer v) { this.rev = v; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime v) { this.deletedAt = v; }
}
