package com.bb_docs.hermitix.lobby.service;

import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import software.amazon.awssdk.auth.credentials.AwsBasicCredentials;
import software.amazon.awssdk.auth.credentials.StaticCredentialsProvider;
import software.amazon.awssdk.core.sync.RequestBody;
import software.amazon.awssdk.regions.Region;
import software.amazon.awssdk.services.s3.S3Client;
import software.amazon.awssdk.services.s3.model.GetObjectRequest;
import software.amazon.awssdk.services.s3.model.NoSuchBucketException;
import software.amazon.awssdk.services.s3.model.PutObjectRequest;
import software.amazon.awssdk.services.s3.presigner.S3Presigner;
import software.amazon.awssdk.services.s3.presigner.model.GetObjectPresignRequest;

import java.net.URI;
import java.time.Duration;

/** lobby ROM 对象存储：putObject + 预签名直链 + exists/delete；模式照 BookStorage（含 ensureBucket、降级）。 */
public final class LobbyRomStorage implements RomStorage {

    private static final Logger LOG = LoggerFactory.getLogger(LobbyRomStorage.class);

    private final LobbyRomConfig cfg;
    private final S3Client client;
    private final S3Presigner presigner;
    private final boolean degraded;

    public LobbyRomStorage(LobbyRomConfig cfg) {
        this.cfg = cfg;
        this.degraded = false;
        this.client = buildClient();
        this.presigner = buildPresigner();
        ensureBucket();
    }

    private LobbyRomStorage(LobbyRomConfig cfg, boolean degraded) {
        this.cfg = cfg;
        this.degraded = true;
        this.client = null;
        this.presigner = null;
    }

    public static LobbyRomStorage degraded(LobbyRomConfig cfg) {
        return new LobbyRomStorage(cfg, true);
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

    @Override
    public boolean isDegraded() {
        return degraded;
    }

    private void ensureAvailable() {
        if (degraded) {
            throw new IllegalStateException("ROM 对象存储不可用（degraded 模式）");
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
                LOG.info("lobby rom bucket created: {}", cfg.s3Bucket());
            } catch (software.amazon.awssdk.services.s3.model.BucketAlreadyOwnedByYouException ignored) {
                // 并发创建竞态
            } catch (RuntimeException createFailure) {
                LOG.warn("lobby rom bucket 创建失败（上传时将重试报错）: {}", String.valueOf(createFailure.getMessage()));
            }
        } catch (RuntimeException probeFailure) {
            LOG.warn("lobby rom bucket 探测失败（上传时将重试报错）: {}", String.valueOf(probeFailure.getMessage()));
        }
    }

    @Override
    public void put(String key, byte[] content, String contentType) {
        ensureAvailable();
        client.putObject(PutObjectRequest.builder()
                        .bucket(cfg.s3Bucket())
                        .key(key)
                        .contentType(contentType)
                        .build(),
                RequestBody.fromBytes(content));
    }

    @Override
    public String presignGetUrl(String key, long ttlSeconds) {
        ensureAvailable();
        GetObjectRequest get = GetObjectRequest.builder()
                .bucket(cfg.s3Bucket())
                .key(key)
                .build();
        return presigner.presignGetObject(GetObjectPresignRequest.builder()
                .signatureDuration(Duration.ofSeconds(ttlSeconds))
                .getObjectRequest(get)
                .build()).url().toString();
    }

    @Override
    public boolean exists(String key) {
        ensureAvailable();
        try {
            client.headObject(software.amazon.awssdk.services.s3.model.HeadObjectRequest.builder()
                    .bucket(cfg.s3Bucket())
                    .key(key)
                    .build());
            return true;
        } catch (software.amazon.awssdk.services.s3.model.NoSuchKeyException absent) {
            return false;
        } catch (RuntimeException failure) {
            LOG.warn("ROM exists 探测失败 key={}: {}", key, String.valueOf(failure.getMessage()));
            return false;
        }
    }

    @Override
    public void delete(String key) {
        ensureAvailable();
        client.deleteObject(software.amazon.awssdk.services.s3.model.DeleteObjectRequest.builder()
                .bucket(cfg.s3Bucket())
                .key(key)
                .build());
    }

    @Override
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
        LOG.debug("lobby rom storage closed (degraded={})", degraded);
    }
}
