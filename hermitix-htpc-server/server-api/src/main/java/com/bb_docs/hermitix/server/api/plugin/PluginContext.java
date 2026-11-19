package com.bb_docs.hermitix.server.api.plugin;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.api.spi.ConfigService;

import java.time.Instant;

/** 宿主持有的插件上下文。 */
public interface PluginContext {

    String pluginId();

    PluginDescriptor descriptor();

    Instant startedAt();

    /** 路由登记（Router SPI）：路径前缀规范 /api/<plugin>/... */
    Router router();

    /** 本插件命名空间的配置读取。 */
    ConfigService config();

    /** 按 SPI 类型取其他插件/公共插件注册的服务；缺失抛 IllegalStateException。 */
    <T> T service(Class<T> spiType);

    /** 注册本插件提供的 SPI 实现（stop 时由宿主统一反注册）。 */
    void registerService(Class<?> spiType, Object implementation);

    /** 反注册（stop 时调用，防悬挂引用）。 */
    void unregisterService(Class<?> spiType);

    EventBus events();

    void registerHealth(HealthCheck check);

    /** 便捷：认证服务（宿主启动时保证可用，来自 auth-plugin）。 */
    AuthService auth();
}
