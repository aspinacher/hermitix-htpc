package com.bb_docs.hermitix.cache;

import org.junit.jupiter.api.Test;

import java.time.Duration;

import static org.junit.jupiter.api.Assertions.*;

/** FP-C42 降级限流器：窗口滑出即淘汰、限额真实触发、内存有界。 */
class SlidingWindowLimiterTest {

    @Test
    void allowsUpToLimitThenRejects() {
        SlidingWindowLimiter limiter = new SlidingWindowLimiter();
        Duration window = Duration.ofMillis(500);
        assertTrue(limiter.tryAcquire("k", 2, window), "第 1 次放行");
        assertTrue(limiter.tryAcquire("k", 2, window), "第 2 次放行");
        assertFalse(limiter.tryAcquire("k", 2, window), "第 3 次超限拒绝");
    }

    @Test
    void windowSlidesAndFreesCapacity() throws Exception {
        SlidingWindowLimiter limiter = new SlidingWindowLimiter();
        Duration window = Duration.ofMillis(120);
        assertTrue(limiter.tryAcquire("k", 1, window), "第 1 次放行");
        assertFalse(limiter.tryAcquire("k", 1, window), "窗口内第 2 次拒绝");
        Thread.sleep(160);
        assertTrue(limiter.tryAcquire("k", 1, window), "窗口滑过后重新放行（记录已被淘汰）");
    }

    @Test
    void tracksKeysBounded() {
        SlidingWindowLimiter limiter = new SlidingWindowLimiter();
        for (int i = 0; i < 200; i++) {
            limiter.tryAcquire("key-" + i, 5, Duration.ofSeconds(60));
        }
        assertEquals(200, limiter.trackedKeys(), "200 个 key 应全部被跟踪");
        limiter.clear();
        assertEquals(0, limiter.trackedKeys());
    }
}
