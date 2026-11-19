package com.bb_docs.hermitix.server.host.http;

/** 注册路由时的当前插件上下文（ThreadLocal，start/stop 由PluginManager 设置）。 */
public final class CurrentPlugin {

    private static final ThreadLocal<String> ID = new ThreadLocal<>();

    private CurrentPlugin() {
    }

    public static void set(String id) {
        ID.set(id);
    }

    public static String id() {
        return ID.get();
    }

    public static void clear() {
        ID.remove();
    }
}
