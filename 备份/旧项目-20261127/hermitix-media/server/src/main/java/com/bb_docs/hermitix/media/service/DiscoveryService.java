package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.config.AppConfig;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import javax.jmdns.JmDNS;
import javax.jmdns.ServiceInfo;
import java.io.Closeable;
import java.io.IOException;
import java.net.InetAddress;

/**
 * 局域网自动发现：通过 mDNS/DNS-SD 广播服务信息，
 * 客户端（Rust/PC、Android TV）在同一局域网无需输入 IP 即可找到服务端。
 */
public final class DiscoveryService implements Closeable {

    private static final Logger log = LoggerFactory.getLogger(DiscoveryService.class);

    private final AppConfig cfg;
    private JmDNS jmdns;

    public DiscoveryService(AppConfig cfg) {
        this.cfg = cfg;
    }

    /** 注册服务；失败仅告警，不影响服务端主功能 */
    public void start() {
        if (!cfg.discoveryEnabled()) {
            log.info("mDNS 自动发现已禁用");
            return;
        }
        try {
            jmdns = JmDNS.create(InetAddress.getLocalHost());
            ServiceInfo info = ServiceInfo.create(
                    cfg.discoveryType(),
                    cfg.discoveryName(),
                    cfg.serverPort(),
                    "api=/api");
            jmdns.registerService(info);
            log.info("mDNS 已广播 {} 端口 {}", cfg.discoveryName(), cfg.serverPort());
        } catch (IOException e) {
            log.warn("mDNS 注册失败（不影响其他功能）: {}", e.toString());
        }
    }

    @Override
    public void close() {
        if (jmdns != null) {
            try {
                jmdns.unregisterAllServices();
                jmdns.close();
            } catch (IOException ignored) {
            }
        }
    }
}