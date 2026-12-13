package com.bb_docs.hermitix.storage;

import com.bb_docs.hermitix.server.api.spi.StorageProfiles;
import com.bb_docs.hermitix.server.api.storage.StorageAccess;
import com.bb_docs.hermitix.server.api.storage.StorageProfileView;

import java.util.Optional;

/**
 * 第233轮：把插件内存储服务适配成 server-api SPI（ctx.service(StorageProfiles.class) 可被
 * 各业务插件消费）。委托内部服务实现（同包，无需 import 限定）。
 */
public final class StorageProfilesService implements StorageProfiles {

    private final com.bb_docs.hermitix.storage.StorageProfiles delegate;

    public StorageProfilesService(com.bb_docs.hermitix.storage.StorageProfiles delegate) {
        this.delegate = delegate;
    }

    private static StorageProfileView view(StorageProfile p) {
        return new StorageProfileView(
                p.getId(), p.getName(), p.getScope(), p.getEndpoint(), p.effectivePublicEndpoint(),
                p.getRegion(), p.getBucket(), p.isPathStyle(), p.isEnabled());
    }

    @Override
    public Optional<StorageProfileView> find(String id) {
        return delegate.find(id).map(StorageProfilesService::view);
    }

    @Override
    public Optional<StorageProfileView> resolve(String pluginId) {
        return delegate.resolve(pluginId).map(StorageProfilesService::view);
    }

    @Override
    public StorageAccess access(String pluginId, String profileId) {
        Optional<StorageProfile> p = (profileId != null && !profileId.isBlank())
                ? delegate.find(profileId)
                : delegate.resolve(pluginId);
        if (p.isEmpty()) {
            throw new IllegalStateException("无可用存储配置: plugin=" + pluginId + " profile=" + profileId);
        }
        return delegate.access(p.get());
    }
}