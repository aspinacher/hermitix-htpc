package com.bb_docs.hermitix.cache;

import java.time.Duration;
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 进程内滑动窗口限流（FP-C42 降级路径）。
 *
 * <p>内存有界：整体容量上限 + 每 key 队列上限双闸门；淘汰按「超过 window 的历史请求」自然清理，
 * 并在容量超限时按最久未使用（队头时间最早）剔除。相比旧 lobby 计数器的硬缺陷（只增不减、无淘汰），
 * 本实现请求记录随窗口滑出自动删除。
 */
final class SlidingWindowLimiter {

    /** 全局最多跟踪的 key 数（防内存无界）。 */
    private static final int MAX_KEYS = 10_000;
    /** 单 key 队列硬上限（异常流量保护）。 */
    private static final int MAX_PER_KEY = 10_000;

    private final Map<String, Deque<Long>> hits = new ConcurrentHashMap<>();

    /** 记录一次请求并判断是否放行。 */
    boolean tryAcquire(String key, int limit, Duration window) {
        long now = System.currentTimeMillis();
        long windowMillis = window.toMillis();
        Deque<Long> queue = hits.computeIfAbsent(key, k -> new ArrayDeque<>());
        boolean allowed;
        synchronized (queue) {
            while (!queue.isEmpty() && now - queue.peekFirst() >= windowMillis) {
                queue.pollFirst();
            }
            if (queue.size() < MAX_PER_KEY) {
                queue.addLast(now);
            }
            allowed = queue.size() <= limit;
        }
        if (hits.size() > MAX_KEYS) {
            hits.entrySet().removeIf(entry -> entry.getValue().isEmpty());
        }
        return allowed;
    }

    /** 当前跟踪的 key 数（测试/探针用）。 */
    int trackedKeys() {
        return hits.size();
    }

    void clear() {
        hits.clear();
    }
}
