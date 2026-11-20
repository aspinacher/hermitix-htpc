package com.bb_docs.hermitix.cache;

import com.bb_docs.hermitix.server.api.spi.CacheService;
import com.fasterxml.jackson.databind.ObjectMapper;
import redis.clients.jedis.Jedis;
import redis.clients.jedis.JedisPool;
import redis.clients.jedis.JedisPoolConfig;
import redis.clients.jedis.exceptions.JedisException;

import java.time.Duration;
import java.util.logging.Logger;

/**
 * CP-4 缓存门面实现：
 * <ul>
 *   <li>JedisPool 单例 + Jackson 序列化；</li>
 *   <li>降级：Redis 不可用时 {@link #available()} false，读返回 null、写 no-op、
 *       限流降级为进程内滑动窗口（{@link SlidingWindowLimiter}），业务不中断；</li>
 *   <li>启动探测由插件完成（10×3s，保留 media 语义），实现类只负责探活。</li>
 * </ul>
 */
public final class CacheServiceImpl implements CacheService {

    private static final Logger LOG = Logger.getLogger(CacheServiceImpl.class.getName());
    private static final ObjectMapper JSON = new ObjectMapper();

    private final JedisPool pool;
    private final SlidingWindowLimiter fallbackLimiter = new SlidingWindowLimiter();
    private volatile boolean available;

    public CacheServiceImpl(JedisPool pool) {
        this.pool = pool;
        this.available = probe();
    }

    /** 运行期探活（PING）；失败只置不可用，不抛异常（降级是设计内行为）。 */
    public boolean probe() {
        try (Jedis jedis = pool.getResource()) {
            available = "PONG".equalsIgnoreCase(jedis.ping());
        } catch (JedisException | IllegalStateException failure) {
            available = false;
            LOG.warning(() -> "cache-plugin: Redis 探活失败（降级运行）: " + failure.getMessage());
        }
        return available;
    }

    @Override
    public boolean available() {
        return available;
    }

    @Override
    public <T> T get(String key, Class<T> type) {
        if (!available) {
            return null;
        }
        try (Jedis jedis = pool.getResource()) {
            String raw = jedis.get(key);
            if (raw == null) {
                return null;
            }
            try {
                return JSON.readValue(raw, type);
            } catch (Exception parseFailure) {
                // 反序列化失败按未命中并清掉脏数据，避免每次命中都要抛异常
                jedis.del(key);
                return null;
            }
        } catch (JedisException failure) {
            LOG.warning(() -> "cache-plugin: get 失败（按未命中）: " + failure.getMessage());
            return null;
        }
    }

    @Override
    public void set(String key, Object value, Duration ttl) {
        if (!available || value == null || ttl == null || ttl.isNegative() || ttl.isZero()) {
            return;
        }
        try (Jedis jedis = pool.getResource()) {
            jedis.setex(key, ttl.toSeconds(), JSON.writeValueAsString(value));
        } catch (Exception failure) {
            LOG.warning(() -> "cache-plugin: set 失败（忽略）: " + failure.getMessage());
        }
    }

    @Override
    public void del(String key) {
        if (!available) {
            return;
        }
        try (Jedis jedis = pool.getResource()) {
            jedis.del(key);
        } catch (Exception failure) {
            LOG.warning(() -> "cache-plugin: del 失败（忽略）: " + failure.getMessage());
        }
    }

    @Override
    public long incr(String key, Duration ttl) {
        if (!available) {
            return 0L;
        }
        try (Jedis jedis = pool.getResource()) {
            long value = jedis.incr(key);
            if (value == 1L && ttl != null && !ttl.isZero() && !ttl.isNegative()) {
                jedis.expire(key, ttl.toSeconds());
            }
            return value;
        } catch (Exception failure) {
            LOG.warning(() -> "cache-plugin: incr 失败（返回 0）: " + failure.getMessage());
            return 0L;
        }
    }

    @Override
    public boolean allow(String key, int limit, Duration window) {
        if (limit <= 0) {
            return false;
        }
        if (!available) {
            return fallbackLimiter.tryAcquire(key, limit, window);
        }
        try (Jedis jedis = pool.getResource()) {
            String windowKey = "rl:" + key;
            long count = jedis.incr(windowKey);
            if (count == 1L) {
                jedis.expire(windowKey, Math.max(1, window.toSeconds()));
            }
            return count <= limit;
        } catch (Exception failure) {
            LOG.warning(() -> "cache-plugin: allow 失败（降级内存窗口）: " + failure.getMessage());
            return fallbackLimiter.tryAcquire(key, limit, window);
        }
    }

    /** 关闭连接池（插件 stop 时调用）。 */
    public void close() {
        try {
            pool.close();
        } catch (Exception ignored) {
            // 关闭失败不影响停机
        }
    }
}
