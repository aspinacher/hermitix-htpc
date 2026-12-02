package com.bb_docs.hermitix.cache;

import java.time.Duration;
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 进程内滑动窗口限流（FP-C42 降级路径）。
 *
 * <p>内存有界：整体容量上限 + 每 key 队列上限双闸门；过期记录随窗口滑出自动删除，
 * 容量超限时清除空队与陈旧 key。相比旧 lobby 计数器的硬缺陷（只增不减、无淘汰），
 * 本实现请求记录随窗口滑出自动删除。
 *
 * <p><b>P1-5 修补</b>：容量超限时仅移除「空队」不足以硬封顶——一次性命中后永不再访问的 key，
 * 其队列残留窗口外时间戳、永不排空，会随唯一身份洪水静默越过 MAX_KEYS。故溢出时
 * 同时移除「最新时间戳已滑出当前 window」的陈旧 key（整个队列视为过期）。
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
            // 空队 + 整队已滑出当前窗口（队尾时间戳早于 now-window）一律清除：
            // 后者即「一次性命中后被弃用」的 key，只清空队永远留户。
            long staleBefore = now - windowMillis;
            hits.entrySet().removeIf(entry -> {
                Deque<Long> pending = entry.getValue();
                synchronized (pending) {
                    return pending.isEmpty() || pending.peekLast() <= staleBefore;
                }
            });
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
