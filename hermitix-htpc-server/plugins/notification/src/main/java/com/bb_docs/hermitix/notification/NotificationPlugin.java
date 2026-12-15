package com.bb_docs.hermitix.notification;

import com.bb_docs.hermitix.notification.mapper.NotificationMapper;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;
import java.util.Map;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;

/**
 * COM-05 通知中心插件（设计 §5.1 选 a：独立插件，骨架照抄 audit 消费模式 AuditPlugin:36-111）。
 *
 * <p>启动序列：registerMappers → Flyway V1（独立 history 表 flyway_schema_history_notification）→
 * 三件套断言 → 逐事件订阅（ServerEvent→notification 行，失败隔离）→ 端点装配（仅 guard，
 * 通知=用户端个人资源不加权限点）→ 健康登记（计数指标）→ 保留期清理调度（§3.3：每日一次，≤0 停用）。
 * 停机：逆序反注册订阅 + 关调度器。
 *</p>
 * <p>不订阅 ConfigChanged/PluginStarted/PluginStopped：默认静默（设计 §5.2 白名单语义，admin 广播
 * 预留 B5）——不建无效订阅面。vision 相册解锁复用 UserLoggedIn（deviceId="album:" 前缀）在映射侧过滤。</p>
 */
public final class NotificationPlugin implements Plugin {

    private static final Logger LOG = LoggerFactory.getLogger(NotificationPlugin.class);
    private static final String HISTORY_TABLE = "flyway_schema_history_notification";

    private DataAccess data;
    private NotificationStore store;
    private final List<AutoCloseable> subscriptions = new CopyOnWriteArrayList<>();
    private ScheduledExecutorService retentionScheduler;

    @Override
    public void start(PluginContext ctx) {
        data = ctx.service(DataAccess.class);
        NotificationConfig cfg = NotificationConfig.load(ctx.config(), ctx.pluginId());
        data.registerMappers(List.of(NotificationMapper.class));
        data.migrate(List.of("classpath:db/migration"), HISTORY_TABLE);
        // 三件套断言（media M-2 教训，AuditPlugin:40 同款）
        data.assertMappersRegistered(List.of(NotificationMapper.class));

        store = new NotificationStore(data, cfg);

        // 回收站三事件（COM-05 新增；G5 主路径=TrashPurgeSoon）
        subscribe(ctx, ServerEvent.TrashCreated.class, e -> store.deliver(NotificationMapping.from(e)));
        subscribe(ctx, ServerEvent.TrashPurgeSoon.class, e -> store.deliver(NotificationMapping.from(e)));
        subscribe(ctx, ServerEvent.PurgeCompleted.class, e -> store.deliver(NotificationMapping.from(e)));
        // 既有事件消费（与 audit 同源事件流，无新增耦合）
        subscribe(ctx, ServerEvent.PhotoDeleted.class, e -> store.deliver(NotificationMapping.from(e)));
        subscribe(ctx, ServerEvent.GalleryDeleted.class, e -> store.deliver(NotificationMapping.from(e)));
        subscribe(ctx, ServerEvent.TagDeleted.class, e -> store.deliver(NotificationMapping.from(e)));
        subscribe(ctx, ServerEvent.AlbumDeleted.class, e -> store.deliver(NotificationMapping.from(e)));
        subscribe(ctx, ServerEvent.AlbumPasswordChanged.class, e -> store.deliver(NotificationMapping.from(e)));
        subscribe(ctx, ServerEvent.UserLoggedIn.class, e -> store.deliver(NotificationMapping.from(e)));
        subscribe(ctx, ServerEvent.MediaUploaded.class, e -> store.deliver(NotificationMapping.from(e)));

        NotificationEndpoints.register(ctx.router(), store, ctx.auth());

        ctx.registerHealth(new HealthCheck() {
            @Override
            public String name() {
                return "notification";
            }

            @Override
            public HealthResult check() {
                Map<String, Object> metrics = Map.of("notifications", store.totalCount());
                return new HealthResult(State.UP, "notification ok", metrics);
            }
        });

        startRetentionScheduler(cfg);
        LOG.info("notification-plugin started (id={}, routes registered)", ctx.pluginId());
    }

    /** 订阅（失败只记日志不阻断启动——AuditPlugin:83-86 同款）。 */
    private <E extends ServerEvent> void subscribe(PluginContext ctx, Class<E> type, Consumer<E> handler) {
        try {
            subscriptions.add(ctx.events().subscribe(type, handler));
        } catch (Exception subscribeFailure) {
            LOG.warn("订阅 {} 失败: {}", type.getSimpleName(), String.valueOf(subscribeFailure.getMessage()));
        }
    }

    /** 保留期清理调度（§3.3：scheduleWithFixedDelay 每日一次，启动 5 分钟后首跑；≤0 停用——vision/docs 同款形态）。 */
    private void startRetentionScheduler(NotificationConfig cfg) {
        int intervalHours = cfg.purgeIntervalHours();
        if (intervalHours <= 0) {
            LOG.info("notification retention purge disabled (notification.purge-interval-hours={})", intervalHours);
            return;
        }
        this.retentionScheduler = Executors.newSingleThreadScheduledExecutor(r -> {
            Thread t = new Thread(r, "notification-retention-purge");
            t.setDaemon(true);
            return t;
        });
        this.retentionScheduler.scheduleWithFixedDelay(() -> {
            try {
                int deleted = store.purgeExpiredRetention();
                if (deleted > 0) {
                    LOG.info("notification retention: 清理到期通知 {} 条", deleted);
                }
            } catch (RuntimeException failure) {
                LOG.warn("notification retention: 清理任务异常（{}）", String.valueOf(failure.getMessage()));
            }
        }, 300L, TimeUnit.HOURS.toSeconds(intervalHours), TimeUnit.SECONDS);
    }

    @Override
    public void stop() {
        for (AutoCloseable sub : subscriptions) {
            try {
                sub.close();
            } catch (Exception ignored) {
                // 反注册失败不影响停机（AuditPlugin 同款）
            }
        }
        subscriptions.clear();
        if (retentionScheduler != null) {
            retentionScheduler.shutdownNow();
            retentionScheduler = null;
        }
        LOG.info("notification-plugin stopped");
    }
}
