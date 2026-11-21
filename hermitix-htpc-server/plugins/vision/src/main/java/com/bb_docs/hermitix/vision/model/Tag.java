package com.bb_docs.hermitix.vision.model;

/** Tag：标签（v2 图库私有、自由命名、无颜色/快捷键；照片↔标签多对多）；photoCount 为聚合列。 */
public class Tag {
    private String id;
    private String galleryId;
    private String name;
    private java.time.LocalDateTime createdAt;
    private long photoCount;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getGalleryId() { return galleryId; }
    public void setGalleryId(String galleryId) { this.galleryId = galleryId; }
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
    public java.time.LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(java.time.LocalDateTime createdAt) { this.createdAt = createdAt; }
    public long getPhotoCount() { return photoCount; }
    public void setPhotoCount(long photoCount) { this.photoCount = photoCount; }
}
