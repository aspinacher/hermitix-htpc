package com.bb_docs.hermitix.server.host;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;

import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.Executor;
import java.util.concurrent.Executors;
import java.util.function.Consumer;

/** 进程内事件总线：虚拟线程异步派发；订阅返回 AutoCloseable（防悬挂监听，01 §6）。 */
public final class InMemoryEventBus implements EventBus {

    private final Map<Class<?>, List<Consumer<? extends ServerEvent>>> listeners = new ConcurrentHashMap<>();
    private final Executor executor = Executors.newVirtualThreadPerTaskExecutor();

    @Override
    @SuppressWarnings("unchecked")
    public <E extends ServerEvent> void publish(E event) {
        listeners.forEach((type, consumers) -> {
            if (type.isInstance(event)) {
                for (Consumer<? extends ServerEvent> consumer : consumers) {
                    executor.execute(() -> ((Consumer<E>) consumer).accept(event));
                }
            }
        });
    }

    @Override
    public <E extends ServerEvent> AutoCloseable subscribe(Class<E> type, Consumer<E> listener) throws Exception {
        listeners.computeIfAbsent(type, k -> new CopyOnWriteArrayList<>()).add(listener);
        return () -> listeners.getOrDefault(type, List.of()).remove(listener);
    }
}
