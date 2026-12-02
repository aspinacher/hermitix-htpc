package com.bb_docs.hermitix.media.service;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import software.amazon.awssdk.auth.credentials.AwsBasicCredentials;
import software.amazon.awssdk.auth.credentials.StaticCredentialsProvider;
import software.amazon.awssdk.core.ResponseInputStream;
import software.amazon.awssdk.core.sync.RequestBody;
import software.amazon.awssdk.regions.Region;
import software.amazon.awssdk.services.s3.S3Client;
import software.amazon.awssdk.services.s3.S3Configuration;
import software.amazon.awssdk.services.s3.model.CreateBucketRequest;
import software.amazon.awssdk.services.s3.model.DeleteObjectRequest;
import software.amazon.awssdk.services.s3.model.GetObjectRequest;
import software.amazon.awssdk.services.s3.model.GetObjectResponse;
import software.amazon.awssdk.services.s3.model.HeadBucketRequest;
import software.amazon.awssdk.services.s3.model.HeadObjectRequest;
import software.amazon.awssdk.services.s3.model.HeadObjectResponse;
import software.amazon.awssdk.services.s3.model.ListObjectsV2Request;
import software.amazon.awssdk.services.s3.model.ListObjectsV2Response;
import software.amazon.awssdk.services.s3.model.NoSuchKeyException;
import software.amazon.awssdk.services.s3.model.PutObjectRequest;
import software.amazon.awssdk.services.s3.model.S3Exception;
import software.amazon.awssdk.services.s3.model.S3Object;
import software.amazon.awssdk.services.s3.presigner.S3Presigner;
import software.amazon.awssdk.services.s3.presigner.model.GetObjectPresignRequest;
import software.amazon.awssdk.services.s3.presigner.model.PresignedGetObjectRequest;
import software.amazon.awssdk.services.s3.presigner.model.PresignedPutObjectRequest;
import software.amazon.awssdk.services.s3.presigner.model.PutObjectPresignRequest;

import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.net.URI;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;

/**
 * 对象存储服务：预签名直链 + 存在性探测 + Range 流式读取 + 产物上传。
 * 服务端不扛视频流量，播放默认走预签名 URL 直连对象存储。
 *
 * <p>M-6 修复：预签名器固定使用 s3.public-endpoint（客户端可达端点）；配置缺失或与
 * s3.endpoint 一致时输出 WARN（预签名 URL 会把端点写进签名，容器内 localhost 直链客户端不可达）。
 */
public class StorageService implements MediaStorage, AutoCloseable {

    private static final Logger log = LoggerFactory.getLogger(StorageService.class);

    private final MediaPluginConfig cfg;
    private final S3Client s3;
    private final S3Presigner presigner;
    private final S3Presigner internalPresigner;

    /** 运行期构造（启动 ensureBucket） */
    public StorageService(MediaPluginConfig cfg) {
        this(cfg, true);
    }

    /** 测试可用构造：skipBootstrap=true 时不探测/不建桶 */
    public StorageService(MediaPluginConfig cfg, boolean skipBootstrap) {
        this.cfg = cfg;
        this.s3 = buildClient();
        this.presigner = buildPresigner();
        this.internalPresigner = buildInternalPresigner();
        warnPublicEndpointOnce();
        if (!skipBootstrap) {
            ensureBucket();
        }
    }

    /**
     * M-6：启动校验 public-endpoint 可达性配置。
     * 缺失或与内部 endpoint 一致时 WARN，并明确预签名直链使用的端点（不阻断启动）。
     */
    private void warnPublicEndpointOnce() {
        if (!cfg.s3PublicEndpointConfigured()) {
            log.warn("s3.public-endpoint 未配置（M-6）：预签名直链回落 s3.endpoint={}；"
                    + "若客户端不能直连该地址（容器内 localhost / 反代后内网地址），预签名直链将不可达，"
                    + "请显式配置 s3.public-endpoint", cfg.s3Endpoint());
            return;
        }
        if (cfg.s3PublicEndpoint().equalsIgnoreCase(cfg.s3Endpoint())) {
            log.warn("s3.public-endpoint 与 s3.endpoint 相同（{}）：容器化部署时预签名直链可能不可达",
                    cfg.s3PublicEndpoint());
        }
    }

