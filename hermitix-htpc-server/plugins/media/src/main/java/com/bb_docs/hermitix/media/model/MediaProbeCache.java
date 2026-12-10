package com.bb_docs.hermitix.media.model;

/**
 * Probe cache row (Q-P17c-C1: cross-process cache for ffprobe results).
 *
 * <p>objectKey = S3 object key; payload = serialized probe result; expiresAt = epoch millis.
 */
public class MediaProbeCache {

    private String objectKey;
    private String payload;
    private Long expiresAt;

    public String getObjectKey() {
        return objectKey;
    }

    public void setObjectKey(String objectKey) {
        this.objectKey = objectKey;
    }

    public String getPayload() {
        return payload;
    }

    public void setPayload(String payload) {
        this.payload = payload;
    }

    public Long getExpiresAt() {
        return expiresAt;
    }

    public void setExpiresAt(Long expiresAt) {
        this.expiresAt = expiresAt;
    }
}
