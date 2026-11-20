package com.bb_docs.hermitix.cache;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.spi.CacheService;
import redis.clients.jedis.HostAndPort;
import redis.clients.jedis.JedisPool;
import redis.clients.jedis.JedisPoolConfig;
import redis.clients.jedis.DefaultJedisClientConfig;

import java.time.Duration;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * CP-4 cache-plugin：Redis 缓存 + 限流（docs/03 CP-4）。
 *
 * <p>启动探测 10×3s（保留 media 语义）：失败不阻断宿主启动，以降级模式注册服务
 * （{@link CacheService#available()}=false），业务走 DB 兜底——这是 auth 吊销表校验的硬性验收点。
 */
public final class CachePlugin implements Plugin {

    private static final int PROBE_ATTEMPTS = 10;
    private static final Duration PROBE_INTERVAL = Duration.ofSeconds(3);

    private CacheServiceImpl service;

    @Override
    public void start(PluginContext ctx) {
        String host = ctx.config().get(ctx.pluginId(), "redis.host", "redis");
        int port = Integer.parseInt(ctx.config().get(ctx.pluginId(), "redis.port", "6379"));
        String user = ctx.config().get(ctx.pluginId(), "redis.username", "");
        String password = ctx.config().get(ctx.pluginId(), "redis.password", "");
        int database = Integer.parseInt(ctx.config().get(ctx.pluginId(), "redis.database", "0"));

        JedisPoolConfig poolConfig = new JedisPoolConfig();
        poolConfig.setMaxTotal(16);
        poolConfig.setMaxIdle(8);
        poolConfig.setMinIdle(2);
        poolConfig.setTestOnBorrow(true);

        DefaultJedisClientConfig clientConfig = DefaultJedisClientConfig.builder()
                .connectionTimeoutMillis(2000)
                .socketTimeoutMillis(2000)
                .user(user == null || user.isBlank() ? null : user)
                .password(password == null || password.isBlank() ? null : password)
                .database(database)
                .build();
        JedisPool pool = new JedisPool(poolConfig, new HostAndPort(host, port), clientConfig);

        service = new CacheServiceImpl(pool);
        int attempts = 0;
        while (!service.probe() && attempts++ < PROBE_ATTEMPTS) {
            try {
                Thread.sleep(PROBE_INTERVAL.toMillis());
            } catch (InterruptedException interrupted) {
                Thread.currentThread().interrupt();
                break;
            }
        }
        if (!service.available()) {
            System.getLogger("cache-plugin").log(System.Logger.Level.WARNING,
                    "Redis 探测 " + PROBE_ATTEMPTS + " 次均失败，以降级模式注册（业务走 DB 兜底）");
        }

        ctx.registerService(CacheService.class, service);

        ctx.registerHealth(new HealthCheck() {
            @Override
            public String name() {
                return "cache";
            }

            @Override
            public HealthResult check() {
                Map<String, Object> metrics = new LinkedHashMap<>();
                metrics.put("available", service.available());
                metrics.put("poolActive", pool.getNumActive());
                metrics.put("poolIdle", pool.getNumIdle());
                if (service.probe()) {
                    return new HealthResult(State.UP, "redis ok", metrics);
                }
                return new HealthResult(State.UP, "redis 不可用（降级运行，业务走 DB 兜底）", metrics);
            }
        });
    }

    @Override
    public void stop() {
        if (service != null) {
            service.close();
        }
    }
}
