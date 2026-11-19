package com.bb_docs.hermitix.server.host;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/** 服务注册表：插件 start 时注册 SPI 实现，其他插件 ctx.service(type) 取用；stop 反注册。 */
public final class ServiceRegistry {

    private final Map<Class<?>, Object> services = new ConcurrentHashMap<>();

    public void register(Class<?> spiType, Object implementation) {
        services.put(spiType, implementation);
    }

    @SuppressWarnings("unchecked")
    public <T> T require(Class<T> spiType) {
        Object impl = services.get(spiType);
        if (impl == null) {
            throw new IllegalStateException("服务未注册: " + spiType.getName());
        }
        return (T) impl;
    }

    public boolean has(Class<?> spiType) {
        return services.containsKey(spiType);
    }

    public void unregister(Class<?> spiType) {
        services.remove(spiType);
    }
}
