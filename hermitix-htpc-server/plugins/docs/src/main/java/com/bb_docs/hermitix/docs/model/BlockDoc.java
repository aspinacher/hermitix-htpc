package com.bb_docs.hermitix.docs.model;

import java.time.LocalDateTime;

/** BlockDoc：块式文档表映射（docs/10 V-D1，docs_block_doc；普通类 setter，MyBatis 驼峰自动映射）。 */
public class BlockDoc {
    private String id;
    private String userId;
    private String title;
    private String blocksJson;
    private String contentText;
    private LocalDateTime createdAt;
    private LocalDateTime updatedAt;
    private Long version;
    /** OFF-25 回收站（V7）：软删起点/到期清理时点（NULL=未删）。 */
    private LocalDateTime deletedAt;
    private LocalDateTime purgeAfter;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getTitle() { return title; }
    public void setTitle(String title) { this.title = title; }
    public String getBlocksJson() { return blocksJson; }
    public void setBlocksJson(String blocksJson) { this.blocksJson = blocksJson; }
    public String getContentText() { return contentText; }
    public void setContentText(String contentText) { this.contentText = contentText; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
    public Long getVersion() { return version; }
    public void setVersion(Long version) { this.version = version; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime deletedAt) { this.deletedAt = deletedAt; }
    public LocalDateTime getPurgeAfter() { return purgeAfter; }
    public void setPurgeAfter(LocalDateTime purgeAfter) { this.purgeAfter = purgeAfter; }
}
