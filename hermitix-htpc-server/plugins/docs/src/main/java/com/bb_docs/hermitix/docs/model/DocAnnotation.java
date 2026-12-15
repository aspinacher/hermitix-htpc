package com.bb_docs.hermitix.docs.model;

import java.time.LocalDateTime;

/** DocAnnotation：批注表映射（OFF-14，docs_annotation；普通类 setter，MyBatis 驼峰自动映射）。 */
public class DocAnnotation {
    private String id;
    private String userId;
    private String docId;
    private String blockDocId;
    private String anchorKind;
    private String anchor;
    private String body;
    private String color;
    private Boolean resolved;
    private LocalDateTime createdAt;
    private LocalDateTime updatedAt;
    private LocalDateTime deletedAt;
    private Long rev;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getDocId() { return docId; }
    public void setDocId(String docId) { this.docId = docId; }
    public String getBlockDocId() { return blockDocId; }
    public void setBlockDocId(String blockDocId) { this.blockDocId = blockDocId; }
    public String getAnchorKind() { return anchorKind; }
    public void setAnchorKind(String anchorKind) { this.anchorKind = anchorKind; }
    public String getAnchor() { return anchor; }
    public void setAnchor(String anchor) { this.anchor = anchor; }
    public String getBody() { return body; }
    public void setBody(String body) { this.body = body; }
    public String getColor() { return color; }
    public void setColor(String color) { this.color = color; }
    public Boolean getResolved() { return resolved; }
    public void setResolved(Boolean resolved) { this.resolved = resolved; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime deletedAt) { this.deletedAt = deletedAt; }
    public Long getRev() { return rev; }
    public void setRev(Long rev) { this.rev = rev; }
}
