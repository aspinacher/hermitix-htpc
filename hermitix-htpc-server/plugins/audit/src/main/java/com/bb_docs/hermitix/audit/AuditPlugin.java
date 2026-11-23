package com.bb_docs.hermitix.audit;

import com.bb_docs.hermitix.audit.mapper.AuditEventMapper;
import com.bb_docs.hermitix.audit.model.AuditEvent;
import com.bb_docs.hermitix.server.api.event.ServerEvent;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.Instant;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CopyOnWriteArrayList;

/**
 * CP-7 audit-plugin（P2-03）：事件消费落库 + 管理端查询。
 *
 * <p>订阅宿主单例总线（auth/插件生命周期/配置变更/媒体上传），经 ManagedEventBus
 * 虚拟线程异步落库（监听器隔离：审计故障不影响发布方）；GET /api/audit/events 管理端可查。
 */
public final class AuditPlugin implements Plugin {

    private static final ObjectMapper JSON = new ObjectMapper();
    private static final String HISTORY_TABLE = "flyway_schema_history_audit";

    private DataAccess data;
    private final List<AutoCloseable> subscriptions = new CopyOnWriteArrayList<>();

    @Override
    public void start(PluginContext ctx) {
        data = ctx.service(DataAccess.class);
        data.registerMappers(List.of(AuditEventMapper.class));
        data.migrate(List.of("classpath:db/migration"), HISTORY_TABLE);
        // 三件套断言（media M-2 教训）
        data.assertMappersRegistered(List.of(AuditEventMapper.class));

        subscribe(ctx, ServerEvent.UserLoggedIn.class, event -> record("UserLoggedIn",
                event.userId(), Map.of("device", String.valueOf(event.deviceId()))));
        // 自审：vision 破坏性操作审计（轮 219——此前仅登录事件有痕迹）
        subscribe(ctx, ServerEvent.PhotoDeleted.class, event -> record("PhotoDeleted",
                event.actorUserId(), Map.of("photoId", event.photoId())));
        subscribe(ctx, ServerEvent.GalleryDeleted.class, event -> record("GalleryDeleted",
                event.actorUserId(), Map.of("galleryId", event.galleryId())));
        subscribe(ctx, ServerEvent.TagDeleted.class, event -> record("TagDeleted",
                event.actorUserId(), Map.of("tagId", event.tagId())));
        subscribe(ctx, ServerEvent.AlbumDeleted.class, event -> record("AlbumDeleted",
                event.actorUserId(), Map.of("albumId", event.albumId())));
        subscribe(ctx, ServerEvent.PluginStarted.class, event -> record("PluginStarted",
                null, Map.of("pluginId", event.pluginId(), "version", String.valueOf(event.version()))));
        subscribe(ctx, ServerEvent.PluginStopped.class, event -> record("PluginStopped",
                null, Map.of("pluginId", event.pluginId())));
        subscribe(ctx, ServerEvent.ConfigChanged.class, event -> record("ConfigChanged",
                null, Map.of("pluginId", event.pluginId(), "key", String.valueOf(event.key()))));
        subscribe(ctx, ServerEvent.MediaUploaded.class, event -> record("MediaUploaded",
                event.userId(), Map.of("objectKey", String.valueOf(event.objectKey()), "size", event.size())));

        AuditEndpoints.register(ctx.router(), data, ctx.service(com.bb_docs.hermitix.server.api.spi.AuthService.class));

        ctx.registerHealth(new HealthCheck() {
            @Override
            public String name() {
                return "audit";
            }

            @Override
            public HealthResult check() {
                long total = data.mapper(AuditEventMapper.class).count();
                Map<String, Object> metrics = Map.of("events", total);
                return new HealthResult(State.UP, "audit ok", metrics);
            }
        });
    }

    private <E extends ServerEvent> void subscribe(PluginContext ctx, Class<E> type,
                                                   java.util.function.Consumer<E> handler) {
        try {
            subscriptions.add(ctx.events().subscribe(type, handler));
        } catch (Exception subscribeFailure) {
            System.getLogger("audit-plugin").log(System.Logger.Level.WARNING,
                    "订阅 " + type.getSimpleName() + " 失败: " + subscribeFailure.getMessage());
        }
    }

    private void record(String eventType, String actorUserId, Map<String, Object> detail) {
        try {
            String detailJson = JSON.writeValueAsString(detail);
            data.mapper(AuditEventMapper.class)
                    .insert(new AuditEvent(null, eventType, actorUserId, detailJson, Instant.now()));
        } catch (Exception failure) {
            // 审计落库失败只记日志，不反噬业务（监听器隔离之外的兜底）
            System.getLogger("audit-plugin").log(System.Logger.Level.WARNING,
                    "审计落库失败: " + failure);
        }
    }

    @Override
    public void stop() {
        for (AutoCloseable sub : subscriptions) {
            try {
                sub.close();
            } catch (Exception ignored) {
                // 反注册失败不影响停机
            }
        }
        subscriptions.clear();
    }
}
