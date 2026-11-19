package com.bb_docs.hermitix.server.api.event;

/** 事件总线 SPI：通知型跨插件通信；订阅在插件 stop 时反注册。 */
public interface EventBus {

    <E extends ServerEvent> void publish(E event);

    <E extends ServerEvent> AutoCloseable subscribe(Class<E> type, java.util.function.Consumer<E> listener) throws Exception;
}
