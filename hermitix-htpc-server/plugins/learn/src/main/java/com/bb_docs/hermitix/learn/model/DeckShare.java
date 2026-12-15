package com.bb_docs.hermitix.learn.model;

import java.time.LocalDateTime;

/** DeckShare：LRN-17/G2 卡组共享成员行（表 learn_deck_share；MyBatis 驼峰自动映射）。
 * <p>v1 口径：role 仅 viewer；status 恒 active（取消共享=硬删行，见 DeckShareService）。 */
public class DeckShare {
    private String id;
    private String deckId;
    private String ownerId;
    private String userId;
    private String role;
    private String status;
    private LocalDateTime createdAt;
    private LocalDateTime updatedAt;

    public String getId() { return id; }
    public void setId(String v) { this.id = v; }
    public String getDeckId() { return deckId; }
    public void setDeckId(String v) { this.deckId = v; }
    public String getOwnerId() { return ownerId; }
    public void setOwnerId(String v) { this.ownerId = v; }
    public String getUserId() { return userId; }
    public void setUserId(String v) { this.userId = v; }
    public String getRole() { return role; }
    public void setRole(String v) { this.role = v; }
    public String getStatus() { return status; }
    public void setStatus(String v) { this.status = v; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime v) { this.createdAt = v; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime v) { this.updatedAt = v; }
}
