package com.bb_docs.hermitix.server.host;

/** 插件状态机（/health 与 /plugins 暴露）。 */
public enum PluginState {
    RESOLVED, STARTED, FAILED, STOPPED
}
