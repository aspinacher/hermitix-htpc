package com.bb_docs.hermitix.server.api.health;

/** 健康探针收集 SPI（health-plugin 实现；宿主持 PluginContext.registerHealth 前转到此）。
 *  保证：先于业务插件启动（业务插件描述符声明 depends=health），registerHealth 不丢。 */
public interface HealthSink {

    void registerHealthCheck(HealthCheck check);

    void unregisterHealthCheck(String name);
}
