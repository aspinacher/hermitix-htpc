package com.bb_docs.hermitix.vision.service;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import software.amazon.awssdk.core.sync.RequestBody;
import software.amazon.awssdk.auth.credentials.AwsBasicCredentials;
import software.amazon.awssdk.auth.credentials.StaticCredentialsProvider;
import software.amazon.awssdk.regions.Region;
import software.amazon.awssdk.services.s3.S3Client;
import software.amazon.awssdk.services.s3.model.CopyObjectRequest;
import software.amazon.awssdk.services.s3.model.DeleteObjectRequest;
import software.amazon.awssdk.services.s3.model.GetObjectRequest;
import software.amazon.awssdk.services.s3.model.ListObjectsV2Request;
import software.amazon.awssdk.services.s3.model.ListObjectsV2Response;
import software.amazon.awssdk.services.s3.model.NoSuchBucketException;
import software.amazon.awssdk.services.s3.model.PutObjectRequest;

import software.amazon.awssdk.services.s3.model.S3Object;
import software.amazon.awssdk.services.s3.presigner.S3Presigner;
import software.amazon.awssdk.services.s3.presigner.model.GetObjectPresignRequest;
import software.amazon.awssdk.services.s3.presigner.model.PresignedGetObjectRequest;

import java.net.URI;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;

/** vision 对象存储：listKeys + 预签名直链（模式同 music MusicStorage，含 ensureBucket）。 */
public final class VisionStorage {

    private static final Logger LOG = LoggerFactory.getLogger(VisionStorage.class);

    private final VisionConfig cfg;
    private final S3Client client;
    private final S3Presigner presigner;
    private final boolean degraded;

    public VisionStorage(VisionConfig cfg) {
        this.cfg = cfg;
        this.degraded = false;
        this.client = buildClient();
        this.presigner = buildPresigner();
        ensureBucket();
    }

    private VisionStorage(VisionConfig cfg, boolean degraded) {
        this.cfg = cfg;
        this.degraded = true;
        this.client = null;
        this.presigner = null;
    }

    public static VisionStorage degraded(VisionConfig cfg) {
        return new VisionStorage(cfg, true);
    }

    private S3Client buildClient() {
        return S3Client.builder()
                .endpointOverride(URI.create(cfg.s3Endpoint()))
                .region(Region.of(cfg.s3Region()))
                .credentialsProvider(StaticCredentialsProvider.create(
                        AwsBasicCredentials.create(cfg.s3AccessKey(), cfg.s3SecretKey())))
                .forcePathStyle(cfg.s3PathStyle())
                .build();
    }

    private S3Presigner buildPresigner() {
        return S3Presigner.builder()
                .serviceConfiguration(software.amazon.awssdk.services.s3.S3Configuration.builder()
                        .pathStyleAccessEnabled(cfg.s3PathStyle())
                        .build())
                .endpointOverride(URI.create(cfg.s3PublicEndpoint()))
                .region(Region.of(cfg.s3Region()))
                .credentialsProvider(StaticCredentialsProvider.create(
                        AwsBasicCredentials.create(cfg.s3AccessKey(), cfg.s3SecretKey())))
                .build();
    }

    public boolean isDegraded() {
        return degraded;
    }

    private void ensureAvailable() {
        if (degraded) {
            throw new IllegalStateException("对象存储不可用（degraded 模式）");
        }
    }

    /** 确保桶存在（不存在则创建；失败不阻断启动）。 */
    private void ensureBucket() {
        try {
            client.headBucket(software.amazon.awssdk.services.s3.model.HeadBucketRequest.builder()
                    .bucket(cfg.s3Bucket())
                    .build());
        } catch (NoSuchBucketException absent) {
            try {
                client.createBucket(software.amazon.awssdk.services.s3.model.CreateBucketRequest.builder()
                        .bucket(cfg.s3Bucket())
                        .build());
                LOG.info("vision bucket created: {}", cfg.s3Bucket());
            } catch (software.amazon.awssdk.services.s3.model.BucketAlreadyOwnedByYouException ignored) {
                // 并发创建竞态
            } catch (RuntimeException createFailure) {
                LOG.warn("vision bucket 创建失败（扫描时将重试报错）: {}", String.valueOf(createFailure.getMessage()));
            }
        } catch (RuntimeException probeFailure) {
            LOG.warn("vision bucket 探测失败（扫描时将重试报错）: {}", String.valueOf(probeFailure.getMessage()));
        }
    }

