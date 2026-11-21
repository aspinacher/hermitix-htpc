package com.bb_docs.hermitix.vision.model;

/** Annotation：文字批注（body + 可选归一化区域 0..1；region 全空 = 整图批注）。 */
public class Annotation {
    private String id;
    private String photoId;
    private String userId;
    private String body;
    private Float regionX;
    private Float regionY;
    private Float regionW;
    private Float regionH;
    private java.time.LocalDateTime createdAt;
    private java.time.LocalDateTime updatedAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getPhotoId() { return photoId; }
    public void setPhotoId(String photoId) { this.photoId = photoId; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getBody() { return body; }
    public void setBody(String body) { this.body = body; }
    public Float getRegionX() { return regionX; }
    public void setRegionX(Float regionX) { this.regionX = regionX; }
    public Float getRegionY() { return regionY; }
    public void setRegionY(Float regionY) { this.regionY = regionY; }
    public Float getRegionW() { return regionW; }
    public void setRegionW(Float regionW) { this.regionW = regionW; }
    public Float getRegionH() { return regionH; }
    public void setRegionH(Float regionH) { this.regionH = regionH; }
    public java.time.LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(java.time.LocalDateTime createdAt) { this.createdAt = createdAt; }
    public java.time.LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(java.time.LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
}
