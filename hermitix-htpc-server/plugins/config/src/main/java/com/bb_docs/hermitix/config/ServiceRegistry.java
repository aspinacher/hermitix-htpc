package com.bb_docs.hermitix.config;

import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 插件服务注册表（泛型 put/get）。
 *
 * <p>背景：server-api 的 PluginContext 当前只提供 {@code service(Class)} 读取入口，
 * 没有 registerService 注册入口（已知待办，宿主 P0-03 接线）。
 * config-plugin 作为首批公共插件，先用本注册表在进程内持有 ConfigService 实例；
 * 宿主加载 config-plugin 后经 {@code ConfigPlugin.registry()} 取回，
 * 纳入宿主全局服务查找（对齐 doc 01 §6「服务注册表：start/stop 成对注册/反注册」）。
 *
 * <p>线程安全：ConcurrentHashMap；stop 时 clear 反注册，防卸载后悬挂引用。
 */
public final class ServiceRegistry {

    private final Map<Class<?>, Object> services = new ConcurrentHashMap<>();

    /** 注册一个服务实例；同类型重复注册以最后一次为准。 */
    public <T> void put(Class<T> type, T service) {
        services.put(Objects.requireNonNull(type, "type"), Objects.requireNonNull(service, "service"));
    }

    /** 取服务；未注册返回 null。 */
    @SuppressWarnings("unchecked")
    public <T> T get(Class<T> type) {
        return (T) services.get(Objects.requireNonNull(type, "type"));
    }

    /** 取服务；未注册抛 IllegalStateException（对齐 PluginContext.service 语义）。 */
    @SuppressWarnings("unchecked")
    public <T> T require(Class<T> type) {
        T svc = (T) services.get(Objects.requireNonNull(type, "type"));
        if (svc == null) {
            throw new IllegalStateException("service not registered: " + type.getName());
        }
        return svc;
    }

    /** 反注册；返回被移除实例（无则 null）。 */
    @SuppressWarnings("unchecked")
    public <T> T remove(Class<T> type) {
        return (T) services.remove(Objects.requireNonNull(type, "type"));
    }

    public boolean contains(Class<?> type) {
        return services.containsKey(type);
    }

    public int size() {
        return services.size();
    }

    /** 全量反注册（插件 stop 时调用）。 */
    public void clear() {
        services.clear();
    }
}
