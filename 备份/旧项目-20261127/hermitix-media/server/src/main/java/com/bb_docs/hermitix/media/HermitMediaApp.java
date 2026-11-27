package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.net.HttpNettyServer;
import com.bb_docs.hermitix.media.net.Services;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * Hermit Media 服务端入口。
 *
 * <p>技术栈：Netty（HTTP）+ MyBatis（持久层）+ Jedis（配对/Token）
 * + AWS SDK S3（对象存储）+ jmdns（局域网发现）。未使用任何 Web/容器框架。
 */
public final class HermitMediaApp {

    private static final Logger log = LoggerFactory.getLogger(HermitMediaApp.class);

    public static void main(String[] args) {
        Services services = new Services();
        services.startDiscovery();

        HttpNettyServer server = new HttpNettyServer(services);

        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            log.info("正在关闭 Hermit Media 服务端 ...");
            try { server.close(); } catch (Exception ignored) { }
            try { services.close(); } catch (Exception ignored) { }
        }));

        log.info("==========================================");
        log.info("Hermit Media 服务端启动完成  端口={}", services.cfg.serverPort());
        log.info("对象存储 endpoint={} bucket={}", services.cfg.s3Endpoint(), services.cfg.s3Bucket());
        log.info("==========================================");

        server.awaitClose();
    }
}