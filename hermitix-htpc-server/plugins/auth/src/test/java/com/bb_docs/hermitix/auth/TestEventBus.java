package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.event.EventBus;
import com.bb_docs.hermitix.server.api.event.ServerEvent;

import java.util.ArrayList;
import java.util.List;
import java.util.function.Consumer;

/** 测试用事件总线：记录 publish，供 UserLoggedIn 断言。 */
final class TestEventBus implements EventBus {

    private final List<ServerEvent> published = new ArrayList<>();

    @Override
    public <E extends ServerEvent> void publish(E event) {
        published.add(event);
    }

    @Override
    public <E extends ServerEvent> AutoCloseable subscribe(Class<E> type, Consumer<E> listener) {
        return () -> {
        };
    }

    List<ServerEvent> published() {
        return published;
    }
}
