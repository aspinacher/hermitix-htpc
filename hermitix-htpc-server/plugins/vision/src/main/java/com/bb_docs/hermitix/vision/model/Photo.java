package com.bb_docs.hermitix.vision.model;

import java.time.LocalDateTime;

/** Photo：vision-plugin 表映射（普通类 setter，MyBatis 驼峰自动映射）。 */
public class Photo {
    private String id;
    private String userId;
    private String objectKey;
    private Long fileSize;
    private Integer width;
    private Integer height;
    private String format;
    private java.time.LocalDateTime takenAt;
    private java.time.LocalDateTime createdAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getObjectKey() { return objectKey; }
    public void setObjectKey(String objectKey) { this.objectKey = objectKey; }
    public Long getFileSize() { return fileSize; }
    public void setFileSize(Long fileSize) { this.fileSize = fileSize; }
    public Integer getWidth() { return width; }
    public void setWidth(Integer width) { this.width = width; }
    public Integer getHeight() { return height; }
    public void setHeight(Integer height) { this.height = height; }
    public String getFormat() { return format; }
    public void setFormat(String format) { this.format = format; }
    public java.time.LocalDateTime getTakenAt() { return takenAt; }
    public void setTakenAt(java.time.LocalDateTime takenAt) { this.takenAt = takenAt; }
    public java.time.LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(java.time.LocalDateTime createdAt) { this.createdAt = createdAt; }

    private String thumbKey;

    public String getThumbKey() { return thumbKey; }
    public void setThumbKey(String thumbKey) { this.thumbKey = thumbKey; }

    /** 聚合列（timeline 查询填充；非表字段）：color|name 对，;; 分隔 */
    private String categoriesCsv;
    /** 聚合列：批注数 */
    private Long annoCount;

    /** v2：归属图库 */
    private String galleryId;

    /** v2：内容哈希（sha256，移动保关联） */
    private String contentHash;

    /** v2：标签名聚合列（;; 分隔，时间线查询填充） */
    private String tagsCsv;

    /** VIS-35：软删起点（NULL=未删）。@JsonIgnore——既有端点 Photo 形状零漂移，回收站 API 专用 DTO 暴露。 */
    @com.fasterxml.jackson.annotation.JsonIgnore
    private java.time.LocalDateTime deletedAt;
    /** VIS-35：到期清理时点（=deletedAt+30 天）。 */
    @com.fasterxml.jackson.annotation.JsonIgnore
    private java.time.LocalDateTime purgeAfter;

    public String getCategoriesCsv() { return categoriesCsv; }
    public void setCategoriesCsv(String categoriesCsv) { this.categoriesCsv = categoriesCsv; }
    public Long getAnnoCount() { return annoCount; }
    public void setAnnoCount(Long annoCount) { this.annoCount = annoCount; }
    public String getGalleryId() { return galleryId; }
    public void setGalleryId(String galleryId) { this.galleryId = galleryId; }
    public String getContentHash() { return contentHash; }
    public void setContentHash(String contentHash) { this.contentHash = contentHash; }
    public String getTagsCsv() { return tagsCsv; }
    public void setTagsCsv(String tagsCsv) { this.tagsCsv = tagsCsv; }

    public java.time.LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(java.time.LocalDateTime deletedAt) { this.deletedAt = deletedAt; }
    public java.time.LocalDateTime getPurgeAfter() { return purgeAfter; }
    public void setPurgeAfter(java.time.LocalDateTime purgeAfter) { this.purgeAfter = purgeAfter; }
}