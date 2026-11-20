package com.bb_docs.hermitix.server.host;

import com.bb_docs.hermitix.server.api.event.ServerEvent;
import org.junit.jupiter.api.Test;

import java.time.Instant;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

import static org.junit.jupiter.api.Assertions.*;

/** CP-9 验收：异步投递、监听器隔离、版本防护、属主反注册（stop 后不再收到事件）。 */
class ManagedEventBusTest {

    private static ServerEvent.UserLoggedIn login(String userId) {
        return new ServerEvent.UserLoggedIn(userId, "device", Instant.now());
    }

    @Test
    void deliversAsyncToSubscriber() throws Exception {
        ManagedEventBus bus = new ManagedEventBus();
        CountDownLatch latch = new CountDownLatch(1);
        AtomicReference<String> got = new AtomicReference<>();
        try (AutoCloseable sub = bus.subscribe("p1", ServerEvent.UserLoggedIn.class, e -> {
            got.set(e.userId());
            latch.countDown();
        })) {
            bus.publish(login("42"));
            assertTrue(latch.await(3, TimeUnit.SECONDS), "3 秒内应收到异步投递");
            assertEquals("42", got.get());
            assertEquals(1, bus.published());
            assertEquals(1, bus.delivered());
        }
    }

    @Test
    void isolatesFailingListener() throws Exception {
        ManagedEventBus bus = new ManagedEventBus();
        CountDownLatch ok = new CountDownLatch(1);
        bus.subscribe("bad", ServerEvent.UserLoggedIn.class, e -> { throw new IllegalStateException("boom"); });
        bus.subscribe("good", ServerEvent.UserLoggedIn.class, e -> ok.countDown());
        bus.publish(login("7"));
        assertTrue(ok.await(3, TimeUnit.SECONDS), "坏监听器不应影响好监听器");
        Thread.sleep(150);
        assertEquals(1, bus.failed(), "失败应被隔离计数");
        assertEquals(1, bus.delivered(), "好监听器应正常计一次投递");
    }

    @Test
    void unregisterPluginStopsDelivery() throws Exception {
        ManagedEventBus bus = new ManagedEventBus();
        AtomicInteger count = new AtomicInteger();
        bus.subscribe("victim", ServerEvent.UserLoggedIn.class, e -> count.incrementAndGet());
        bus.unregisterPlugin("victim");
        bus.publish(login("9"));
        Thread.sleep(200);
        assertEquals(0, count.get(), "反注册后不应再收到事件");
        assertEquals(0, bus.listenerCount());
    }

    @Test
    void closeReleasesAll() {
        ManagedEventBus bus = new ManagedEventBus();
        bus.subscribe("a", ServerEvent.UserLoggedIn.class, e -> { });
        bus.close();
        assertEquals(0, bus.listenerCount(), "close 应清空监听");
    }
}
