package com.bb_docs.hermitix.storage.fm;

import software.amazon.awssdk.core.sync.RequestBody;
import software.amazon.awssdk.services.s3.S3Client;
import software.amazon.awssdk.services.s3.model.CopyObjectRequest;
import software.amazon.awssdk.services.s3.model.DeleteObjectRequest;
import software.amazon.awssdk.services.s3.model.HeadObjectRequest;
import software.amazon.awssdk.services.s3.model.HeadObjectResponse;
import software.amazon.awssdk.services.s3.model.ListObjectsV2Request;
import software.amazon.awssdk.services.s3.model.ListObjectsV2Response;
import software.amazon.awssdk.services.s3.model.NoSuchKeyException;
import software.amazon.awssdk.services.s3.model.PutObjectRequest;
import software.amazon.awssdk.services.s3.model.S3Exception;
import software.amazon.awssdk.services.s3.model.S3Object;

import java.time.Instant;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * FM S3 operation seam (file management domain P1 batch): list/head/copy/delete/put/exists.
 *
 * <p>Production implementation wraps the cached awssdk S3Client from StorageProfiles (one client
 * per storage profile). Tests swap in an in-memory fake. S3 errors map to ApiException:
 * 404-class -> NOT_FOUND, everything else -> EXTERNAL(502) with the S3 message.
 */
public interface FmStore {

    /** One listed object (S3 ListObjectsV2 content entry; contentType is NOT part of list results). */
    record FmListEntry(String key, long size, Instant lastModified, String etag, String storageClass) {
    }

    /** One HEAD result (FM-02 metadata panel source). */
    record FmHead(String key, long size, String contentType, Instant lastModified, String etag,
                  String storageClass, Map<String, String> metadata) {
    }

    /** One list page: contents + common prefixes (delimiter hierarchy) + continuation token. */
    record FmListPage(List<FmListEntry> contents, List<String> commonPrefixes,
                      String nextContinuationToken, boolean truncated) {
    }

    /** List objects under prefix; delimiter null = flat, "/" = hierarchy (common prefixes). */
    FmListPage list(String bucket, String prefix, String delimiter, String continuationToken, int maxKeys);

    /** HEAD object; returns null when the object does not exist. */
    FmHead head(String bucket, String key);

    boolean exists(String bucket, String key);

    /** Server-side copy (no bytes transit the server). */
    void copy(String bucket, String sourceKey, String destinationKey);

    void delete(String bucket, String key);

    void put(String bucket, String key, byte[] content, String contentType);

    /** awssdk-backed implementation over one storage profile's cached S3Client. */
    static FmStore of(S3Client client) {
        return new FmStoreS3(client);
    }
}

/** awssdk FmStore implementation; S3 faults mapped to ApiException (404 -> NOT_FOUND, else 502). */
final class FmStoreS3 implements FmStore {

    private final S3Client client;

    FmStoreS3(S3Client client) {
        this.client = client;
    }

    @Override
    public FmListPage list(String bucket, String prefix, String delimiter, String continuationToken, int maxKeys) {
        try {
            var b = ListObjectsV2Request.builder().bucket(bucket).prefix(prefix).maxKeys(maxKeys);
            if (delimiter != null && !delimiter.isEmpty()) {
                b.delimiter(delimiter);
            }
            if (continuationToken != null && !continuationToken.isEmpty()) {
                b.continuationToken(continuationToken);
            }
            ListObjectsV2Response r = client.listObjectsV2(b.build());
            List<FmListEntry> contents = r.contents().stream()
                    .map(FmStoreS3::toEntry)
                    .toList();
            List<String> prefixes = r.commonPrefixes() == null ? List.of()
                    : r.commonPrefixes().stream().map(software.amazon.awssdk.services.s3.model.CommonPrefix::prefix).toList();
            return new FmListPage(contents, prefixes, r.nextContinuationToken(), r.isTruncated());
        } catch (S3Exception e) {
            throw map(e, "list");
        }
    }

    @Override
    public FmHead head(String bucket, String key) {
        try {
            HeadObjectResponse r = client.headObject(HeadObjectRequest.builder().bucket(bucket).key(key).build());
            Map<String, String> metadata = new LinkedHashMap<>();
            if (r.metadata() != null) {
                metadata.putAll(r.metadata());
            }
            return new FmHead(key, r.contentLength() == null ? 0 : r.contentLength(),
                    r.contentType(), r.lastModified(), r.eTag(), r.storageClassAsString(), metadata);
        } catch (NoSuchKeyException e) {
            return null;
        } catch (S3Exception e) {
            if (e.statusCode() == 404) {
                return null;
            }
            throw map(e, "head");
        }
    }

    @Override
    public boolean exists(String bucket, String key) {
        return head(bucket, key) != null;
    }

    @Override
    public void copy(String bucket, String sourceKey, String destinationKey) {
        try {
            client.copyObject(CopyObjectRequest.builder()
                    .bucket(bucket)
                    .sourceBucket(bucket)
                    .sourceKey(sourceKey)
                    .destinationKey(destinationKey)
                    .build());
        } catch (S3Exception e) {
            throw map(e, "copy");
        }
    }

    @Override
    public void delete(String bucket, String key) {
        try {
            client.deleteObject(DeleteObjectRequest.builder().bucket(bucket).key(key).build());
        } catch (S3Exception e) {
            throw map(e, "delete");
        }
    }

    @Override
    public void put(String bucket, String key, byte[] content, String contentType) {
        try {
            client.putObject(PutObjectRequest.builder()
                            .bucket(bucket).key(key)
                            .contentType(contentType == null || contentType.isBlank() ? "application/octet-stream" : contentType)
                            .build(),
                    RequestBody.fromBytes(content));
        } catch (S3Exception e) {
            throw map(e, "put");
        }
    }

    private static FmListEntry toEntry(S3Object o) {
        return new FmListEntry(o.key(), o.size() == null ? 0 : o.size(), o.lastModified(), o.eTag(), o.storageClassAsString());
    }

    private static RuntimeException map(S3Exception e, String op) {
        int status = e.statusCode();
        String s3Message = e.awsErrorDetails() == null ? "" : String.valueOf(e.awsErrorDetails().errorMessage());
        String detail = "S3 " + op + " failed (status=" + status + "): " + s3Message;
        if (status == 404) {
            return com.bb_docs.hermitix.server.api.http.ApiException.notFound(detail);
        }
        return com.bb_docs.hermitix.server.api.http.ApiException.internal(detail);
    }
}
