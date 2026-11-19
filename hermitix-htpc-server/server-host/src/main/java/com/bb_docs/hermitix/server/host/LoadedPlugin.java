package com.bb_docs.hermitix.server.host;

import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginDescriptor;

/** 宿主持有的已加载插件（含独立 ClassLoader 与状态）。 */
public final class LoadedPlugin {

    private final PluginDescriptor descriptor;
    private Plugin instance;
    private PluginState state;
    private String error;
    private java.nio.file.Path source;

    LoadedPlugin(PluginDescriptor descriptor, java.nio.file.Path source, Plugin instance) {
        this.descriptor = descriptor;
        this.source = source;
        this.instance = instance;
        this.state = PluginState.RESOLVED;
    }

    public java.nio.file.Path source() {
        return source;
    }

    void instance(Plugin instance) {
        this.instance = instance;
    }

    public PluginDescriptor descriptor() {
        return descriptor;
    }

    public Plugin instance() {
        return instance;
    }

    public PluginState state() {
        return state;
    }

    void state(PluginState state) {
        this.state = state;
    }

    public String error() {
        return error;
    }

    void error(String error) {
        this.error = error;
    }
}
