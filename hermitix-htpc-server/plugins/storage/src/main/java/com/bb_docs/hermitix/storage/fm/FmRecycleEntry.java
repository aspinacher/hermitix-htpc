package com.bb_docs.hermitix.storage.fm;

import java.time.LocalDateTime;

/**
 * FM recycle-bin row (fm_recycle table). Soft delete moves the object to a tombstone under
 * {@code .fm-trash/<id>/<key>} and registers this row; purge deletes the tombstone (real S3 delete)
 * after the 30-day retention window (Q-FM-3: registry soft delete + delayed purge).
 * ASCII-only on purpose.
 */
public final class FmRecycleEntry {

    private String id;
    private String profileId;
    private String bucket;
    private String objectKey;
    private String trashKey;
    private long sizeBytes;
    private String contentType;
    private String etag;
    private String deletedBy;
    private LocalDateTime deletedAt;
    private LocalDateTime purgeAfter;
    private LocalDateTime restoredAt;
    private String restoredKey;
    private LocalDateTime purgedAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getProfileId() { return profileId; }
    public void setProfileId(String profileId) { this.profileId = profileId; }
    public String getBucket() { return bucket; }
    public void setBucket(String bucket) { this.bucket = bucket; }
    public String getObjectKey() { return objectKey; }
    public void setObjectKey(String objectKey) { this.objectKey = objectKey; }
    public String getTrashKey() { return trashKey; }
    public void setTrashKey(String trashKey) { this.trashKey = trashKey; }
    public long getSizeBytes() { return sizeBytes; }
    public void setSizeBytes(long sizeBytes) { this.sizeBytes = sizeBytes; }
    public String getContentType() { return contentType; }
    public void setContentType(String contentType) { this.contentType = contentType; }
    public String getEtag() { return etag; }
    public void setEtag(String etag) { this.etag = etag; }
    public String getDeletedBy() { return deletedBy; }
    public void setDeletedBy(String deletedBy) { this.deletedBy = deletedBy; }
    public LocalDateTime getDeletedAt() { return deletedAt; }
    public void setDeletedAt(LocalDateTime deletedAt) { this.deletedAt = deletedAt; }
    public LocalDateTime getPurgeAfter() { return purgeAfter; }
    public void setPurgeAfter(LocalDateTime purgeAfter) { this.purgeAfter = purgeAfter; }
    public LocalDateTime getRestoredAt() { return restoredAt; }
    public void setRestoredAt(LocalDateTime restoredAt) { this.restoredAt = restoredAt; }
    public String getRestoredKey() { return restoredKey; }
    public void setRestoredKey(String restoredKey) { this.restoredKey = restoredKey; }
    public LocalDateTime getPurgedAt() { return purgedAt; }
    public void setPurgedAt(LocalDateTime purgedAt) { this.purgedAt = purgedAt; }
}
