package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** Course：课程（G6 LMS E01；表 learn_course）：LMS 顶层容器。status=draft/published/archived，visibility=private/family/shared。
 * <p>B1 数据层（G6 分册1 §2.1 E01；表 learn_course）；枚举值校验/权限过滤/软删策略为端点层职责（B2），
 * 本类只做字段映射（MyBatis 驼峰自动映射）。</p> */
public class Course {
    private String id;
    private String ownerUserId;
    private String title;
    private String subtitle;
    private String description;
    private String coverKey;
    private String subject;
    private String gradeLevel;
    /** LRN-01 分类（自由字符串 ≤64；V6 增列，可空）。 */
    private String category;
    /** LRN-01 标签（JSON 数组字符串承载，如 ["数学","思维"]；V6 增列，可空）。 */
    private String tags;
    /** LRN-01 难度（枚举 beginner/intermediate/advanced；V6 增列，可空）。 */
    private String difficulty;
    private String status;
    private String visibility;
    private Integer estimatedMinutes;
    private LocalDateTime publishedAt;
    private LocalDateTime createdAt;
    private LocalDateTime updatedAt;
    private Integer rev;
    private LocalDateTime deletedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getOwnerUserId() { return ownerUserId; }
    public void setOwnerUserId(String v) { this.ownerUserId = v; }
    public String getTitle() { return title; }
    public void setTitle(String v) { this.title = v; }
    public String getSubtitle() { return subtitle; }
    public void setSubtitle(String v) { this.subtitle = v; }
    public String getDescription() { return description; }
    public void setDescription(String v) { this.description = v; }
    public String getCoverKey() { return coverKey; }
    public void setCoverKey(String v) { this.coverKey = v; }
    public String getSubject() { return subject; }
    public void setSubject(String v) { this.subject = v; }
    public String getGradeLevel() { return gradeLevel; }
    public void setGradeLevel(String v) { this.gradeLevel = v; }
    public String getCategory() { return category; }
    public void setCategory(String v) { this.category = v; }
    public String getTags() { return tags; }
    public void setTags(String v) { this.tags = v; }
    public String getDifficulty() { return difficulty; }
    public void setDifficulty(String v) { this.difficulty = v; }
    public String getStatus() { return status; }
    public void setStatus(String v) { this.status = v; }
    public String getVisibility() { return visibility; }
    public void setVisibility(String v) { this.visibility = v; }
    public Integer getEstimatedMinutes() { return estimatedMinutes; }
    public void setEstimatedMinutes(Integer v) { this.estimatedMinutes = v; }
    public LocalDateTime getPublishedAt() { return publishedAt; }
    public void setPublishedAt(LocalDateTime v) { this.publishedAt = v; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime v) { this.createdAt = v; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime v) { this.updatedAt = v; }
    public Integer getRev() { return rev; }
    public void setRev(Integer v) { this.rev = v; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime v) { this.deletedAt = v; }
}
