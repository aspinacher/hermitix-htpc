package com.bb_docs.hermitix.server;

import com.bb_docs.hermitix.server.config.Config;
import com.bb_docs.hermitix.server.db.Db;
import com.bb_docs.hermitix.server.discovery.MdnsPublisher;
import com.bb_docs.hermitix.server.http.NettyServer;
import com.bb_docs.hermitix.server.http.Router;
import com.bb_docs.hermitix.server.web.Routes;
import com.bb_docs.hermitix.server.sync.SyncService;

/// hermitix-lobby 服务端入口（JDK 25 + Netty + MyBatis，无 Spring）。
public final class HermitixLobbyApplication {
    public static void main(String[] args) throws Exception {
        var cfg = Config.fromEnv();
        System.out.println("[hermitix-lobby] starting on :" + cfg.serverPort());

        Db.init(cfg.dbUrl(), cfg.dbUser(), cfg.dbPassword(), cfg.flywayEnabled());

        var sync = new SyncService((event, payload) -> {
            // WS 广播触发（客户端收到后重新拉取）
            com.bb_docs.hermitix.server.ws.WsHub.broadcast(event, payload);
        });

        var router = Routes.build(cfg, sync);
        var server = new NettyServer(cfg.serverPort(), router);
        server.start();

        var mdns = new MdnsPublisher(cfg.mdnsPublicPort(), cfg.serverPort());
        mdns.start();

        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            mdns.stop();
            server.stop();
        }));

        System.out.println("[hermitix-lobby] ready: http://localhost:" + cfg.serverPort() + "/healthz");
        Thread.currentThread().join();
    }
}