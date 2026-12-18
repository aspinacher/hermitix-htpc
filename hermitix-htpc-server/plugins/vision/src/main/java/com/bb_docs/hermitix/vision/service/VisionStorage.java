package com.bb_docs.hermitix.vision.service;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.spi.StorageProfiles;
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

/**
 * vision 对象存储：listKeys + 预签名直链（模式同 music MusicStorage，含 ensureBucket）。
 *
 * <p>第294轮：兼相册绑定路由的 profile 感知入口（{@link #ioFor(String)}）——未绑定=本实例
 * （全局默认，现行为不变）；绑定=经 storage-plugin SPI 解析的 {@link ProfileVisionObjectIO}
 * （S3 profile=该 profile 的 S3 客户端；LOCAL profile=本地 FS 闸口，键纪律同该客户端）。
 */
public final class VisionStorage implements VisionObjectIO {

    private static final Logger LOG = LoggerFactory.getLogger(VisionStorage.class);

    /** 第294轮：SPI 回调 pluginId（storage 侧域解析键；profileId 非空时仅作解析上下文）。 */
    private static final String DEFAULT_SPI_PLUGIN_ID = "vision-plugin";

    private final VisionConfig cfg;
    private final S3Client client;
    private final S3Presigner presigner;
    private final boolean degraded;
    /** 第294轮：storage-plugin SPI（可空=storage-plugin 缺席；此时绑定 I/O 显式报错，不静默回落）。 */
    private final StorageProfiles storageProfiles;
    private final String spiPluginId;

    public VisionStorage(VisionConfig cfg) {
        this(cfg, null, DEFAULT_SPI_PLUGIN_ID);
    }

    /** 第294轮：带 storage-plugin SPI 的构造（绑定路由用；SPI 可空）。 */
    public VisionStorage(VisionConfig cfg, StorageProfiles storageProfiles) {
        this(cfg, storageProfiles, DEFAULT_SPI_PLUGIN_ID);
    }

    private VisionStorage(VisionConfig cfg, StorageProfiles storageProfiles, String spiPluginId) {
        this.cfg = cfg;
        this.storageProfiles = storageProfiles;
        this.spiPluginId = spiPluginId;
        this.degraded = false;
        this.client = buildClient();
        this.presigner = buildPresigner();
        ensureBucket();
    }

    private VisionStorage(VisionConfig cfg, StorageProfiles storageProfiles, boolean degraded) {
        this.cfg = cfg;
        this.storageProfiles = storageProfiles;
        this.spiPluginId = DEFAULT_SPI_PLUGIN_ID;
        this.degraded = true;
        this.client = null;
        this.presigner = null;
    }

    public static VisionStorage degraded(VisionConfig cfg) {
        return degraded(cfg, null);
    }

    /** 第294轮：降级实例 + SPI——全局客户端不可用，但绑定路由在 SPI 可用时仍工作。 */
    public static VisionStorage degraded(VisionConfig cfg, StorageProfiles storageProfiles) {
        return new VisionStorage(cfg, storageProfiles, true);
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

    /**
     * 第294轮：profile 感知入口（绑定路由分发）。空/null=全局默认（本实例，现行为不变）；
     * 非空=经 storage-plugin SPI 解析绑定闸口。解析失败（SPI 缺席/配置不存在）抛 EXTERNAL——
     * 不静默回落全局（避免写读错位置）。
     */
    public VisionObjectIO ioFor(String profileId) {
        if (profileId == null || profileId.isBlank()) {
            return this;
        }
        if (storageProfiles == null) {
            throw new ApiException(ErrorCode.EXTERNAL,
                    "存储配置服务不可用（storage-plugin 未装配），无法路由绑定存储: " + profileId);
        }
        String id = profileId.trim();
        try {
            return new ProfileVisionObjectIO(storageProfiles.access(spiPluginId, id));
        } catch (RuntimeException failure) {
            throw new ApiException(ErrorCode.EXTERNAL,
                    "绑定存储不可用: " + id + "（" + failure.getMessage() + "）");
        }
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

    /** 第294轮（VisionObjectIO 缝）：全局默认直链=presign（显式 TTL；≤0 回落 s3.presign-ttl-seconds 配置）。 */
    @Override
    public String presignGetUrl(String key, long ttlSeconds) {
        ensureAvailable();
        GetObjectRequest get = GetObjectRequest.builder()
                .bucket(cfg.s3Bucket())
                .key(key)
                .build();
        long ttl = ttlSeconds > 0 ? ttlSeconds : cfg.s3PresignTtl();
        return presigner.presignGetObject(GetObjectPresignRequest.builder()
                .signatureDuration(Duration.ofSeconds(ttl))
                .getObjectRequest(get)
                .build()).url().toString();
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
