package com.bb_docs.hermitix.server.api.storage;

/** 存储配置脱敏视图（第233轮）：凭据一律不回显。 */
public record StorageProfileView(
        String id,
        String name,
        String scope,
        String endpoint,
        String publicEndpoint,
        String region,
        String bucket,
        boolean pathStyle,
        boolean enabled) {
}
