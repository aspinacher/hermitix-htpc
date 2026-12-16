package com.bb_docs.hermitix.parental.model;

import java.time.LocalDateTime;

/** content_rating 行（跨域分级注册表；批准提案②：三档 1=普通/2=青少年/3=成人；未分级=无行=fail-open）。 */
public class ContentRating {

    private String id;
    private String domain;
    private String itemId;
    private Integer ageRating;
    private String updatedBy;
    private Integer rev;
    private LocalDateTime updatedAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getDomain() { return domain; }
    public void setDomain(String domain) { this.domain = domain; }
    public String getItemId() { return itemId; }
    public void setItemId(String itemId) { this.itemId = itemId; }
    public Integer getAgeRating() { return ageRating; }
    public void setAgeRating(Integer ageRating) { this.ageRating = ageRating; }
    public String getUpdatedBy() { return updatedBy; }
    public void setUpdatedBy(String updatedBy) { this.updatedBy = updatedBy; }
    public Integer getRev() { return rev; }
    public void setRev(Integer rev) { this.rev = rev; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }
}
