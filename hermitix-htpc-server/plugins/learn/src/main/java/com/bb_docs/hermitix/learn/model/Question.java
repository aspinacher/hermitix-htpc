package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** Question：考题（G6 LMS E10；表 learn_question）：kind 六值 single_choice/multi_choice/true_false/fill_blank/short_answer/essay；answer_json 服务端按 attempt 状态脱敏下发（分册1 §3.3）。
 * <p>B1 数据层（G6 分册1 §2.1 E10；表 learn_question）；枚举值校验/权限过滤/软删策略为端点层职责（B2），
 * 本类只做字段映射（MyBatis 驼峰自动映射）。</p> */
public class Question {
    private String id;
    private String examId;
    private String kind;
    private String stem;
    private String optionsJson;
    private String answerJson;
    private Integer score;
    private Integer sortIndex;
    private String explanation;
    private LocalDateTime updatedAt;
    private Integer rev;
    private LocalDateTime deletedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getExamId() { return examId; }
    public void setExamId(String v) { this.examId = v; }
    public String getKind() { return kind; }
    public void setKind(String v) { this.kind = v; }
    public String getStem() { return stem; }
    public void setStem(String v) { this.stem = v; }
    public String getOptionsJson() { return optionsJson; }
    public void setOptionsJson(String v) { this.optionsJson = v; }
    public String getAnswerJson() { return answerJson; }
    public void setAnswerJson(String v) { this.answerJson = v; }
    public Integer getScore() { return score; }
    public void setScore(Integer v) { this.score = v; }
    public Integer getSortIndex() { return sortIndex; }
    public void setSortIndex(Integer v) { this.sortIndex = v; }
    public String getExplanation() { return explanation; }
    public void setExplanation(String v) { this.explanation = v; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime v) { this.updatedAt = v; }
    public Integer getRev() { return rev; }
    public void setRev(Integer v) { this.rev = v; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime v) { this.deletedAt = v; }
}
