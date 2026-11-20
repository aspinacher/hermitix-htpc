package com.bb_docs.hermitix.cache;

import com.bb_docs.hermitix.server.api.spi.CacheService;
import org.junit.jupiter.api.Test;
import redis.clients.jedis.DefaultJedisClientConfig;
import redis.clients.jedis.HostAndPort;
import redis.clients.jedis.JedisPool;
import redis.clients.jedis.JedisPoolConfig;

import java.time.Duration;

import static org.junit.jupiter.api.Assertions.*;

/**
 * CP-4 降级路径（Redis 不可达）：available=false 时读 null、写 no-op、incr 0、限流走内存窗口。
 * 指向本机一个必然无人监听的端口，hermetic 不依赖真实 Redis。
 */
class CacheServiceDegradeTest {

    private static CacheService unavailableService() {
        JedisPoolConfig cfg = new JedisPoolConfig();
        cfg.setTestOnBorrow(false);
        JedisPool pool = new JedisPool(cfg,
                new HostAndPort("127.0.0.1", 6390),
                DefaultJedisClientConfig.builder().connectionTimeoutMillis(400).socketTimeoutMillis(400).build());
        return new CacheServiceImpl(pool);
    }

    @Test
    void readsAndWritesAreSafeWhenRedisDown() {
        CacheService cache = unavailableService();
        assertFalse(cache.available(), "端口 6390 无监听，应为不可用");
        assertNull(cache.get("cache:test:k", String.class), "不可用时读返回 null");
        cache.set("cache:test:k", "v", Duration.ofSeconds(60));
        cache.del("cache:test:k");
        assertEquals(0L, cache.incr("cache:test:k", Duration.ofSeconds(60)), "不可用时 incr 返回 0");
    }

    @Test
    void rateLimitDegradesToMemoryWindow() {
        CacheService cache = unavailableService();
        assertTrue(cache.allow("cache:test:rl", 1, Duration.ofMillis(500)), "降级后第 1 次放行");
        assertFalse(cache.allow("cache:test:rl", 1, Duration.ofMillis(500)), "降级后窗口内第 2 次拒绝");
    }
}
