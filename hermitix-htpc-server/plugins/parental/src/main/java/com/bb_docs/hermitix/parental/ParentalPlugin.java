package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.parental.mapper.ParentalMappers;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;

/**
 * COM-12 家长控制插件（服务端治理基座；设计=COM-12家长控制设计-2026-12-16 分册1/分册2，用户已批准
 * 敏感决策推荐提案①~④；骨架对齐 notification-plugin（com05-impl 批形态））。

 * <p>启动序列：registerMappers → Flyway V1/V2（独立 history 表 flyway_schema_history_parental_plugin）→
 * 三件套断言 → 端点装配（治理面 guard+权限点；客户端面仅 guard）→ 健康登记（计数指标）→
 * 使用数据保留期清理调度（批准提案①：90 天口径，每日一次，≤0 停用）。停机：关调度器。</p>
 * <p>B0 事件：本批不发事件（COM-12 无通知需求；5 次 PIN 失败 critical 通知链=未来批经 ServerEvent 扩展，
 * 登记不擅扩，lead 任务书 2026-12-16）。边界：服务端只存策略/收报告/验 PIN，不做列表过滤与锁定（分册2 §6.1）。
 * LRN-20 实施批（2026-12-16）：增 ParentalGovernance SPI 注册（分册1 §6）——过滤决策在消费方（learn 侧），
 * 本插件只供治理数据面（COM-12 未决#4「服务端列表过滤纵深」learn 域实现，偏差披露随实施批回报）。</p>
 */
public final class ParentalPlugin implements Plugin {

    private static final Logger LOG = LoggerFactory.getLogger(ParentalPlugin.class);
    private static final String HISTORY_TABLE = "flyway_schema_history_parental_plugin";

    private DataAccess data;
    private ParentalStore store;
    private ScheduledExecutorService retentionScheduler;

    @Override
    public void start(PluginContext ctx) {
        data = ctx.service(DataAccess.class);
        ParentalConfig cfg = ParentalConfig.load(ctx.config(), ctx.pluginId());
        data.registerMappers(ParentalMappers.all());
        data.migrate(List.of("classpath:db/migration"), HISTORY_TABLE);
        // 三件套断言（media M-2 教训，AuditPlugin:40/NotificationPlugin 同款）
        data.assertMappersRegistered(ParentalMappers.all());

        store = new ParentalStore(data, cfg);
        // LRN-20（分册1 §6）：治理 SPI 注册——learn 等消费插件经 ctx.service(ParentalGovernance.class) 硬依赖直取；
        // 启动序由 Plugin-Dependencies 拓扑保证（parental 先 start；PluginManager.java:89-126）
        ctx.registerService(com.bb_docs.hermitix.server.api.spi.ParentalGovernance.class,
                new ParentalGovernanceService(store));

        ParentalEndpoints.register(ctx.router(), store, ctx.auth());
        // B5 契约冻结批：客户端消费面（ratings/export + POST usage）+ 治理面 audit 查询（分册1 §3.2/§3.3）
        ParentalB5Endpoints.register(ctx.router(), store, ctx.auth());

        ctx.registerHealth(new HealthCheck() {
            @Override
            public String name() {
                return "parental";
            }

            @Override
            public HealthResult check() {
                Map<String, Object> metrics = new LinkedHashMap<>();
                metrics.put("policies", store.policyCount());
                metrics.put("ratings", store.ratingCount());
                metrics.put("usageRows", store.usageCount());
                return new HealthResult(State.UP, "parental ok", metrics);
            }
        });

        startRetentionScheduler(cfg);
        LOG.info("parental-plugin started (id={}, routes registered)", ctx.pluginId());
    }

    /** 保留期清理调度（批准提案①：90 天口径；scheduleWithFixedDelay 每日一次——notification §3.3 同款形态）。 */
    private void startRetentionScheduler(ParentalConfig cfg) {
        int intervalHours = cfg.purgeIntervalHours();
        if (intervalHours <= 0) {
            LOG.info("parental retention purge disabled (parental.usage-purge-interval-hours={})", intervalHours);
            return;
        }
        this.retentionScheduler = Executors.newSingleThreadScheduledExecutor(r -> {
            Thread t = new Thread(r, "parental-usage-purge");
            t.setDaemon(true);
            return t;
        });
        this.retentionScheduler.scheduleWithFixedDelay(() -> {
            try {
                int deleted = store.purgeUsageRetention();
                if (deleted > 0) {
                    LOG.info("parental retention: 清理超保留期使用行 {} 条", deleted);
                }
            } catch (RuntimeException failure) {
                LOG.warn("parental retention: 清理任务异常（{}）", String.valueOf(failure.getMessage()));
            }
        }, 300L, TimeUnit.HOURS.toSeconds(intervalHours), TimeUnit.SECONDS);
    }

    @Override
    public void stop() {
        if (retentionScheduler != null) {
            retentionScheduler.shutdownNow();
            retentionScheduler = null;
        }
        LOG.info("parental-plugin stopped");
    }
}
