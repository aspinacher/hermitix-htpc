package com.bb_docs.hermitix.server.db;

import static org.junit.jupiter.api.Assertions.*;

import java.util.HashMap;
import java.util.Map;
import org.junit.jupiter.api.Test;

/// mapRow 行映射：deleted 三态（Boolean/数字/字符串）——MySQL Connector/J 对 TINYINT(1) 返回 Boolean。
class GamesMapRowTest {

    private static Map<String, Object> baseRow() {
        Map<String, Object> m = new HashMap<>();
        m.put("id", "g-1");
        m.put("user_id", "u-1");
        m.put("title", "T");
        m.put("normalized_title", "t");
        m.put("summary", "s");
        m.put("release_date", "2020-01-02");
        m.put("cover_url", "http://c/1.png");
        m.put("rating", 8.5);
        m.put("version", 3L);
        m.put("deleted", 0);
        m.put("updated_at", "2026-11-18 00:00:00");
        return m;
    }

    @Test
    void gamesDeletedThreeEncodings() {
        Map<String, Object> a = baseRow(); a.put("deleted", 1);
        Map<String, Object> b = baseRow(); b.put("deleted", Boolean.TRUE);
        Map<String, Object> c = baseRow(); c.put("deleted", "1");
        assertTrue(Games.asFlag(a.get("deleted")));
        assertTrue(Games.asFlag(b.get("deleted")));
        assertTrue(Games.asFlag(c.get("deleted")));
        assertFalse(Games.asFlag(null));
        assertFalse(Games.asFlag(0));
    }

    @Test
    void gamesFullRowMapping() {
        Games.Row r = Games.mapRow(baseRow());
        assertEquals("g-1", r.id());
        assertEquals("u-1", r.userId());
        assertEquals("T", r.title());
        assertEquals("s", r.summary());
        assertEquals("2020-01-02", r.releaseDate());
        assertEquals(8.5, r.rating(), 1e-9);
        assertEquals(3L, r.version());
        assertFalse(r.deleted());
    }

    @Test
    void nullableFieldsDefault() {
        Map<String, Object> m = baseRow();
        m.put("user_id", null);
        m.put("summary", null);
        m.put("rating", null);
        m.put("deleted", Boolean.FALSE);
        Games.Row r = Games.mapRow(m);
        assertNull(r.userId());
        assertNull(r.summary());
        assertNull(r.rating());
        assertFalse(r.deleted());
    }

    @Test
    void emulatorProfilesDeletedThreeEncodings() {
        Map<String, Object> m = new HashMap<>();
        m.put("id", "p-1");
        m.put("user_id", "u-1");
        m.put("name", "Mesen");
        m.put("system_name", "NES");
        m.put("os", "windows");
        m.put("arch", "x64");
        m.put("version", 2L);
        m.put("deleted", Boolean.TRUE);
        m.put("updated_at", "2026-11-18 00:00:00");
        assertTrue(EmulatorProfiles.asFlag(m.get("deleted")));
        EmulatorProfiles.Row r = EmulatorProfiles.mapRow(m);
        assertEquals("p-1", r.id());
        assertTrue(r.deleted());
        assertEquals("direct", r.launchMode());
        assertNull(r.executablePath());
    }
}
