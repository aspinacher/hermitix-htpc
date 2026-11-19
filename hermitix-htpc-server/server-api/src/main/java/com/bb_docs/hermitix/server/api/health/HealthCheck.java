package com.bb_docs.hermitix.server.api.health;

/** 插件健康探针 SPI（health-plugin 聚合，宿主 /health 暴露）。 */
public interface HealthCheck {

    String name();

    HealthResult check();
}
