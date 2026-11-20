package com.bb_docs.hermitix.event;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;

/**
 * CP-9 event-plugin（P2-02）：事件总线契约化。
 *
 * <p><b>设计要点（防总线分裂）</b>：派发必须走同一实例。宿主在启动期创建唯一总线
 * （server-host ManagedEventBus：监听器隔离/版本防护/属主反注册），本插件<b>不另建总线</b>，
 * 只把 ctx.events()（即宿主实例）注册进 ServiceRegistry——使 `ctx.service(EventBus.class)`
 * 契约可见，并提供健康探针。早于/晚于本插件启动的插件经 ctx.events() 拿到的是同一实例。
 */
public final class EventPlugin implements Plugin {

    @Override
    public void start(PluginContext ctx) {
        EventBus shared = ctx.events();
        ctx.registerService(EventBus.class, shared);

        ctx.registerHealth(new HealthCheck() {
            @Override
            public String name() {
                return "event";
            }

            @Override
            public HealthResult check() {
                return new HealthResult(State.UP, "event bus running (host singleton)", java.util.Map.of());
            }
        });
    }

    @Override
    public void stop() {
        // 总线实例归宿主持有，插件停机不关闭（宿主停机统一收口）
    }
}
