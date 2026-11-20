package com.bb_docs.hermitix.server.host;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.bb_docs.hermitix.server.host.http.NettyHttpServer;
import com.bb_docs.hermitix.server.host.http.RouterImpl;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.nio.file.Path;
import java.util.List;

/** 宿主入口：装配 → 插件加载/启动 → Netty 起服 → 停机钩子（逆序停插件 + 优雅停机）。 */
public final class HostApplication {

    private static final Logger LOG = LoggerFactory.getLogger(HostApplication.class);

    public static void main(String[] args) throws Exception {
        int port = Integer.parseInt(System.getenv().getOrDefault("HERMIT_PORT", "8080"));
        Path pluginsDir = Path.of(System.getenv().getOrDefault("HERMIT_PLUGINS_DIR", "plugins"));

        ServiceRegistry registry = new ServiceRegistry();
        EventBus events = new ManagedEventBus(); // CP-9：宿主唯一总线（监听器隔离/统计/属主反注册），event-plugin 注册同一实例
        RouterImpl router = new RouterImpl();

        PluginManager manager = new PluginManager(pluginsDir, registry);
        List<LoadedPlugin> loaded = manager.load();
        LOG.info("插件目录 {} 发现 {} 个插件: {}", pluginsDir, loaded.size(), manager.ids());
        manager.startAll(router, events, null);

        // 运维/契约核对端点：全量路由表（P1-04 契约 diff 的数据源）
        router.get("/routes", ex -> ex.response().json(200, router.routeIndex()));

        NettyHttpServer server = new NettyHttpServer(port, router);
        server.start();
        LOG.info("hermitix-server 已启动 port={} plugins={}", port, manager.ids());

        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            LOG.info("停机：插件逆序 stop + Netty 优雅停机");
            manager.stopAll();
            server.stop();
        }));
        Thread.currentThread().join();
    }
}
