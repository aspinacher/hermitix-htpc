package com.bb_docs.hermitix.server.db;

import static org.junit.jupiter.api.Assertions.*;
import java.util.HashMap;
import java.util.Map;
import org.junit.jupiter.api.Test;

/// Users.mapRow 行映射：disabled 三态（Boolean/数字/字符串）、email/display 可空。
class UsersMapRowTest {
    private static Map<String, Object> baseRow() {
        Map<String, Object> m = new HashMap<>();
        m.put("id", "u-1");
        m.put("username", "alice");
        m.put("email", "alice@example.com");
        m.put("password_hash", "$argon2id$v=19$m=65536,t=3,p=1$x$y");
        m.put("display_name", "Alice");
        m.put("role", "admin");
        m.put("disabled", 0);
        m.put("created_at", "2026-11-17 00:00:00");
        return m;
    }

    @Test
    void mapsFullRow() {
        Users.UserRow u = Users.mapRow(baseRow());
        assertEquals("u-1", u.id());
        assertEquals("alice", u.username());
        assertEquals("alice@example.com", u.email());
        assertEquals("Alice", u.displayName());
        assertEquals("admin", u.role());
        assertFalse(u.disabled());
    }

    @Test
    void disabledThreeEncodings() {
        Map<String, Object> a = baseRow(); a.put("disabled", 1);
        Map<String, Object> b = baseRow(); b.put("disabled", true);
        Map<String, Object> c = baseRow(); c.put("disabled", "1");
        assertTrue(Users.mapRow(a).disabled());
        assertTrue(Users.mapRow(b).disabled());
        assertTrue(Users.mapRow(c).disabled());
    }

    @Test
    void nullableFieldsDefault() {
        Map<String, Object> m = baseRow();
        m.put("email", null);
        m.put("display_name", null);
        m.put("role", null);
        m.put("disabled", null);
        Users.UserRow u = Users.mapRow(m);
        assertNull(u.email());
        assertEquals("", u.displayName());
        assertEquals("user", u.role());
        assertFalse(u.disabled());
    }
}
