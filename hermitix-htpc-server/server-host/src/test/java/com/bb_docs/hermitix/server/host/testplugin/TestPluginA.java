package com.bb_docs.hermitix.server.host.testplugin;

import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;

/** 测试插件 A（供 PluginManager 的 exploded 目录加载测试；class 字节被复制进插件目录）。 */
public class TestPluginA implements Plugin {

    public static boolean STARTED;

    @Override
    public void start(PluginContext ctx) {
        STARTED = true;
        ctx.router().get("/api/test/a", ex -> ex.response().json(200, java.util.Map.of("plugin", "a")));
    }

    @Override
    public void stop() {
        STARTED = false;
    }
}
