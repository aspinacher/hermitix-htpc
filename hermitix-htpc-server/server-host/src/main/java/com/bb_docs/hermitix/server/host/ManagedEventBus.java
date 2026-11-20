package com.bb_docs.hermitix.server.host;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;

import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.Consumer;

/**
 * 宿主唯一事件总线（CP-9 / P2-02）：
 * <ul>
 *   <li>虚拟线程异步派发（每事件每监听器一个任务）；</li>
 *   <li><b>监听器隔离</b>：单监听器抛错只计失败，不影响其他监听器与发布方；</li>
 *   <li><b>版本防护</b>（FP-C92）：schemaVersion <= 0 拒发；</li>
 *   <li>订阅返回 AutoCloseable（防悬挂）；支持按属主（pluginId）批量反注册；</li>
 *   <li>统计：published/delivered/failed（宿主 /metrics 可后续暴露）。</li>
 * </ul>
 * 单例语义：event-plugin 仅把本实例注册进 ServiceRegistry（契约可见），派发始终走同一实例——
 * 避免「先启动者订阅旧总线、后启动者发布新总线」的分裂。
 */
public final class ManagedEventBus implements EventBus {

    private final Map<String, List<Subscription>> listeners = new ConcurrentHashMap<>();
    private final ExecutorService executor = Executors.newVirtualThreadPerTaskExecutor();
    private final AtomicLong published = new AtomicLong();
    private final AtomicLong delivered = new AtomicLong();
    private final AtomicLong failed = new AtomicLong();
    private volatile boolean closed;

    @Override
    public <E extends ServerEvent> void publish(E event) {
        if (event == null) {
            return;
        }
        if (event.schemaVersion() <= 0) {
            throw new IllegalArgumentException("事件 schemaVersion 必须 > 0: " + event.getClass().getSimpleName());
        }
        published.incrementAndGet();
        for (Map.Entry<String, List<Subscription>> entry : listeners.entrySet()) {
            for (Subscription sub : entry.getValue()) {
                if (sub.type().isInstance(event)) {
                    executor.execute(() -> deliver(sub, event));
                }
            }
        }
    }

    @SuppressWarnings("unchecked")
    private <E extends ServerEvent> void deliver(Subscription sub, E event) {
        try {
            ((Consumer<E>) sub.listener()).accept(event);
            delivered.incrementAndGet();
        } catch (Throwable failure) {
            failed.incrementAndGet();
            System.getLogger(ManagedEventBus.class.getName()).log(
                    System.Logger.Level.WARNING,
                    "事件监听器执行失败（已隔离，不影响其他监听器）: " + sub.owner() + " / " + failure);
        }
    }

    @Override
    @SuppressWarnings("unchecked")
    public <E extends ServerEvent> AutoCloseable subscribe(Class<E> type, Consumer<E> listener) throws Exception {
        return subscribe("host", type, listener);
    }

    /** 带属主的订阅（属主一般传 pluginId，stop 时按属主批量反注册）。 */
    public <E extends ServerEvent> AutoCloseable subscribe(String owner, Class<E> type, Consumer<E> listener) {
        Subscription sub = new Subscription(owner, type, listener);
        listeners.computeIfAbsent(owner, k -> new CopyOnWriteArrayList<>()).add(sub);
        return () -> {
            List<Subscription> subs = listeners.get(owner);
            if (subs != null) {
                subs.remove(sub);
            }
        };
    }

    /** 插件停机：反注册该插件全部监听器（CP-9 验收：stop 后不再收到事件）。 */
    public void unregisterPlugin(String owner) {
        listeners.remove(owner);
    }

    public long published() {
        return published.get();
    }

    public long delivered() {
        return delivered.get();
    }

    public long failed() {
        return failed.get();
    }

    public int listenerCount() {
        return listeners.values().stream().mapToInt(List::size).sum();
    }

    public void close() {
        closed = true;
        listeners.clear();
        executor.shutdown();
    }

    private record Subscription(String owner, Class<? extends ServerEvent> type, Consumer<? extends ServerEvent> listener) {
    }
}
