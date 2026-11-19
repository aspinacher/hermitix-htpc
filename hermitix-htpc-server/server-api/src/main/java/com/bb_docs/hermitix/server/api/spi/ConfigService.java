package com.bb_docs.hermitix.server.api.spi;

import java.util.Map;
import java.util.Optional;

/** 配置 SPI（config-plugin 实现）：插件只能读自己命名空间（越界拒绝）。 */
public interface ConfigService {

    Optional<String> get(String pluginId, String key);

    String get(String pluginId, String key, String defaultValue);

    /** 命名空间全量视图（启动装配用）。 */
    Map<String, String> namespace(String pluginId);

    /** 变更监听（stop 时由宿主反注册，防悬挂监听）。 */
    AutoCloseable onChange(String pluginId, Runnable listener) throws Exception;
}
