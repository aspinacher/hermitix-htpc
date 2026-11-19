package com.bb_docs.hermitix.server.host.testplugin;

import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;

/** 测试插件 B（依赖 a-plugin，供拓扑排序测试）。 */
public class TestPluginB implements Plugin {

    public static boolean STARTED;

    @Override
    public void start(PluginContext ctx) {
        STARTED = true;
        ctx.router().get("/api/test/b", ex -> ex.response().json(200, java.util.Map.of("plugin", "b")));
    }

    @Override
    public void stop() {
        STARTED = false;
    }
}
