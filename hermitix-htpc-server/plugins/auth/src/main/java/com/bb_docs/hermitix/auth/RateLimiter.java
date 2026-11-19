package com.bb_docs.hermitix.auth;

import java.time.Instant;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * 同 IP 限速（内存计数器，FP-C12 pair 创建）。
 * 修 lobby 固定窗口/无淘汰缺陷的过渡实现：60 秒窗口 + 过期条目清理（内存有界）。
 * P2 迁 cache 插件统一限流桶（Jedis + TTL 淘汰，01 §10 / 04 L-6），此处仅进程内有效、多副本部署不共享。
 */
final class RateLimiter {

    private static final long WINDOW_SECONDS = 60L;

    private final Map<String, long[]> windows = new LinkedHashMap<>(64, 0.75f, false) {
        @Override
        protected boolean removeEldestEntry(Map.Entry<String, long[]> eldest) {
            return size() > 4096;
        }
    };

    /** 尝试计入一次；未超限返回 true，超限返回 false（调用方转 ApiException RATE_LIMITED）。 */
    synchronized boolean tryAcquire(String key, int maxPerWindow) {
        long now = Instant.now().getEpochSecond();
        windows.entrySet().removeIf(entry -> entry.getValue()[1] + WINDOW_SECONDS < now);
        long[] window = windows.computeIfAbsent(key, k -> new long[] {0L, now});
        if (window[1] + WINDOW_SECONDS < now) {
            window[0] = 0L;
            window[1] = now;
        }
        window[0] = window[0] + 1;
        return window[0] <= maxPerWindow;
    }

    /** 测试探针：当前窗口计数。 */
    synchronized long count(String key) {
        long[] window = windows.get(key);
        return window == null ? 0L : window[0];
    }
}
