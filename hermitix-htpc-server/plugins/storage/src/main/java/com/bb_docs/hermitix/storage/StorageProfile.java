package com.bb_docs.hermitix.storage;

import java.time.LocalDateTime;

/** 存储配置（第232轮）：scope=global 或 domain:<pluginId>；密钥字段不回显（见 StorageProfiles.safeView）。 */
public final class StorageProfile {

    public static final String SCOPE_GLOBAL = "global";

    /** 第292轮：存储后端类型——S3（对象存储，既有默认）| LOCAL（服务器本地磁盘目录绑定）。 */
    public static final String TYPE_S3 = "S3";
    public static final String TYPE_LOCAL = "LOCAL";

    private String id;
    private String name;
    private String scope;
    private String endpoint;
    private String publicEndpoint;
    private String region;
    private String bucket;
    /** 第292轮：后端类型（S3/LOCAL）；缺省 S3（存量行为不变）。 */
    private String type = TYPE_S3;
    /** 第292轮：LOCAL 类型的服务器本地磁盘目录（绝对路径或受控相对根内相对路径；S3 类型为 null）。 */
    private String localPath;
    private String accessKey;
    private String secretKey;
    private boolean pathStyle = true;
    private boolean enabled = true;
    private String createdBy;
    private LocalDateTime createdAt;
    private LocalDateTime updatedAt;

    public String getId() { return id; }
    public void setId(String id) { this.id = id; }
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
    public String getScope() { return scope; }
    public void setScope(String scope) { this.scope = scope; }
    public String getEndpoint() { return endpoint; }
    public void setEndpoint(String endpoint) { this.endpoint = endpoint; }
    public String getPublicEndpoint() { return publicEndpoint; }
    public void setPublicEndpoint(String publicEndpoint) { this.publicEndpoint = publicEndpoint; }
    public String getRegion() { return region; }
    public void setRegion(String region) { this.region = region; }
    public String getBucket() { return bucket; }
    public void setBucket(String bucket) { this.bucket = bucket; }
    public String getType() { return type; }
    public void setType(String type) { this.type = type; }
    public String getLocalPath() { return localPath; }
    public void setLocalPath(String localPath) { this.localPath = localPath; }

    /** 第292轮：是否 LOCAL 后端（客户端工厂按此分发）。 */
    public boolean isLocal() { return TYPE_LOCAL.equals(type); }
    public String getAccessKey() { return accessKey; }
    public void setAccessKey(String accessKey) { this.accessKey = accessKey; }
    public String getSecretKey() { return secretKey; }
    public void setSecretKey(String secretKey) { this.secretKey = secretKey; }
    public boolean isPathStyle() { return pathStyle; }
    public void setPathStyle(boolean pathStyle) { this.pathStyle = pathStyle; }
    public boolean isEnabled() { return enabled; }
    public void setEnabled(boolean enabled) { this.enabled = enabled; }
    public String getCreatedBy() { return createdBy; }
    public void setCreatedBy(String createdBy) { this.createdBy = createdBy; }
    public LocalDateTime getCreatedAt() { return createdAt; }
    public void setCreatedAt(LocalDateTime createdAt) { this.createdAt = createdAt; }
    public LocalDateTime getUpdatedAt() { return updatedAt; }
    public void setUpdatedAt(LocalDateTime updatedAt) { this.updatedAt = updatedAt; }

    /** 预签名直链端点：public 优先，缺省回落 endpoint。 */
    public String effectivePublicEndpoint() {
        return publicEndpoint == null || publicEndpoint.isBlank() ? endpoint : publicEndpoint;
    }
}
