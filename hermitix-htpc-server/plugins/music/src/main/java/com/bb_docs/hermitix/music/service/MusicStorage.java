package com.bb_docs.hermitix.music.service;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import software.amazon.awssdk.auth.credentials.AwsBasicCredentials;
import software.amazon.awssdk.auth.credentials.StaticCredentialsProvider;
import software.amazon.awssdk.core.ResponseInputStream;
import software.amazon.awssdk.regions.Region;
import software.amazon.awssdk.services.s3.S3Client;
import software.amazon.awssdk.services.s3.model.DeleteObjectRequest;
import software.amazon.awssdk.services.s3.model.GetObjectRequest;
import software.amazon.awssdk.services.s3.model.GetObjectResponse;
import software.amazon.awssdk.services.s3.model.HeadObjectRequest;
import software.amazon.awssdk.services.s3.model.HeadObjectResponse;
import software.amazon.awssdk.services.s3.model.ListObjectsV2Request;
import software.amazon.awssdk.services.s3.model.NoSuchBucketException;
import software.amazon.awssdk.services.s3.model.ListObjectsV2Response;
import software.amazon.awssdk.services.s3.model.S3Object;
import software.amazon.awssdk.services.s3.presigner.S3Presigner;
import software.amazon.awssdk.services.s3.presigner.model.GetObjectPresignRequest;
import software.amazon.awssdk.services.s3.presigner.model.PresignedGetObjectRequest;

import java.net.URI;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;

/**
 * music 对象存储访问：listKeys（扫描列举）+ presign（播放直链）。
 * 构建失败降级：degraded=true 继续启动（/health 报 degraded 指标），存储方法抛 IllegalStateException。
 */
public final class MusicStorage {

    private static final Logger LOG = LoggerFactory.getLogger(MusicStorage.class);

    private final MusicConfig cfg;
    private final S3Client client;
    private final S3Presigner presigner;
    private final boolean degraded;

    public MusicStorage(MusicConfig cfg) {
        this.cfg = cfg;
        this.degraded = false;
        this.client = buildClient();
        this.presigner = buildPresigner();
        ensureBucket();
    }

    /** 降级构造：存储不可用时不阻断宿主启动（对齐 media 惯例） */
    private MusicStorage(MusicConfig cfg, boolean degraded) {
        this.cfg = cfg;
        this.degraded = true;
        this.client = null;
        this.presigner = null;
    }

    public static MusicStorage degraded(MusicConfig cfg) {
        return new MusicStorage(cfg, true);
    }

    private S3Client buildClient() {
        return S3Client.builder()
                .endpointOverride(URI.create(cfg.s3Endpoint()))
                .region(Region.of(cfg.s3Region()))
                .credentialsProvider(StaticCredentialsProvider.create(
                        AwsBasicCredentials.create(cfg.s3AccessKey(), cfg.s3SecretKey())))
                .serviceConfiguration(software.amazon.awssdk.services.s3.S3Configuration.builder()
                        .pathStyleAccessEnabled(cfg.s3PathStyle())
                        .build())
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

    /** 列举前缀下对象（最多 limit 个；分页拉取直到取满或扫完） */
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

    /**
     * MUS-15：读对象原始字节（sidecar .lrc 歌词捡取用）。对象不存在/存储不可用 → 抛 RuntimeException，
     * 由调用方（扫描）降级跳过——绝不因单个 sidecar 失败阻断曲目入库。
     */
    public byte[] read(String key) {
        ensureAvailable();
        GetObjectRequest get = GetObjectRequest.builder()
                .bucket(cfg.s3Bucket())
                .key(key)
                .build();
        return client.getObjectAsBytes(get).asByteArray();
    }

    /** 对象大小（headObject）：探测失败返回 -1；音频代理（audioProxy）尺寸预检用（对齐 media 先例）。 */
    public long size(String key) {
        ensureAvailable();
        try {
            HeadObjectResponse h = client.headObject(HeadObjectRequest.builder()
                    .bucket(cfg.s3Bucket()).key(key).build());
            return h.contentLength() == null ? -1L : h.contentLength();
        } catch (RuntimeException probeFailure) {
            return -1L;
        }
    }

    /**
     * 打开一个带 Range 的对象读取流（对齐 media StorageService.openRange 先例）。
     *
     * @param range HTTP Range 头原文，如 "bytes=0-1023"；可为 null（全量）
     * @return 输入流（含 S3 响应元数据），调用方负责关闭
     */
    public ResponseInputStream<GetObjectResponse> openRange(String key, String range) {
        ensureAvailable();
        GetObjectRequest.Builder b = GetObjectRequest.builder().bucket(cfg.s3Bucket()).key(key);
        if (range != null && !range.isBlank()) {
            b.range(range);
        }
        return client.getObject(b.build());
    }

    /** 端点层（音频代理）用：读取对象（可带 Range）为字节数组；读完即关，不泄漏 S3 响应流；有界读（超 128MB 上限即 413）。 */
    public byte[] readRange(String key, String rangeHeader) throws java.io.IOException {
        try (var in = openRange(key, rangeHeader)) {
            return com.bb_docs.hermitix.server.api.http.BodyReads.readAllBytes(in);
        }
    }

    /**
     * 第292轮：对象 purge（deleteTrack 随行；media deleteMedia purge 分支同口径先例）。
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

    /** 播放直链：预签名 GET（客户端可对 S3 发 Range 请求获得 206） */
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

    /** 确保音乐桶存在（不存在则创建；已存在/失败均不阻断启动）。 */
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
                LOG.info("music bucket created: {}", cfg.s3Bucket());
            } catch (software.amazon.awssdk.services.s3.model.BucketAlreadyOwnedByYouException ignored) {
                // 并发创建竞态：桶已归本账号，直接使用
            } catch (RuntimeException createFailure) {
                LOG.warn("music bucket 创建失败（扫描时将重试报错）: {}", String.valueOf(createFailure.getMessage()));
            }
        } catch (RuntimeException probeFailure) {
            LOG.warn("music bucket 探测失败（扫描时将重试报错）: {}", String.valueOf(probeFailure.getMessage()));
        }
    }

    /** 第253轮：上传对象（控制台上传音乐文件的出口；此前音乐域只有 listKeys/presign，
     *  用户无法从页面上传，只能预置文件到 S3 再扫描）。 */
    public void put(String key, byte[] content, String contentType) {
        if (degraded || client == null) {
            throw new IllegalStateException("对象存储不可用，无法上传");
        }
        client.putObject(b -> b.bucket(cfg.s3Bucket()).key(key)
                        .contentType(contentType == null || contentType.isBlank() ? "application/octet-stream" : contentType),
                software.amazon.awssdk.core.sync.RequestBody.fromBytes(content));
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
        LOG.debug("music storage closed (degraded={})", degraded);
    }
}
