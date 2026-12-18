package com.bb_docs.hermitix.storage;

import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.ObjectMapper;
import software.amazon.awssdk.services.s3.S3Client;
import software.amazon.awssdk.services.s3.model.ListObjectsV2Request;
import software.amazon.awssdk.services.s3.model.ListObjectsV2Response;

import java.time.Instant;
import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 存储配置服务（第232轮）：CRUD + 解析（域级优先、global 兜底）+ 客户端缓存。
 * 密钥永不回显：safeView() 输出脱敏视图；update() 收到空密钥表示不变。
 */
import com.bb_docs.hermitix.storage.mapper.StorageProfileMapper;

public final class StorageProfiles {

    private static final ObjectMapper JSON = new ObjectMapper();

    private final DataAccess data;
    private final PluginContext ctx;
    private final Map<String, S3Client> clients = new ConcurrentHashMap<>();
    /** 第292轮：相对 local_path 的受控白名单根（storage.local-root 配置；空=禁相对路径）。 */
    private final String localRoot;
    /** 第292轮：本地对象读取端点基址（storage.public-base-url 配置；presignGet/publicEndpoint 用）。 */
    private final String publicBaseUrl;

    public StorageProfiles(DataAccess data, PluginContext ctx) {
        this.data = data;
        this.ctx = ctx;
        this.localRoot = readConfig(ctx, "storage.local-root", "");
        this.publicBaseUrl = readConfig(ctx, "storage.public-base-url", "http://localhost:8080");
    }

    private static String readConfig(PluginContext ctx, String key, String def) {
        try {
            String v = ctx.config().get(ctx.pluginId(), key, def);
            return v == null || v.isBlank() ? def : v.trim();
        } catch (Exception ignored) {
            return def;
        }
    }

    private StorageProfileMapper mapper() {
        return data.mapper(StorageProfileMapper.class);
    }

    public List<StorageProfile> list() {
        return mapper().findAll();
    }

    public Optional<StorageProfile> find(String id) {
        return mapper().findById(id);
    }

    /** 域解析：domain:<pluginId> 优先；否则 global；都没有返回 empty（调用方回落既有 env 配置）。 */
    public Optional<StorageProfile> resolve(String pluginId) {
        if (pluginId != null && !pluginId.isBlank()) {
            List<StorageProfile> mine = mapper().findByScopes(List.of("domain:" + pluginId));
            Optional<StorageProfile> enabled = mine.stream().filter(StorageProfile::isEnabled).findFirst();
            if (enabled.isPresent()) {
                return enabled;
            }
        }
        return mapper().findByScopes(List.of(StorageProfile.SCOPE_GLOBAL)).stream()
                .filter(StorageProfile::isEnabled).findFirst();
    }

