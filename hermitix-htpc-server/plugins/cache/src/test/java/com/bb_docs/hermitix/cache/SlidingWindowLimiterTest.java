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

    /**
     * P1-5 修补回归：容量超限时，除空队外还须清「整队已滑出当前 window」的陈旧 key
     * ——否则一次性命中后被弃用的 key（队内残留窗口外时间戳）会静默越过 MAX_KEYS。
     *
     * <p>window 全程统一（对齐生产：CacheServiceImpl 由配置统一下发同一 window），
     * 陈旧判别以当前 window 为准。
     */
    @Test
    void staleKeysPrunedWhenOverCap() throws Exception {
        SlidingWindowLimiter limiter = new SlidingWindowLimiter();
        Duration window = Duration.ofSeconds(2);
        for (int i = 0; i < 600; i++) {
            limiter.tryAcquire("stale-" + i, 5, window);
        }
        Thread.sleep(2200); // 陈旧 key 的窗口全部滑过
        for (int i = 0; i < 10_001; i++) {
            limiter.tryAcquire("fresh-" + i, 5, window);
        }
        assertEquals(10_001, limiter.trackedKeys(),
                "陈旧 key 应随溢出清除，仅留窗口内的活跃 key");
    }
}
