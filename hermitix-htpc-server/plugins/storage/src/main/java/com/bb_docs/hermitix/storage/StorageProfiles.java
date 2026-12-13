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

    public StorageProfiles(DataAccess data, PluginContext ctx) {
        this.data = data;
        this.ctx = ctx;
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

    /** 连通性测试：列一次 bucket（最小成本）。失败抛 400 带原因。 */
    public String test(String id) {
        StorageProfile p = mapper().findById(id)
                .orElseThrow(() -> ApiException.notFound("配置不存在: " + id));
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
            return S3Clients.internal(p);
        });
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
        m.put("accessKey", p.getAccessKey() == null || p.getAccessKey().isBlank() ? "" : "***");
        m.put("secretKey", p.getSecretKey() == null || p.getSecretKey().isBlank() ? "" : "***");
        m.put("pathStyle", p.isPathStyle());
        m.put("enabled", p.isEnabled());
        m.put("createdBy", p.getCreatedBy());
        return m;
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