    /** 建/改。scope 唯一名校验；global 唯一；密钥空=不变（更新时）。 */
    public StorageProfile save(String actor, String id, StorageProfile incoming) {
        String scope = incoming.getScope() == null || incoming.getScope().isBlank()
                ? StorageProfile.SCOPE_GLOBAL : incoming.getScope().trim().toLowerCase(Locale.ROOT);
        if (!scope.equals(StorageProfile.SCOPE_GLOBAL) && !scope.startsWith("domain:")) {
            throw ApiException.validation("scope 必须是 global 或 domain:<pluginId>: " + scope);
        }
        if (incoming.getName() == null || incoming.getName().isBlank()) {
            throw ApiException.validation("名称必填");
        }
        String name = incoming.getName().trim();
        // 唯一名（同 scope 内）
        boolean dup = mapper().findByScopes(List.of(scope)).stream()
                .anyMatch(p -> p.getName().equalsIgnoreCase(name) && !p.getId().equals(id));
        if (dup) {
            throw ApiException.validation("同 scope 下已存在同名配置: " + name);
        }
        if (StorageProfile.SCOPE_GLOBAL.equals(scope)) {
            boolean globalExists = mapper().findByScopes(List.of(StorageProfile.SCOPE_GLOBAL)).stream()
                    .anyMatch(p -> !p.getId().equals(id));
            if (globalExists) {
                throw ApiException.validation("全局配置只能有一个（请改为 domain 级）");
            }
        }
        // 第292轮：后端类型校验（服务层单一事实源；原端点层 S3 必填校验上移至此，S3 口径不变）。
        String type = incoming.getType() == null || incoming.getType().isBlank()
                ? StorageProfile.TYPE_S3 : incoming.getType().trim().toUpperCase(Locale.ROOT);
        if (!StorageProfile.TYPE_S3.equals(type) && !StorageProfile.TYPE_LOCAL.equals(type)) {
            throw ApiException.validation("type 必须是 S3 或 LOCAL: " + type);
        }
        incoming.setType(type);
        if (StorageProfile.TYPE_LOCAL.equals(type)) {
            if (incoming.getLocalPath() == null || incoming.getLocalPath().isBlank()) {
                throw ApiException.validation("local_path 必填（type=LOCAL）");
            }
            incoming.setLocalPath(incoming.getLocalPath().trim());
            // 防穿越校验 + 目录创建（LocalPaths.requireRoot：绝对/受控相对根 + .. 拒绝 + 符号链接预检）
            LocalPaths.requireRoot(incoming, localRoot);
        } else {
            if (incoming.getEndpoint() == null || incoming.getEndpoint().isBlank()
                    || incoming.getBucket() == null || incoming.getBucket().isBlank()) {
                throw ApiException.validation("endpoint 与 bucket 必填");
            }
        }
        LocalDateTime now = LocalDateTime.now();
        if (id == null || id.isBlank()) {
            StorageProfile p = incoming;
            p.setId(UUID.randomUUID().toString());
            p.setScope(scope);
            p.setName(name);
            p.setCreatedBy(actor);
            p.setCreatedAt(now);
            p.setUpdatedAt(now);
            if (p.getSecretKey() == null && p.getAccessKey() != null) {
                p.setSecretKey("");
            }
            mapper().insert(p);
            publish("StorageProfileCreated", scope, p.getId());
            return p;
        }
        StorageProfile old = mapper().findById(id)
                .orElseThrow(() -> ApiException.notFound("配置不存在: " + id));
        // 密钥留空 = 不变（防误清空）
        if (incoming.getSecretKey() == null || incoming.getSecretKey().isBlank()) {
            incoming.setSecretKey(old.getSecretKey());
        }
        if (incoming.getAccessKey() == null || incoming.getAccessKey().isBlank()) {
            incoming.setAccessKey(old.getAccessKey());
        }
        incoming.setId(id);
        incoming.setScope(scope);
        incoming.setName(name);
        incoming.setUpdatedAt(now);
        mapper().update(incoming);
        clients.remove(id);
        publish("StorageProfileUpdated", scope, id);
        return incoming;
    }

    public void delete(String id) {
        StorageProfile p = mapper().findById(id)
                .orElseThrow(() -> ApiException.notFound("配置不存在: " + id));
        mapper().deleteById(id);
        clients.remove(id);
        publish("StorageProfileDeleted", p.getScope(), id);
    }

    /** 连通性测试：S3=列一次 bucket（最小成本）；LOCAL=目录可写探测。失败抛 422 带原因。 */
    public String test(String id) {
        StorageProfile p = mapper().findById(id)
                .orElseThrow(() -> ApiException.notFound("配置不存在: " + id));
        if (p.isLocal()) {
            try {
                java.nio.file.Path root = LocalPaths.requireRoot(p, localRoot);
                boolean writable = java.nio.file.Files.isWritable(root);
                return "OK local=" + root + " writable=" + writable;
            } catch (RuntimeException failure) {
                throw ApiException.validation("连接失败: " + failure.getMessage());
            }
        }
        try (S3Client c = S3Clients.internal(p)) {
            ListObjectsV2Response r = c.listObjectsV2(ListObjectsV2Request.builder()
                    .bucket(p.getBucket()).maxKeys(1).build());
            return "OK bucket=" + p.getBucket() + " keys=" + r.keyCount();
        } catch (Exception e) {
            throw ApiException.validation("连接失败: " + e.getMessage());
        }
    }

