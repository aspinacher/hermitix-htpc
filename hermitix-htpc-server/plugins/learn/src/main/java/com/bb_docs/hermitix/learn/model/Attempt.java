package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** Attempt：考试尝试（G6 LMS E11；表 learn_attempt）：uk(exam_id,user_id,attempt_no)；status=in_progress/submitted/graded/expired 四态。
 * <p>B1 数据层（G6 分册1 §2.1 E11；表 learn_attempt）；枚举值校验/权限过滤/软删策略为端点层职责（B2），
 * 本类只做字段映射（MyBatis 驼峰自动映射）。</p> */
public class Attempt {
    private String id;
    private String examId;
    private String userId;
    private Integer attemptNo;
    private String status;
    private LocalDateTime startedAt;
    private LocalDateTime submittedAt;
    private Integer durationUsedSec;
    private Integer score;
    private LocalDateTime updatedAt;
    private Integer rev;
    private LocalDateTime deletedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getExamId() { return examId; }
    public void setExamId(String v) { this.examId = v; }
    public String getUserId() { return userId; }
    public void setUserId(String v) { this.userId = v; }
    public Integer getAttemptNo() { return attemptNo; }
    public void setAttemptNo(Integer v) { this.attemptNo = v; }
    public String getStatus() { return status; }
    public void setStatus(String v) { this.status = v; }
    public LocalDateTime getStartedAt() { return startedAt; }
    public void setStartedAt(LocalDateTime v) { this.startedAt = v; }
    public LocalDateTime getSubmittedAt() { return submittedAt; }
    public void setSubmittedAt(LocalDateTime v) { this.submittedAt = v; }
    public Integer getDurationUsedSec() { return durationUsedSec; }
    public void setDurationUsedSec(Integer v) { this.durationUsedSec = v; }
    public Integer getScore() { return score; }
    public void setScore(Integer v) { this.score = v; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime v) { this.updatedAt = v; }
    public Integer getRev() { return rev; }
    public void setRev(Integer v) { this.rev = v; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime v) { this.deletedAt = v; }
}
