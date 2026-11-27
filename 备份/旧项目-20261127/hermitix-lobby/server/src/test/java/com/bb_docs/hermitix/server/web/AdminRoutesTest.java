package com.bb_docs.hermitix.server.web;

import static org.junit.jupiter.api.Assertions.*;
import org.junit.jupiter.api.Test;

/// AdminRoutes 纯逻辑：临时密码生成（12 位、无易混字符、随机不重复）。
class AdminRoutesTest {
    private static final String ALPHABET = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";

    @Test
    void tempPasswordLengthAndAlphabet() {
        for (int i = 0; i < 100; i++) {
            String temp = AdminRoutes.generateTempPassword();
            assertEquals(12, temp.length(), temp);
            for (char c : temp.toCharArray()) {
                assertTrue(ALPHABET.indexOf(c) >= 0, "unexpected char: " + c);
            }
        }
    }

    @Test
    void tempPasswordExcludesConfusables() {
        for (int i = 0; i < 100; i++) {
            String temp = AdminRoutes.generateTempPassword();
            for (char c : "0O1Il".toCharArray()) {
                assertFalse(temp.indexOf(c) >= 0, "confusable char in: " + temp);
            }
        }
    }

    @Test
    void tempPasswordLooksRandom() {
        // 100 次生成出现 >= 90 个不同串（SecureRandom 碰撞概率可忽略）
        long distinct = java.util.stream.IntStream.range(0, 100)
                .mapToObj(i -> AdminRoutes.generateTempPassword()).distinct().count();
        assertTrue(distinct >= 90, "distinct=" + distinct);
    }
}
