package com.bb_docs.hermitix.server.api.health;

/** 插件状态接收 SPI（health-plugin 实现，宿主持 PluginManager 在 start/stop 时调用）。 */
public interface PluginStateSink {

    void started(String pluginId, String version);

    void stopped(String pluginId);

    /** 启动失败（宿主继续；/plugins 与 /health 可见 FAILED，便于排查）。 */
    void failed(String pluginId, String version, String error);
}
