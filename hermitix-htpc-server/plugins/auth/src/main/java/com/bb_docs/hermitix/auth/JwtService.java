package com.bb_docs.hermitix.auth;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import io.jsonwebtoken.Claims;
import io.jsonwebtoken.Jwts;
import io.jsonwebtoken.security.Keys;

import javax.crypto.SecretKey;
import java.nio.charset.StandardCharsets;
import java.time.Instant;
import java.util.Date;
import java.util.List;

/**
 * access token（JWT HS256）签发与验签（FP-C11）。
 * 声明：sub=userId、device、roles、jti、sid（会话 id，撤销/会话有效性联动用；CP-1 最小集之外的实现必需项）、exp。
 * 密钥 plugins.auth-plugin.jwt-secret（L-12：强制注入，< 32 字节快速失败，无默认值）。
 */
final class JwtService {

    private final SecretKey key;
    private final long accessTtlMinutes;

    JwtService(String secret, long accessTtlMinutes) {
        if (secret == null || secret.isBlank()) {
            throw new ApiException(ErrorCode.INTERNAL,
                    "auth-plugin: 缺少必填配置 jwt-secret（plugins.auth-plugin.jwt-secret，生产强制注入）");
        }
        byte[] raw = secret.getBytes(StandardCharsets.UTF_8);
        if (raw.length < 32) {
            throw new ApiException(ErrorCode.INTERNAL,
                    "auth-plugin: jwt-secret 长度不足 32 字节（HS256 最小密钥），当前 " + raw.length + " 字节");
        }
        this.key = Keys.hmacShaKeyFor(raw);
        this.accessTtlMinutes = accessTtlMinutes;
    }

    String issue(String userId, String device, List<String> roles, String jti, String sessionId) {
        Instant exp = Instant.now().plusSeconds(accessTtlMinutes * 60L);
        return Jwts.builder()
                .subject(userId)
                .claim("device", device == null ? "unknown" : device)
                .claim("roles", List.copyOf(roles))
                .claim("jti", jti)
                .claim("sid", sessionId)
                .expiration(Date.from(exp))
                .signWith(key)
                .compact();
    }

    /** 验签 + 过期校验；失败统一转 ApiException(UNAUTHORIZED)。 */
    Claims parse(String token) {
        if (token == null || token.isBlank()) {
            throw ApiException.unauthorized("access token 为空");
        }
        try {
            return Jwts.parser().verifyWith(key).build().parseSignedClaims(token).getPayload();
        } catch (Exception failure) {
            // 对外只给通用文案，内部细节进 debug 日志（避免向调用方泄露解析栈）
            org.slf4j.LoggerFactory.getLogger(JwtService.class)
                    .debug("access token 验签失败: {}", String.valueOf(failure.getMessage()));
            throw ApiException.unauthorized("access token 无效或已过期");
        }
    }

    long accessTtlSeconds() {
        return accessTtlMinutes * 60L;
    }

    Claims parseAllowExpired(String token) {
        // 预留给审计扩展；当前实现与 parse 一致（过期即拒）。
        return parse(token);
    }
}
