package com.bb_docs.hermitix.server.auth;

import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;

class JwtServiceTest {
    private final JwtService svc = new JwtService("test-secret-0123456789abcdef0123456789abcdef", 60);

    @Test
    void roundtrip() {
        String token = svc.issueAccessToken("u1", "d1");
        var claims = svc.verifyAccessToken(token);
        assertEquals("u1", claims.getSubject());
        assertEquals("d1", String.valueOf(claims.get("device")));
    }

    @Test
    void rejectsGarbage() {
        assertThrows(Exception.class, () -> svc.verifyAccessToken("not-a-jwt"));
    }

    @Test
    void rejectsWrongKey() {
        JwtService other = new JwtService("another-secret-0123456789abcdef0123456789", 60);
        String token = other.issueAccessToken("u1", "d1");
        assertThrows(Exception.class, () -> svc.verifyAccessToken(token));
    }
}