package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.storage.StorageProfile;
import com.bb_docs.hermitix.storage.StorageProfiles;

/**
 * Shared profile/bucket scope resolution for the storage-domain batch surfaces (FM-07 transfer
 * credentials, FM-19 refs). Mirrors FmService.scope(): explicit profile id first, else the
 * domain/global resolve. An explicit bucket must match the profile bucket — presign credentials
 * and ref locators are bound to the profile bucket (the storage SPI has no cross-bucket mode).
 * ASCII-only on purpose (fm-console batch convention).
 */
final class FmScope {

    /** Same value as FmService.FM_DOMAIN (the storage plugin id); kept single-sourced. */
    static final String FM_DOMAIN = FmService.FM_DOMAIN;

    record Resolved(StorageProfile profile, String bucket) {
    }

    private FmScope() {
    }

    static Resolved resolve(StorageProfiles profiles, String profileId, String bucketRaw) {
        StorageProfile p = (profileId != null && !profileId.isBlank())
                ? profiles.find(profileId.trim())
                        .orElseThrow(() -> ApiException.notFound("storage profile not found: " + profileId))
                : profiles.resolve(FM_DOMAIN)
                        .orElseThrow(() -> ApiException.notFound(
                                "no storage profile available (global or domain:" + FM_DOMAIN + ")"));
        String bucket = p.getBucket();
        if (bucketRaw != null && !bucketRaw.isBlank() && !bucketRaw.trim().equals(bucket)) {
            throw ApiException.badRequest("bucket mismatch: this surface is bound to the storage profile bucket "
                    + bucket + " (got " + bucketRaw + ")");
        }
        return new Resolved(p, bucket);
    }
}
