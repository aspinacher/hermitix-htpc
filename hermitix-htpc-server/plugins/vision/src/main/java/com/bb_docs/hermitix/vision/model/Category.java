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

    /** 第249轮·用户口径「相册是一级目录，分类是相册内的二三级目录」：分类归属相册；null=历史数据。 */
    private String albumId;

    /** v3（V7 迁移）：多级树父节点；null = 根分类（旧数据全部视为根，平面语义向后兼容）。 */
    private String parentId;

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
    public String getAlbumId() { return albumId; }
    public void setAlbumId(String albumId) { this.albumId = albumId; }

    public String getGalleryId() { return galleryId; }
    public void setGalleryId(String galleryId) { this.galleryId = galleryId; }

    public String getParentId() { return parentId; }

    /** V7：树形响应用子节点列表（不落库；仅 buildTree 填充后序列化）。 */
    private final java.util.List<Category> children = new java.util.ArrayList<>();

    public java.util.List<Category> getChildren() { return children; }
    public void setParentId(String parentId) { this.parentId = parentId; }
}
