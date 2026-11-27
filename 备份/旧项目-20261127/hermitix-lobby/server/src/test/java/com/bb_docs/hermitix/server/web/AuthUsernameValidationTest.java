package com.bb_docs.hermitix.server.web;

import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;

/// SPEC 账户认证 §1：username 3-24，仅 [a-z0-9_-]。
class AuthUsernameValidationTest {
    @Test
    void acceptsValidUsernames() {
        assertEquals("abc", AuthRoutes.validUsername("abc"));
        assertEquals("a-b_9", AuthRoutes.validUsername(" a-b_9 "));
        assertEquals("e2e1770000000", AuthRoutes.validUsername("e2e1770000000"));
        assertEquals("a".repeat(24), AuthRoutes.validUsername("a".repeat(24)));
    }

    @Test
    void rejectsWrongLength() {
        assertNull(AuthRoutes.validUsername(null));
        assertNull(AuthRoutes.validUsername(""));
        assertNull(AuthRoutes.validUsername("ab"));
        assertNull(AuthRoutes.validUsername("a".repeat(25)));
    }

    @Test
    void rejectsDisallowedChars() {
        assertNull(AuthRoutes.validUsername("John"));      // 大写
        assertNull(AuthRoutes.validUsername("jo hn"));     // 空格
        assertNull(AuthRoutes.validUsername("jo.hn"));     // 点（email 不再当用户名）
        assertNull(AuthRoutes.validUsername("用户名abc")); // 非 ASCII
    }
}
