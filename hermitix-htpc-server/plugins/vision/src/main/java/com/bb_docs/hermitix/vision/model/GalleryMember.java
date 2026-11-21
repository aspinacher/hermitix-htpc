package com.bb_docs.hermitix.vision.model;

/** GalleryMember：图库成员（owner/editor/viewer；非成员不可见该图库）。 */
public class GalleryMember {
    private String galleryId;
    private String userId;
    private String role;

    public String getGalleryId() { return galleryId; }
    public void setGalleryId(String galleryId) { this.galleryId = galleryId; }
    public String getUserId() { return userId; }
    public void setUserId(String userId) { this.userId = userId; }
    public String getRole() { return role; }
    public void setRole(String role) { this.role = role; }
}
