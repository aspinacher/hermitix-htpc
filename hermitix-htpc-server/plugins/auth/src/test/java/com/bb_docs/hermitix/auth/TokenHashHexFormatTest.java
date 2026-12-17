package com.bb_docs.hermitix.auth;

import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第279轮·BE-04：手搓 Character.forDigit 循环 → JDK java.util.HexFormat 等价性回归。
 * HexFormat 默认小写 hex 与 Character.forDigit 输出（同为小写）逐字节一致——
 * 库中存量散列/token 必须仍可校验（已知向量断言）。
 */
class TokenHashHexFormatTest {

    @Test
    @DisplayName("sha256Hex 输出与已知向量一致（小写 hex，与旧循环逐字节一致）")
    void sha256HexMatchesKnownVectors() {
        assertEquals("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
                TokenHash.sha256Hex("abc"));
        assertEquals("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
                TokenHash.sha256Hex(""));
        assertEquals("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
                TokenHash.sha256Hex("hello"));
    }

    @Test
    @DisplayName("matchesHex 常量时间比较语义不变")
    void matchesHexSemanticsUnchanged() {
        String hex = TokenHash.sha256Hex("token-value");
        assertTrue(TokenHash.matchesHex(hex, hex));
        assertFalse(TokenHash.matchesHex(hex, TokenHash.sha256Hex("other")));
        assertFalse(TokenHash.matchesHex(null, hex));
        assertFalse(TokenHash.matchesHex(hex, null));
    }

    @Test
    @DisplayName("randomToken：32 位小写 hex，两次生成不重复")
    void randomTokenShapeUnchanged() {
        String a = PasswordHasher.randomToken();
        String b = PasswordHasher.randomToken();
        assertEquals(32, a.length());
        assertTrue(a.matches("[0-9a-f]{32}"), "小写 hex");
        assertFalse(a.equals(b));
    }
}