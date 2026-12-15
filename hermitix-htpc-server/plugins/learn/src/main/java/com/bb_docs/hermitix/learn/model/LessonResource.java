package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** LessonResource：课时资源引用（G6 LMS E04；表 learn_lesson_resource）：六域 ID 级定位器（不变式①：只存 ref 不复制内容）；resource_domain 七值 media/vision/music/book/learn/office/external，resource_role=primary/supplementary/reference。
 * <p>B1 数据层（G6 分册1 §2.1 E04；表 learn_lesson_resource）；枚举值校验/权限过滤/软删策略为端点层职责（B2），
 * 本类只做字段映射（MyBatis 驼峰自动映射）。</p> */
public class LessonResource {
    private String id;
    private String lessonId;
    private String resourceDomain;
    private String resourceRef;
    private String resourceRole;
    private Integer sortIndex;
    private String note;
    private LocalDateTime updatedAt;
    private Integer rev;
    private LocalDateTime deletedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getLessonId() { return lessonId; }
    public void setLessonId(String v) { this.lessonId = v; }
    public String getResourceDomain() { return resourceDomain; }
    public void setResourceDomain(String v) { this.resourceDomain = v; }
    public String getResourceRef() { return resourceRef; }
    public void setResourceRef(String v) { this.resourceRef = v; }
    public String getResourceRole() { return resourceRole; }
    public void setResourceRole(String v) { this.resourceRole = v; }
    public Integer getSortIndex() { return sortIndex; }
    public void setSortIndex(Integer v) { this.sortIndex = v; }
    public String getNote() { return note; }
    public void setNote(String v) { this.note = v; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime v) { this.updatedAt = v; }
    public Integer getRev() { return rev; }
    public void setRev(Integer v) { this.rev = v; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime v) { this.deletedAt = v; }
}
