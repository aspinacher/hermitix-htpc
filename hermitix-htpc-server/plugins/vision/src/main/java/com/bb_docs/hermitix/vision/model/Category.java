package com.bb_docs.hermitix.vision.model;

/** Category：分类（属性标记，v1 平面列表）；photoCount 为列表查询的聚合计数列。 */
public class Category {
    private String id;
    private String userId;
    private String name;
    private String color;
    private Integer sort;
    private java.time.LocalDateTime createdAt;
    private long photoCount;

    /** v2：归属图库 */
    private String galleryId;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
    public String getColor() { return color; }
    public void setColor(String color) { this.color = color; }
    public Integer getSort() { return sort; }
    public void setSort(Integer sort) { this.sort = sort; }
    public java.time.LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(java.time.LocalDateTime createdAt) { this.createdAt = createdAt; }
    public long getPhotoCount() { return photoCount; }
    public void setPhotoCount(long photoCount) { this.photoCount = photoCount; }
    public String getGalleryId() { return galleryId; }
    public void setGalleryId(String galleryId) { this.galleryId = galleryId; }
}