    private void ensureBucket() {
        try {
            s3.headBucket(HeadBucketRequest.builder().bucket(bucket()).build());
            log.info("对象存储桶就绪 bucket={}", bucket());
        } catch (S3Exception e) {
            if (e.statusCode() != 404) {
                log.warn("对象存储不可用（不影响服务启动）endpoint={} : {}", cfg.s3Endpoint(), e.getMessage());
                return;
            }
            try {
                s3.createBucket(CreateBucketRequest.builder().bucket(bucket()).build());
                log.info("已自动创建对象存储桶 bucket={}", bucket());
            } catch (Exception createError) {
                log.warn("创建桶失败 bucket={} : {}", bucket(), createError.toString());
            }
        } catch (Exception e) {
            log.warn("对象存储不可用（不影响服务启动）endpoint={} : {}", cfg.s3Endpoint(), e.toString());
        }
    }

    private AwsBasicCredentials credentials() {
        return AwsBasicCredentials.create(cfg.s3AccessKey(), cfg.s3SecretKey());
    }

    private S3Client buildClient() {
        return S3Client.builder()
                .endpointOverride(URI.create(cfg.s3Endpoint()))
                .region(Region.of(cfg.s3Region()))
                .credentialsProvider(StaticCredentialsProvider.create(credentials()))
                .serviceConfiguration(S3Configuration.builder()
                        .pathStyleAccessEnabled(cfg.s3PathStyle())
                        .build())
                .build();
    }

    /**
     * 预签名器：面向**客户端**，故使用 s3.public-endpoint（缺省回落 s3.endpoint）。
     * 预签名 URL 会把端点写进签名，客户端拿到的地址必须对它可达。
     */
    private S3Presigner buildPresigner() {
        return buildPresigner(cfg.s3PublicEndpoint());
    }

    /** 内网预签名器（服务端自用，如 ffmpeg 转码输入；走 s3.endpoint 容器内地址） */
    private S3Presigner buildInternalPresigner() {
        return buildPresigner(cfg.s3Endpoint());
    }

    private S3Presigner buildPresigner(String endpointOverride) {
        return S3Presigner.builder()
                .endpointOverride(URI.create(endpointOverride))
                .region(Region.of(cfg.s3Region()))
                .credentialsProvider(StaticCredentialsProvider.create(credentials()))
                .serviceConfiguration(S3Configuration.builder()
                        .pathStyleAccessEnabled(cfg.s3PathStyle())
                        .build())
                .build();
    }

    public String bucket() { return cfg.s3Bucket(); }

    /** 服务端自用 endpoint（健康探针/日志） */
    public String endpoint() { return cfg.s3Endpoint(); }

    /** 客户端可达 endpoint（预签名） */
    public String publicEndpoint() { return cfg.s3PublicEndpoint(); }

    /** 生成播放直链（客户端凭此直连对象存储，服务端不中转流量） */
    public String presignGet(String key, long ttlSeconds) {
        GetObjectRequest get = GetObjectRequest.builder().bucket(bucket()).key(key).build();
        PresignedGetObjectRequest pre = presigner.presignGetObject(GetObjectPresignRequest.builder()
                .signatureDuration(Duration.ofSeconds(ttlSeconds))
                .getObjectRequest(get)
                .build());
        return pre.url().toString();
    }

    /** 默认 TTL 的播放直链 */
    public String presignGet(String key) {
        return presignGet(key, cfg.s3PresignTtl());
    }

    /** SE-9：服务端自用的内网预签名直链（ffmpeg 在容器内执行，必须走 s3.endpoint 而非 public-endpoint） */
    public String presignGetInternal(String key, long ttlSeconds) {
        GetObjectRequest get = GetObjectRequest.builder().bucket(bucket()).key(key).build();
        PresignedGetObjectRequest pre = internalPresigner.presignGetObject(GetObjectPresignRequest.builder()
                .signatureDuration(Duration.ofSeconds(ttlSeconds))
                .getObjectRequest(get)
                .build());
        return pre.url().toString();
    }

    /** EN/SE-7 兜底：服务端中转上传（rustfs 预签名 PUT 受限时的可用路径）。 */
    public void put(String key, byte[] content, String contentType) {
        try {
            s3.putObject(PutObjectRequest.builder().bucket(bucket()).key(key)
                            .contentType(contentType == null || contentType.isBlank() ? "application/octet-stream" : contentType)
                            .build(),
                    RequestBody.fromBytes(content));
        } catch (Exception e) {
            log.error("putObject 失败 key={} : {}", key, e.toString(), e);
            throw new RuntimeException(e);
        }
    }

    /** EN/SE-7：上传直链（客户端凭此直传对象存储，服务端不中转字节；默认 TTL） */
    public String presignPut(String key) {
        return presignPut(key, cfg.s3PresignTtl());
    }

