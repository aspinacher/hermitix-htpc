package com.bb_docs.hermitix.server.auth;

import io.jsonwebtoken.Claims;
import io.jsonwebtoken.Jwts;
import io.jsonwebtoken.security.Keys;
import javax.crypto.SecretKey;
import java.nio.charset.StandardCharsets;
import java.time.Instant;
import java.util.Date;

/// JWT 签发/校验（jjwt，无 Spring Security）。
public class JwtService {
    private final SecretKey key;
    private final long accessTtlSecs;

    public JwtService(String secret, long accessTtlSecs) {
        this.key = Keys.hmacShaKeyFor(secret.getBytes(StandardCharsets.UTF_8));
        this.accessTtlSecs = accessTtlSecs;
    }

    public String issueAccessToken(String userId, String deviceId) {
        Instant now = Instant.now();
        return Jwts.builder()
                .subject(userId)
                .claim("device", deviceId)
                .issuedAt(Date.from(now))
                .expiration(Date.from(now.plusSeconds(accessTtlSecs)))
                .signWith(key)
                .compact();
    }

    public Claims verifyAccessToken(String token) {
        return Jwts.parser().verifyWith(key).build().parseSignedClaims(token).getPayload();
    }

    public long accessTtlSecs() { return accessTtlSecs; }
}