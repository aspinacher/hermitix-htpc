package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** Answer：尝试答卷（G6 LMS E12；表 learn_answer）：uk(attempt_id,question_id)；submitted 后只读（端点层纪律，LRN-08）。
 * <p>B1 数据层（G6 分册1 §2.1 E12；表 learn_answer）；枚举值校验/权限过滤/软删策略为端点层职责（B2），
 * 本类只做字段映射（MyBatis 驼峰自动映射）。</p> */
public class Answer {
    private String id;
    private String attemptId;
    private String questionId;
    private String responseJson;
    private Integer awardedScore;
    private String gradedBy;
    private LocalDateTime gradedAt;
    private LocalDateTime updatedAt;
    private Integer rev;
    private LocalDateTime deletedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getAttemptId() { return attemptId; }
    public void setAttemptId(String v) { this.attemptId = v; }
    public String getQuestionId() { return questionId; }
    public void setQuestionId(String v) { this.questionId = v; }
    public String getResponseJson() { return responseJson; }
    public void setResponseJson(String v) { this.responseJson = v; }
    public Integer getAwardedScore() { return awardedScore; }
    public void setAwardedScore(Integer v) { this.awardedScore = v; }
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