    public List<S3Object> listKeys(String prefix, int limit) {
        ensureAvailable();
        List<S3Object> out = new ArrayList<>();
        String token = null;
        do {
            ListObjectsV2Request.Builder rb = ListObjectsV2Request.builder()
                    .bucket(cfg.s3Bucket())
                    .prefix(prefix)
                    .maxKeys(Math.min(1000, Math.max(1, limit - out.size())));
            if (token != null) {
                rb.continuationToken(token);
            }
            ListObjectsV2Response page = client.listObjectsV2(rb.build());
            out.addAll(page.contents());
            token = page.isTruncated() ? page.nextContinuationToken() : null;
        } while (token != null && out.size() < limit);
        if (out.size() > limit) {
            return new ArrayList<>(out.subList(0, limit));
        }
        return out;
    }

    /** 服务端读取对象内容（EXIF 解析用）：调用方负责关闭流。 */
    public java.io.InputStream readContent(String key) {
        ensureAvailable();
        return client.getObject(GetObjectRequest.builder()
                .bucket(cfg.s3Bucket())
                .key(key)
                .build());
    }

    /** 服务端写回对象（VI-12 格式转换派生图） */
    public void put(String key, byte[] bytes, String contentType) {
        ensureAvailable();
        client.putObject(PutObjectRequest.builder()
                        .bucket(cfg.s3Bucket())
                        .key(key)
                        .contentType(contentType)
                        .build(),
                RequestBody.fromBytes(bytes));
    }


    /** v2 物理联动：对象迁移（copy+delete；幂等——已存在目标则覆盖） */
    public void move(String fromKey, String toKey) {
        ensureAvailable();
        client.copyObject(CopyObjectRequest.builder()
                .sourceBucket(cfg.s3Bucket()).sourceKey(fromKey)
                .destinationBucket(cfg.s3Bucket()).destinationKey(toKey)
                .build());
        client.deleteObject(DeleteObjectRequest.builder().bucket(cfg.s3Bucket()).key(fromKey).build());
    }

    /** v2：删除单个对象（幂等） */
    public void deleteObject(String key) {
        ensureAvailable();
        client.deleteObject(DeleteObjectRequest.builder().bucket(cfg.s3Bucket()).key(key).build());
    }

    /** v2：删除前缀下全部对象（分页；删库 deleteFiles=true 用） */
    public void deletePrefix(String prefix) {
        ensureAvailable();
        String token = null;
        do {
            ListObjectsV2Response page = client.listObjectsV2(ListObjectsV2Request.builder()
                    .bucket(cfg.s3Bucket())
                    .prefix(prefix)
                    .maxKeys(1000)
                    .continuationToken(token)
                    .build());
            for (S3Object o : page.contents()) {
                client.deleteObject(DeleteObjectRequest.builder().bucket(cfg.s3Bucket()).key(o.key()).build());
            }
            token = page.isTruncated() ? page.nextContinuationToken() : null;
        } while (token != null);
    }

    /** v2：确保目录存在（.keep 哨兵；S3 无空目录概念） */
    public void ensureDir(String dirPrefix) {
        ensureAvailable();
        String sentinel = dirPrefix.endsWith("/") ? dirPrefix + ".keep" : dirPrefix + "/.keep";
        client.putObject(PutObjectRequest.builder()
                        .bucket(cfg.s3Bucket())
                        .key(sentinel)
                        .contentType("application/x-hermitix-keep")
                        .build(),
                RequestBody.fromBytes(new byte[0]));
    }

    public PresignedGetObjectRequest presign(String key) {
        ensureAvailable();
        GetObjectRequest get = GetObjectRequest.builder()
                .bucket(cfg.s3Bucket())
                .key(key)
                .build();
        return presigner.presignGetObject(GetObjectPresignRequest.builder()
                .signatureDuration(Duration.ofSeconds(cfg.s3PresignTtl()))
                .getObjectRequest(get)
                .build());
    }

    public void close() {
        try {
            if (client != null) {
                client.close();
            }
        } catch (RuntimeException ignored) {
            // 停机清理失败不影响宿主
        }
        try {
            if (presigner != null) {
                presigner.close();
            }
        } catch (RuntimeException ignored) {
            // 同上
        }
        LOG.debug("vision storage closed (degraded={})", degraded);
    }
}