    /** 供各域取客户端（缓存按 profile id；改密/改端点后缓存失效）。 */
    public S3Client client(String profileId) {
        return clients.computeIfAbsent(profileId, k -> {
            StorageProfile p = mapper().findById(k)
                    .orElseThrow(() -> ApiException.notFound("存储配置不存在: " + k));
            if (p.isLocal()) {
                // 第292轮：LOCAL 后端无 S3 客户端（FM 域 FmStore 依赖 awssdk S3Client，LOCAL 支持为后续批）。
                throw ApiException.validation("LOCAL 类型不提供 S3 客户端（该域操作仅支持 S3 类型配置）: " + k);
            }
            return S3Clients.internal(p);
        });
    }

    /** 第233轮：按配置取对象存储访问闸口（缓存 S3Client）。第292轮：按 type 分发——LOCAL→本地 FS 闸口。 */
    public com.bb_docs.hermitix.server.api.storage.StorageAccess access(StorageProfile p) {
        if (p.isLocal()) {
            return new LocalStorageAccess(p, publicBaseUrl, localRoot);
        }
        return new StorageAccessImpl(p);
    }

    /** 第292轮：LOCAL 对象解析闸口（LocalObjectEndpoints 用；非 LOCAL 返回 null）。包内可见。 */
    LocalStorageAccess localAccessOrNull(StorageProfile p) {
        return p.isLocal() ? new LocalStorageAccess(p, publicBaseUrl, localRoot) : null;
    }

    /** 第233轮：StorageAccess 实现（委托 S3Clients；按 profile 持有客户端，close 时不关缓存客户端）。 */
    final class StorageAccessImpl implements com.bb_docs.hermitix.server.api.storage.StorageAccess {

        private final StorageProfile p;

        StorageAccessImpl(StorageProfile p) {
            this.p = p;
        }

        @Override
        public String bucket() {
            return p.getBucket();
        }

        @Override
        public String publicEndpoint() {
            return p.effectivePublicEndpoint();
        }

        @Override
        public String presignGet(String key, long ttlSeconds) {
            var req = software.amazon.awssdk.services.s3.model.GetObjectRequest.builder()
                    .bucket(p.getBucket()).key(key).build();
            var pre = s3presigner().presignGetObject(
                    software.amazon.awssdk.services.s3.presigner.model.GetObjectPresignRequest.builder()
                            .signatureDuration(java.time.Duration.ofSeconds(ttlSeconds))
                            .getObjectRequest(req).build());
            return pre.url().toString();
        }

        @Override
        public String presignPut(String key, long ttlSeconds) {
            var req = software.amazon.awssdk.services.s3.model.PutObjectRequest.builder()
                    .bucket(p.getBucket()).key(key).build();
            var pre = s3presigner().presignPutObject(
                    software.amazon.awssdk.services.s3.presigner.model.PutObjectPresignRequest.builder()
                            .signatureDuration(java.time.Duration.ofSeconds(ttlSeconds))
                            .putObjectRequest(req).build());
            return pre.url().toString();
        }

        @Override
        public void put(String key, byte[] content, String contentType) {
            var req = software.amazon.awssdk.services.s3.model.PutObjectRequest.builder()
                    .bucket(p.getBucket()).key(key)
                    .contentType(contentType == null || contentType.isBlank() ? "application/octet-stream" : contentType)
                    .build();
            s3client().putObject(req, software.amazon.awssdk.core.sync.RequestBody.fromBytes(content));
        }

