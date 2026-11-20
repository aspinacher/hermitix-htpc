package com.bb_docs.hermitix.discovery;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;

import javax.jmdns.JmDNS;
import javax.jmdns.ServiceInfo;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * CP-6 discovery-plugin（P2-04）：统一 mDNS 公告。
 *
 * <p>合并旧 lobby/media 两个服务类型为 _hermitix._tcp.local.；TXT 携带 name/version/api/capabilities；
 * SRV 端口用对外端口（discovery.advertised-port，容器映射后的宿主端口）。
 * <b>失败重试</b>：注册失败由守护线程按固定间隔重试（容器网络常无组播路由，失败不阻断宿主）；
 * <b>停机钩子</b>：stop 反注册并关闭 JmDNS（FP-C61）。
 */
public final class DiscoveryPlugin implements Plugin {

    private static final int RETRY_INTERVAL_SECONDS = 30;

    private final AtomicBoolean registered = new AtomicBoolean(false);
    private volatile JmDNS jmdns;
    private volatile Thread retryThread;
    private volatile DiscoveryAnnouncement announcement;
    private volatile String lastError;

    @Override
    public void start(PluginContext ctx) {
        String name = ctx.config().get(ctx.pluginId(), "service-name", "hermitix-htpc");
        String version = ctx.descriptor().version();
        int port = Integer.parseInt(ctx.config().get(ctx.pluginId(), "advertised-port", "8080"));
        String capabilities = ctx.config().get(ctx.pluginId(), "capabilities", "auth,lobby,media");
        boolean enabled = Boolean.parseBoolean(ctx.config().get(ctx.pluginId(), "enabled", "true"));

        announcement = new DiscoveryAnnouncement(name, version, port, capabilities);

        ctx.registerHealth(new HealthCheck() {
            @Override
            public String name() {
                return "discovery";
            }

            @Override
            public HealthResult check() {
                Map<String, Object> metrics = new LinkedHashMap<>();
                metrics.put("registered", registered.get());
                metrics.put("serviceType", DiscoveryAnnouncement.SERVICE_TYPE);
                metrics.put("port", announcement.port());
                if (lastError != null) {
                    metrics.put("lastError", lastError);
                }
                // 公告失败不判 DOWN（降级设计：客户端可用 HERMIT_SERVER 直连兜底）
                return new HealthResult(State.UP,
                        registered.get() ? "mDNS registered" : "mDNS 未注册（组播不可达时降级，客户端可直连）",
                        metrics);
            }
        });

        if (!enabled) {
            System.getLogger("discovery-plugin").log(System.Logger.Level.INFO, "discovery.enabled=false，跳过 mDNS 公告");
            return;
        }

        // 注册 + 失败重试守护线程（FP-C61/C62）
        retryThread = Thread.ofPlatform().name("discovery-announcer").daemon(true).start(() -> {
            while (registered.get() != Boolean.TRUE && !Thread.currentThread().isInterrupted()) {
                try {
                    if (jmdns == null) {
                        jmdns = JmDNS.create();
                    }
                    ServiceInfo info = ServiceInfo.create(
                            announcement.serviceInfoType(),
                            announcement.instanceName(),
                            announcement.port(),
                            0, 0,
                            announcement.txt());
                    jmdns.registerService(info);
                    registered.set(true);
                    lastError = null;
                    System.getLogger("discovery-plugin").log(System.Logger.Level.INFO,
                            "mDNS 公告成功: " + DiscoveryAnnouncement.SERVICE_TYPE + " port=" + announcement.port());
                    return;
                } catch (Exception failure) {
                    lastError = String.valueOf(failure.getMessage());
                    System.getLogger("discovery-plugin").log(System.Logger.Level.WARNING,
                            "mDNS 公告失败（" + RETRY_INTERVAL_SECONDS + "s 后重试）: " + failure.getMessage());
                    try {
                        Thread.sleep(RETRY_INTERVAL_SECONDS * 1000L);
                    } catch (InterruptedException interrupted) {
                        Thread.currentThread().interrupt();
                        return;
                    }
                }
            }
        });
    }

    @Override
    public void stop() {
        // 停机钩子（FP-C61）：反注册 + 关闭
        if (retryThread != null) {
            retryThread.interrupt();
        }
        if (jmdns != null) {
            try {
                jmdns.unregisterAllServices();
                jmdns.close();
            } catch (Exception ignored) {
                // 关闭失败不影响停机
            }
            jmdns = null;
        }
        registered.set(false);
    }
}