    /** EN/SE-7：上传直链（自定义 TTL 秒） */
    public String presignPut(String key, long ttlSeconds) {
        PutObjectRequest put = PutObjectRequest.builder().bucket(bucket()).key(key).build();
        PresignedPutObjectRequest pre = presigner.presignPutObject(PutObjectPresignRequest.builder()
                .signatureDuration(Duration.ofSeconds(ttlSeconds))
                .putObjectRequest(put)
                .build());
        return pre.url().toString();
    }

    public boolean exists(String key) {
        return head(key).isPresent();
    }

    public Optional<HeadObjectResponse> head(String key) {
        try {
            return Optional.of(s3.headObject(HeadObjectRequest.builder().bucket(bucket()).key(key).build()));
        } catch (NoSuchKeyException e) {
            return Optional.empty();
        } catch (S3Exception e) {
            // HEAD 请求的 404 没有响应体，不同 S3 实现抛出的异常类型不一致
            if (e.statusCode() == 404) {
                return Optional.empty();
            }
            throw e;
        }
    }

    /**
     * 列出指定前缀下的对象（库扫描用）。
     *
     * @param prefix 对象键前缀，空表示全桶
     * @param limit  最多返回多少个对象
     */
    public List<S3Object> listKeys(String prefix, int limit) {
        List<S3Object> out = new ArrayList<>();
        String token = null;
        int pageSize = Math.min(1000, Math.max(1, limit));
        do {
            ListObjectsV2Request.Builder b = ListObjectsV2Request.builder()
                    .bucket(bucket())
                    .maxKeys(pageSize);
            if (prefix != null && !prefix.isBlank()) {
                b.prefix(prefix);
            }
            if (token != null) {
                b.continuationToken(token);
            }
            ListObjectsV2Response resp = s3.listObjectsV2(b.build());
            for (S3Object o : resp.contents()) {
                out.add(o);
                if (out.size() >= limit) {
                    return out;
                }
            }
            token = Boolean.TRUE.equals(resp.isTruncated()) ? resp.nextContinuationToken() : null;
        } while (token != null);
        return out;
    }

    /** 删除对象（删除已登记媒体时按需清理） */
    public void delete(String key) {
        s3.deleteObject(DeleteObjectRequest.builder().bucket(bucket()).key(key).build());
        log.info("已删除对象 key={}", key);
    }

    /** SE-9 打磨：删除前缀下全部对象（删媒体时清理 transcode/{itemId}/ 孤儿产物） */
    public int deletePrefix(String prefix) {
        int n = 0;
        for (S3Object o : listKeys(prefix, 1000)) {
            delete(o.key());
            n++;
        }
        return n;
    }

    public long size(String key) {
        return head(key).map(HeadObjectResponse::contentLength).orElse(-1L);
    }

    /**
     * 打开一个带 Range 的对象读取流。
     *
     * @param range HTTP Range 头原文，如 "bytes=1048576-2097151"；可为 null
     * @return 输入流（含 S3 响应元数据），调用方负责关闭
     */
    public ResponseInputStream<GetObjectResponse> openRange(String key, String range) {
        GetObjectRequest.Builder b = GetObjectRequest.builder().bucket(bucket()).key(key);
        if (range != null && !range.isBlank()) {
            b.range(range);
        }
        return s3.getObject(b.build());
    }

    /** 上传转码产物 */
    public void upload(String key, Path file, long size) {
        s3.putObject(PutObjectRequest.builder()
                .bucket(bucket())
                .key(key)
                .contentLength(size)
                .build(), file);
        log.info("上传产物 key={} size={}", key, size);
    }

    public void upload(String key, Path file) {
        try {
            upload(key, file, java.nio.file.Files.size(file));
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    /**
     * MediaStorage 缝：读取对象（可带 Range）为字节数组。
     * 端点层（stream 代理）用；内部走 {@link #openRange}，读完即关，不泄漏 S3 响应流。
     */
    @Override
    public byte[] readRange(String key, String rangeHeader) throws IOException {
        // P1-4：有界读替代 readAllBytes——Range 越界/损坏对象不再无界吃堆（超 128MB 即 413）
        try (var in = openRange(key, rangeHeader)) {
            return com.bb_docs.hermitix.server.api.http.BodyReads.readAllBytes(in);
        }
    }

    public void close() {
        try { s3.close(); } catch (Exception ignored) { }
        try { presigner.close(); } catch (Exception ignored) { }
    }
}
