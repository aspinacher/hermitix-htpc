package com.bb_docs.hermitix.auth;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;

/**
 * sha256 hex 工具：refresh token / remember validator 一律入库只存散列（媒体侧教训：落库不明文）。
 * 常量时间比较用 {@link #matchesHex(String, String)}（MessageDigest.isEqual 防时序侧信道）。
 */
final class TokenHash {

    private TokenHash() {
    }

    static String sha256Hex(String raw) {
        try {
            MessageDigest md = MessageDigest.getInstance("SHA-256");
            byte[] digest = md.digest(raw.getBytes(StandardCharsets.UTF_8));
            StringBuilder sb = new StringBuilder(digest.length * 2);
            for (byte b : digest) {
                sb.append(Character.forDigit((b >> 4) & 0xF, 16));
                sb.append(Character.forDigit(b & 0xF, 16));
            }
            return sb.toString();
        } catch (NoSuchAlgorithmException failure) {
            throw new IllegalStateException("auth-plugin: SHA-256 不可用", failure);
        }
    }

    /** 常量时间比较两个已经 sha256Hex 的 hex 串。 */
    static boolean matchesHex(String expectedHex, String actualHex) {
        if (expectedHex == null || actualHex == null) {
            return false;
        }
        byte[] a = expectedHex.getBytes(StandardCharsets.UTF_8);
        byte[] b = actualHex.getBytes(StandardCharsets.UTF_8);
        return MessageDigest.isEqual(a, b);
    }
}
