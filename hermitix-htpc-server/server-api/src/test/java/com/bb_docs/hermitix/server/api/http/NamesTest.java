package com.bb_docs.hermitix.server.api.http;

import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第229轮 Q1 裁决：名称统一拒空 + 分隔符/路径/控制字符（逗号是聚合列分隔符，必须拒）。
 * ASCII-only on purpose: the build does not pin a source encoding.
 */
class NamesTest {

    @Test
    void rejectsSeparatorAndPathChars() {
        for (String bad : new String[] {"a,b", "a;b", "a|b", "a/b", "a\\b", "a\nb", "a\rb", "a\tb"}) {
            assertFalse(Names.isSafe(bad), "must reject: " + bad.replace("\n", "\\n"));
            assertThrows(ApiException.class, () -> Names.requireSafe(bad, "名称"), "must throw: " + bad);
        }
    }

    @Test
    void rejectsNullAndEmpty() {
        assertThrows(ApiException.class, () -> Names.requireSafe(null, "名称"));
        assertThrows(ApiException.class, () -> Names.requireSafe("", "名称"));
        assertFalse(Names.isSafe(null));
        assertFalse(Names.isSafe(""));
    }

    @Test
    void acceptsNormalNames() {
        for (String ok : new String[] {"科幻", "科幻 小说", "SCI-Fi 2026", "a.b-c_d", "（合集）"}) {
            assertTrue(Names.isSafe(ok));
            assertDoesNotThrow(() -> Names.requireSafe(ok, "名称"));
        }
    }
}
