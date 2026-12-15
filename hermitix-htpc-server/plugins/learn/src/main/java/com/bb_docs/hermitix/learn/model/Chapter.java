package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** Chapter：章节（G6 LMS E02；表 learn_chapter）：课程内一级分组，course_id+sort_index 定序；一层嵌套。
 * <p>B1 数据层（G6 分册1 §2.1 E02；表 learn_chapter）；枚举值校验/权限过滤/软删策略为端点层职责（B2），
 * 本类只做字段映射（MyBatis 驼峰自动映射）。</p> */
public class Chapter {
    private String id;
    private String courseId;
    private String title;
    private Integer sortIndex;
    private LocalDateTime updatedAt;
    private Integer rev;
    private LocalDateTime deletedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getCourseId() { return courseId; }
    public void setCourseId(String v) { this.courseId = v; }
    public String getTitle() { return title; }
    public void setTitle(String v) { this.title = v; }
    public Integer getSortIndex() { return sortIndex; }
    public void setSortIndex(Integer v) { this.sortIndex = v; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime v) { this.updatedAt = v; }
    public Integer getRev() { return rev; }
    public void setRev(Integer v) { this.rev = v; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime v) { this.deletedAt = v; }
}
