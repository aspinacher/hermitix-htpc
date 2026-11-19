package com.bb_docs.hermitix.config;

import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/** ServiceRegistry（宿主 P0-03 接入前的过渡服务表）单测。 */
class ServiceRegistryTest {

    @Test
    void putGetRemoveAndRequire() {
        ServiceRegistry reg = new ServiceRegistry();
        reg.put(CharSequence.class, "hello");
        reg.put(Number.class, Integer.valueOf(42));

        assertEquals("hello", reg.get(CharSequence.class));
        assertEquals(42, (Integer) reg.require(Number.class));
        assertTrue(reg.contains(CharSequence.class));
        assertEquals(2, reg.size());

        Object removed = reg.remove(CharSequence.class);
        assertEquals("hello", removed);
        assertFalse(reg.contains(CharSequence.class));
        assertNull(reg.get(CharSequence.class));

        IllegalStateException ex = assertThrows(IllegalStateException.class,
                () -> reg.require(CharSequence.class));
        assertTrue(ex.getMessage().contains("CharSequence"));

        reg.clear();
        assertEquals(0, reg.size());
    }

    @Test
    void rejectsNullArguments() {
        ServiceRegistry reg = new ServiceRegistry();
        assertThrows(NullPointerException.class, () -> reg.put(null, "x"));
        assertThrows(NullPointerException.class, () -> reg.put(String.class, null));
        assertThrows(NullPointerException.class, () -> reg.get(null));
    }

    @Test
    void lastRegistrationWins() {
        ServiceRegistry reg = new ServiceRegistry();
        reg.put(List.class, List.of("a"));
        reg.put(List.class, List.of("b", "c"));
        assertEquals(1, reg.size());
        assertEquals(2, reg.get(List.class).size());
    }
}
