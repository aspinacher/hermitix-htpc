package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** Submission：作业提交（G6 LMS E08；表 learn_submission）：uk(assignment_id,user_id,version)；status=draft/submitted/graded/returned 四态；version 自增保留历史（LRN-07）。
 * <p>B1 数据层（G6 分册1 §2.1 E08；表 learn_submission）；枚举值校验/权限过滤/软删策略为端点层职责（B2），
 * 本类只做字段映射（MyBatis 驼峰自动映射）。</p> */
public class Submission {
    private String id;
    private String assignmentId;
    private String enrollmentId;
    private String userId;
    private Integer version;
    private String contentText;
    private String fileKey;
    private String url;
    private String status;
    private LocalDateTime submittedAt;
    private Integer score;
    private String feedback;
    private String gradedBy;
    private LocalDateTime gradedAt;
    private LocalDateTime updatedAt;
    private Integer rev;
    private LocalDateTime deletedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getAssignmentId() { return assignmentId; }
    public void setAssignmentId(String v) { this.assignmentId = v; }
    public String getEnrollmentId() { return enrollmentId; }
    public void setEnrollmentId(String v) { this.enrollmentId = v; }
    public String getUserId() { return userId; }
    public void setUserId(String v) { this.userId = v; }
    public Integer getVersion() { return version; }
    public void setVersion(Integer v) { this.version = v; }
    public String getContentText() { return contentText; }
    public void setContentText(String v) { this.contentText = v; }
    public String getFileKey() { return fileKey; }
    public void setFileKey(String v) { this.fileKey = v; }
    public String getUrl() { return url; }
    public void setUrl(String v) { this.url = v; }
    public String getStatus() { return status; }
    public void setStatus(String v) { this.status = v; }
    public LocalDateTime getSubmittedAt() { return submittedAt; }
    public void setSubmittedAt(LocalDateTime v) { this.submittedAt = v; }
    public Integer getScore() { return score; }
    public void setScore(Integer v) { this.score = v; }
    public String getFeedback() { return feedback; }
    public void setFeedback(String v) { this.feedback = v; }
    public String getGradedBy() { return gradedBy; }
    public void setGradedBy(String v) { this.gradedBy = v; }
    public LocalDateTime getGradedAt() { return gradedAt; }
    public void setGradedAt(LocalDateTime v) { this.gradedAt = v; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime v) { this.updatedAt = v; }
    public Integer getRev() { return rev; }
    public void setRev(Integer v) { this.rev = v; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime v) { this.deletedAt = v; }
}
