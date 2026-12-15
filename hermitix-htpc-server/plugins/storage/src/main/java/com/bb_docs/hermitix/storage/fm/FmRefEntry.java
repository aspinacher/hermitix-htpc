package com.bb_docs.hermitix.storage.fm;

import java.time.LocalDateTime;

/**
 * FM-19 cross-domain reference row (fm_ref table; V3__fm_ref.sql). Locator-only model
 * (FM doc 8.2 / SC-FM-07): stores (bucket, object_key, ref_domain, ref_entity_id) and never the
 * content; rows are audit-kept (no hard delete except explicit release by the owning domain).
 * ASCII-only on purpose (fm-console batch convention).
 */
public final class FmRefEntry {

    private String id;
    private String profileId;
    private String bucket;
    private String objectKey;
    private String refDomain;
    private String refEntityId;
    private String refRole;
    private String createdBy;
    private LocalDateTime createdAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getProfileId() { return profileId; }
    public void setProfileId(String profileId) { this.profileId = profileId; }
    public String getBucket() { return bucket; }
    public void setBucket(String bucket) { this.bucket = bucket; }
    public String getObjectKey() { return objectKey; }
    public void setObjectKey(String objectKey) { this.objectKey = objectKey; }
    public String getRefDomain() { return refDomain; }
    public void setRefDomain(String refDomain) { this.refDomain = refDomain; }
    public String getRefEntityId() { return refEntityId; }
    public void setRefEntityId(String refEntityId) { this.refEntityId = refEntityId; }
    public String getRefRole() { return refRole; }
    public void setRefRole(String refRole) { this.refRole = refRole; }
    public String getCreatedBy() { return createdBy; }
    public void setCreatedBy(String createdBy) { this.createdBy = createdBy; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
}
