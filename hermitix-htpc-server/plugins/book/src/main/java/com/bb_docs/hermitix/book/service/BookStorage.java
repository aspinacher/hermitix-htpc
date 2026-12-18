package com.bb_docs.hermitix.book.service;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import software.amazon.awssdk.auth.credentials.AwsBasicCredentials;
import software.amazon.awssdk.auth.credentials.StaticCredentialsProvider;
import software.amazon.awssdk.core.sync.RequestBody;
import software.amazon.awssdk.regions.Region;
import software.amazon.awssdk.services.s3.S3Client;
import software.amazon.awssdk.services.s3.model.DeleteObjectRequest;
import software.amazon.awssdk.services.s3.model.GetObjectRequest;
import software.amazon.awssdk.services.s3.model.NoSuchBucketException;
import software.amazon.awssdk.services.s3.model.PutObjectRequest;
import software.amazon.awssdk.services.s3.presigner.S3Presigner;
import software.amazon.awssdk.services.s3.presigner.model.GetObjectPresignRequest;
import software.amazon.awssdk.services.s3.presigner.model.PresignedGetObjectRequest;

import java.net.URI;
import java.time.Duration;

/** book 对象存储：putObject（上传入库）+ 预签名直链（阅读）；模式同 music/vision，含 ensureBucket。 */
public final class BookStorage {

    private static final Logger LOG = LoggerFactory.getLogger(BookStorage.class);

    private final BookConfig cfg;
    private final S3Client client;
    private final S3Presigner presigner;
    private final S3Presigner internalPresigner;
    private final boolean degraded;

    public BookStorage(BookConfig cfg) {
        this.cfg = cfg;
        this.degraded = false;
        this.client = buildClient();
        this.presigner = buildPresigner();
        this.internalPresigner = buildInternalPresigner();
        ensureBucket();
    }

    private BookStorage(BookConfig cfg, boolean degraded) {
        this.cfg = cfg;
        this.degraded = true;
        this.client = null;
        this.presigner = null;
        this.internalPresigner = null;
    }

    public static BookStorage degraded(BookConfig cfg) {
        return new BookStorage(cfg, true);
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

    /** 客户端可达预签名器（阅读直链；media StorageService 同口径）。 */
    private S3Presigner buildPresigner() {
        return buildPresigner(cfg.s3PublicEndpoint());
    }

    /** 内网预签名器（服务端自用，如 BOO-21 ffprobe 探测输入；走 s3.endpoint 容器内地址）。 */
    private S3Presigner buildInternalPresigner() {
        return buildPresigner(cfg.s3Endpoint());
    }

    private S3Presigner buildPresigner(String endpointOverride) {
        return S3Presigner.builder()
                .serviceConfiguration(software.amazon.awssdk.services.s3.S3Configuration.builder()
                        .pathStyleAccessEnabled(cfg.s3PathStyle())
                        .build())
                .endpointOverride(URI.create(endpointOverride))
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
                LOG.info("book bucket created: {}", cfg.s3Bucket());
            } catch (software.amazon.awssdk.services.s3.model.BucketAlreadyOwnedByYouException ignored) {
                // 并发创建竞态
            } catch (RuntimeException createFailure) {
                LOG.warn("book bucket 创建失败（上传时将重试报错）: {}", String.valueOf(createFailure.getMessage()));
            }
        } catch (RuntimeException probeFailure) {
            LOG.warn("book bucket 探测失败（上传时将重试报错）: {}", String.valueOf(probeFailure.getMessage()));
        }
    }

    /** 上传书本文件（BK-1）：覆盖语义由调用方幂等控制（object_key 唯一）。 */
    public void put(String key, byte[] content, String contentType) {
        ensureAvailable();
        client.putObject(PutObjectRequest.builder()
                        .bucket(cfg.s3Bucket())
                        .key(key)
                        .contentType(contentType)
                        .build(),
                RequestBody.fromBytes(content));
    }

    /** 读书本原文字节（2026-12-15：/api/books/{id}/content 服务端转发用——浏览器对 presign 直链无 CORS 放行，epub.js 的 XHR 取不到）。 */
    public byte[] get(String key) {
        ensureAvailable();
        return client.getObjectAsBytes(GetObjectRequest.builder()
                        .bucket(cfg.s3Bucket())
                        .key(key)
                        .build())
                .asByteArray();
    }

    /**
     * 第292轮：对象 purge（deleteBook 随行；media deleteMedia purge 分支同口径先例）。
     * S3 DELETE 幂等语义：对象不存在（404/NoSuchKey）= 删除成功（幂等容忍）；
     * 其余存储异常上抛——端点层以告警日志 + 响应字段披露，不阻断 DB 删除（禁静默）。
     */
    public void delete(String key) {
        ensureAvailable();
        try {
            client.deleteObject(DeleteObjectRequest.builder()
                            .bucket(cfg.s3Bucket())
                            .key(key)
                            .build());
        } catch (software.amazon.awssdk.services.s3.model.S3Exception notFound) {
            if (notFound.statusCode() != 404) {
                throw notFound;
            }
            // 幂等容忍：对象已不在 = 删除成功（S3 DELETE 规范幂等；404 仅非规范网关会返回）
        }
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

    /**
     * 服务端自用内网预签名直链（BOO-21 ffprobe 探测输入；media StorageService.presignGetInternal
     * 同口径——ffprobe 在服务端进程内执行，不得走对外 endpoint）。
     */
    public String presignGetInternal(String key, long ttlSeconds) {
        ensureAvailable();
        GetObjectRequest get = GetObjectRequest.builder()
                .bucket(cfg.s3Bucket())
                .key(key)
                .build();
        PresignedGetObjectRequest pre = internalPresigner.presignGetObject(GetObjectPresignRequest.builder()
                .signatureDuration(Duration.ofSeconds(ttlSeconds))
                .getObjectRequest(get)
                .build());
        return pre.url().toString();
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
        try {
            if (internalPresigner != null) {
                internalPresigner.close();
            }
        } catch (RuntimeException ignored) {
            // 同上
        }
        LOG.debug("book storage closed (degraded={})", degraded);
    }
}
