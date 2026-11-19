package com.bb_docs.hermitix.health;

/**
 * 宿主接线 SPI：宿主持本实例后，把 PluginContext.registerHealth(HealthCheck) 委托给
 * registry()，并经 inventory() 喂入各插件生命周期状态（P0-10 冒烟落地）。
 */
public interface HealthService {

    HealthRegistry registry();

    PluginInventory inventory();

    MetricsRegistry metrics();

    boolean isRunning();
}
