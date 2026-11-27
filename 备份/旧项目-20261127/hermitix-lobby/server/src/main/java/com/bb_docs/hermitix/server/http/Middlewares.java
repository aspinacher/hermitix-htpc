package com.bb_docs.hermitix.server.http;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/// 通用中间件（BiConsumer 签名：handle(ctx, next)）。
public final class Middlewares {
    private Middlewares() {}

    /// 注入 requestId。
    public static Router.Middleware requestId() {
        return (ctx, next) -> {
            ctx.attr("requestId", java.util.UUID.randomUUID().toString());
            next.run();
        };
    }

    /// JWT 鉴权。
    public static Router.Middleware auth(com.bb_docs.hermitix.server.auth.JwtService jwt) {
        return (ctx, next) -> {
            String header = ctx.raw.headers().get("Authorization");
            if (header == null || !header.startsWith("Bearer ")) {
                throw ApiException.unauthorized();
            }
            try {
                var claims = jwt.verifyAccessToken(header.substring(7));
                ctx.attr("userId", claims.getSubject());
                ctx.attr("deviceId", String.valueOf(claims.get("device")));
            } catch (RuntimeException e) {
                System.err.println("[auth] verify failed: " + e);
                throw ApiException.unauthorized();
            }
            next.run();
        };
    }

    /// 简单滑动窗口限流（按 IP，每分钟 capacity 次）。
    public static Router.Middleware rateLimit(int capacity) {
        record Slot(long[] window) {}
        var buckets = new ConcurrentHashMap<String, long[]>();
        return (ctx, next) -> {
            String ip = ctx.remoteAddress();
            long[] slot = buckets.computeIfAbsent(ip, k -> new long[2]);
            long now = System.currentTimeMillis();
            synchronized (slot) {
                if (now - slot[1] >= 60_000) {
                    slot[0] = 0;
                    slot[1] = now;
                }
                slot[0]++;
                if (slot[0] > capacity) {
                    throw ApiException.rateLimited();
                }
            }
            next.run();
        };
    }
}