        @Override
        public byte[] get(String key) {
            try (var in = s3client().getObject(software.amazon.awssdk.services.s3.model.GetObjectRequest.builder()
                    .bucket(p.getBucket()).key(key).build())) {
                return in.readAllBytes();
            } catch (Exception e) {
                throw new IllegalStateException("读取对象失败 key=" + key + " : " + e.getMessage(), e);
            }
        }

        @Override
        public boolean exists(String key) {
            try {
                s3client().headObject(software.amazon.awssdk.services.s3.model.HeadObjectRequest.builder()
                        .bucket(p.getBucket()).key(key).build());
                return true;
            } catch (software.amazon.awssdk.services.s3.model.NoSuchKeyException e) {
                return false;
            } catch (software.amazon.awssdk.services.s3.model.S3Exception e) {
                return e.statusCode() != 404;
            }
        }

        @Override
        public void delete(String key) {
            s3client().deleteObject(software.amazon.awssdk.services.s3.model.DeleteObjectRequest.builder()
                    .bucket(p.getBucket()).key(key).build());
        }

        @Override
        public void close() {
            // 客户端由 StorageProfiles 缓存复用，不在此关闭
        }

        private software.amazon.awssdk.services.s3.S3Client s3client() {
            return client(p.getId());
        }

        private software.amazon.awssdk.services.s3.presigner.S3Presigner s3presigner() {
            return presignerFor(p);
        }
    }
    /** 脱敏视图（密钥 → ***），供 API/前端。 */
    public static Map<String, Object> safeView(StorageProfile p) {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("id", p.getId());
        m.put("name", p.getName());
        m.put("scope", p.getScope());
        m.put("endpoint", p.getEndpoint());
        m.put("publicEndpoint", p.effectivePublicEndpoint());
        m.put("region", p.getRegion());
        m.put("bucket", p.getBucket());
        // 第292轮：后端类型与本地目录（凭据只写不读纪律不变：secretKey 不回显）。
        m.put("type", p.getType() == null || p.getType().isBlank() ? StorageProfile.TYPE_S3 : p.getType());
        m.put("localPath", p.getLocalPath());
        m.put("accessKey", p.getAccessKey() == null || p.getAccessKey().isBlank() ? "" : "***");
        m.put("secretKey", p.getSecretKey() == null || p.getSecretKey().isBlank() ? "" : "***");
        m.put("pathStyle", p.isPathStyle());
        m.put("enabled", p.isEnabled());
        m.put("createdBy", p.getCreatedBy());
        return m;
    }

    /** 第233轮：预签名器（public 端点）。 */
    software.amazon.awssdk.services.s3.presigner.S3Presigner presignerFor(StorageProfile p) {
        return software.amazon.awssdk.services.s3.presigner.S3Presigner.builder()
                .endpointOverride(java.net.URI.create(p.effectivePublicEndpoint()))
                .region(software.amazon.awssdk.regions.Region.of(p.getRegion() == null || p.getRegion().isBlank() ? "us-east-1" : p.getRegion()))
                .credentialsProvider(software.amazon.awssdk.auth.credentials.StaticCredentialsProvider.create(
                        software.amazon.awssdk.auth.credentials.AwsBasicCredentials.create(
                                p.getAccessKey() == null ? "" : p.getAccessKey(),
                                p.getSecretKey() == null ? "" : p.getSecretKey())))
                .serviceConfiguration(software.amazon.awssdk.services.s3.S3Configuration.builder()
                        .pathStyleAccessEnabled(p.isPathStyle()).build())
                .build();
    }
    private void publish(String type, String scope, String id) {
        try {
            ctx.events().publish(new ServerEvent.ConfigChanged(
                    "storage", "storage_profile:" + id, "", "", Instant.now()));
        } catch (Exception ignored) {
            // 审计失败不反噬业务
        }
        auditNote(type, scope, id);
    }

    private void auditNote(String type, String scope, String id) {
        System.getLogger("storage-plugin").log(System.Logger.Level.INFO,
                type + " scope=" + scope + " id=" + id);
    }
}
