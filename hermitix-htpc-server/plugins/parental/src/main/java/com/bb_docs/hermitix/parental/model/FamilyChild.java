package com.bb_docs.hermitix.parental.model;

import java.time.LocalDateTime;

/** family_child 行（家长-儿童关联，批准提案④：auth 零改动/不加 kid 角色；status=active/revoked）。 */
public class FamilyChild {

    private String id;
    private String guardianUserId;
    private String childUserId;
    private String status;
    private LocalDateTime createdAt;
    private LocalDateTime updatedAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getGuardianUserId() { return guardianUserId; }
    public void setGuardianUserId(String guardianUserId) { this.guardianUserId = guardianUserId; }
    public String getChildUserId() { return childUserId; }
    public void setChildUserId(String childUserId) { this.childUserId = childUserId; }
    public String getStatus() { return status; }
    public void setStatus(String status) { this.status = status; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
}
