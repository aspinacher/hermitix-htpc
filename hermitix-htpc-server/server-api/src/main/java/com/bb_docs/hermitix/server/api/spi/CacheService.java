package com.bb_docs.hermitix.server.api.spi;

import java.time.Duration;

/**
 * 缓存 SPI（CP-4 / FP-C41~C42）：进程内统一的 Redis 门面。
 *
 * <p>约定（docs/03 CP-4）：
 * <ul>
 *   <li>key 规范 {@code <plugin>:<domain>:<key>}，由调用方拼好传入；</li>
 *   <li>TTL 必填（写操作一律带过期，禁永久 key）；</li>
 *   <li><b>降级开关</b>：{@link #available()} 为 false 时 Redis 不可用，调用方须走数据库兜底，
 *       不允许因缓存故障中断业务（auth 吊销表校验是硬性验收点）。</li>
 * </ul>
 */
public interface CacheService {

    /** Redis 是否可用（启动探测 + 运行期探活；false 时所有操作走降级路径）。 */
    boolean available();

    /** 读缓存；未命中/不可用返回 null。反序列化失败按未命中处理并删除该 key。 */
    <T> T get(String key, Class<T> type);

    /** 写缓存（Jackson 序列化，带 TTL）。Redis 不可用时为 no-op。 */
    void set(String key, Object value, Duration ttl);

    /** 删 key。Redis 不可用时为 no-op。 */
    void del(String key);

    /** 原子自增并设置过期（限流/计数场景）；key 不存在时从 1 开始。 */
    long incr(String key, Duration ttl);

    /**
     * 滑动窗口限流（FP-C42，修 lobby 无淘汰缺陷）：window 内超过 limit 返回 false。
     * Redis 不可用时自动降级为进程内滑动窗口（内存有界，按 key 最近一次使用淘汰）。
     */
    boolean allow(String key, int limit, Duration window);
}
