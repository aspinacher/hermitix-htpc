package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.config.AppConfig;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
import redis.clients.jedis.Jedis;
import redis.clients.jedis.JedisPool;

import java.time.Duration;

/**
 * 扫码一键登录的配对状态与 Token，基于 Redis。
 *
 * <p>流程：PC 调 createPair 得到 pairId 并展示二维码；手机 App 扫码后调 bindPair；
 * PC 轮询 pollPair 直到拿到 access_token。配对有效期由 auth.pair-ttl-seconds 配置（默认 60 秒）。
 */
public final class TokenService implements AutoCloseable {

    private static final Logger log = LoggerFactory.getLogger(TokenService.class);

    private static final String PAIR_PREFIX = "pair:";
    private static final String PAIR_RESULT_PREFIX = "pair:result:";
    private static final String TOKEN_PREFIX = "token:";
    private final Duration pairTtl;
    private static final Duration TOKEN_TTL = Duration.ofDays(7);

    private final JedisPool pool;
    private final java.security.SecureRandom random = new java.security.SecureRandom();

    /** 启动阶段 Redis 探测的最大尝试次数 */
    private static final int REDIS_START_MAX_ATTEMPTS = 10;
    /** 两次探测之间的间隔（毫秒）：容器编排下 Redis 可能尚未 accept 连接 */
    private static final long REDIS_START_RETRY_MILLIS = 3_000L;

    public TokenService(AppConfig cfg) {
        JedisPool created = new JedisPool(cfg.redisHost(), cfg.redisPort());
        this.pool = created;
        this.pairTtl = Duration.ofSeconds(Math.max(5, cfg.pairTtlSeconds()));
        waitReady();
    }

    /**
     * 启动探测：确认 Redis 真的可写，否则首次调用 pair/bind 时才暴露连接错误，
     * 表现为 {@code POST /api/auth/pair} 500。
     */
    private void waitReady() {
        Exception last = null;
        for (int attempt = 1; attempt <= REDIS_START_MAX_ATTEMPTS; attempt++) {
            try (Jedis j = pool.getResource()) {
                String pong = j.ping();
                if (pong != null) {
                    if (attempt > 1) {
                        log.info("Redis 在第 {} 次尝试后可用", attempt);
                    }
                    return;
                }
            } catch (Exception e) {
                last = e;
                log.warn("Redis 不可用（第 {}/{} 次尝试）：{}", attempt, REDIS_START_MAX_ATTEMPTS, e.toString());
                if (attempt < REDIS_START_MAX_ATTEMPTS) {
                    try {
                        Thread.sleep(REDIS_START_RETRY_MILLIS);
                    } catch (InterruptedException ie) {
                        Thread.currentThread().interrupt();
                        return;
                    }
                }
            }
        }
        throw new IllegalStateException(
                "Redis 连接失败（已重试 " + REDIS_START_MAX_ATTEMPTS + " 次）: " + last, last);
    }

    /** 创建配对，返回 pairId */
    public String createPair() {
        String pairId = newId();
        try (Jedis j = pool.getResource()) {
            j.set(PAIR_PREFIX + pairId, "pending");
            j.expire(PAIR_PREFIX + pairId, pairTtl.toSeconds());
        }
        return pairId;
    }

    /**
     * 手机端确认绑定。
     *
     * @return 新颁发的 access_token；配对不存在或已过期返回 null
     */
    public String bindPair(String pairId, String userId) {
        String pairKey = PAIR_PREFIX + pairId;
        String token = null;
        try (Jedis j = pool.getResource()) {
            if (Boolean.TRUE.equals(j.exists(pairKey))) {
                token = newId();
                j.set(TOKEN_PREFIX + token, userId == null ? "" : userId);
                j.expire(TOKEN_PREFIX + token, TOKEN_TTL.toSeconds());
                j.set(PAIR_RESULT_PREFIX + pairId, token);
                j.expire(PAIR_RESULT_PREFIX + pairId, pairTtl.toSeconds());
                j.del(pairKey);
                log.info("扫码绑定成功 pairId={} userId={}", pairId, userId);
            } else {
                log.warn("扫码绑定失败：配对不存在或已过期 pairId={}", pairId);
            }
        }
        return token;
    }

    /**
     * PC 端轮询绑定结果。
     *
     * @return pending（等待扫码）/ expired（配对失效）/ token 本身（绑定成功）
     */
    public String pollPair(String pairId) {
        try (Jedis j = pool.getResource()) {
            String result = j.get(PAIR_RESULT_PREFIX + pairId);
            if (result != null) {
                return result;
            }
            return Boolean.TRUE.equals(j.exists(PAIR_PREFIX + pairId)) ? "pending" : "expired";
        }
    }

    public boolean valid(String token) {
        if (token == null || token.isBlank()) {
            return false;
        }
        try (Jedis j = pool.getResource()) {
            return Boolean.TRUE.equals(j.exists(TOKEN_PREFIX + token));
        }
    }

    public String userOf(String token) {
        try (Jedis j = pool.getResource()) {
            return j.get(TOKEN_PREFIX + token);
        }
    }

    public void revoke(String token) {
        try (Jedis j = pool.getResource()) {
            j.del(TOKEN_PREFIX + token);
        }
    }

    /**
     * 固定分钟窗口限速（Redis INCR + 首次 EXPIRE 65s）。
     *
     * @return true = 允许；false = 超出每分钟上限（调用方返回 429）
     */
    public boolean allowRate(String bucket, int limitPerMin) {
        if (limitPerMin <= 0) {
            return true;
        }
        long window = System.currentTimeMillis() / 60_000L;
        String key = "ratelimit:" + bucket + ":" + window;
        try (Jedis j = pool.getResource()) {
            long n = j.incr(key);
            if (n == 1) {
                j.expire(key, 65);
            }
            return n <= limitPerMin;
        }
    }

    private String newId() {
        byte[] b = new byte[24];
        random.nextBytes(b);
        StringBuilder sb = new StringBuilder();
        for (byte x : b) {
            sb.append(String.format("%02x", x));
        }
        return sb.toString();
    }

    @Override
    public void close() {
        pool.close();
    }
}