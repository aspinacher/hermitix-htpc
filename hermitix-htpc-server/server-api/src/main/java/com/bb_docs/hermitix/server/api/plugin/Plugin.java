package com.bb_docs.hermitix.server.api.plugin;

/**
 * 插件入口 SPI。每个插件 jar 的 descriptor 指向一个实现类；宿主在 start 阶段实例化并调用。
 */
public interface Plugin {

    /** 插件启动：登记路由、注册服务、订阅事件。 */
    void start(PluginContext ctx);

    /** 插件停止：反注册服务与监听、释放资源。与 start 成对。 */
    void stop();
}
