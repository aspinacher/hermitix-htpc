package com.bb_docs.hermitix.server.api.security;

import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第279轮·附加小修：SpaceUnlockRegistry 令牌比较 String.equals → 恒时比较（MessageDigest.isEqual）
 * 后的语义回归——issue/valid/revoke 行为不变（存在/过期/不匹配一律 false，不透原因）。
 */
class SpaceUnlockRegistryTest {

    @BeforeEach
    void setUp() {
        SpaceUnlockRegistry.clear();
    }

    @Test
    @DisplayName("签发即可用；错/空/缺失令牌一律拒；吊销即失效")
    void tokenLifecycleUnchanged() {
        String token = SpaceUnlockRegistry.issue("music:playlist:1");
        assertTrue(SpaceUnlockRegistry.valid("music:playlist:1", token), "签发即可用");
        assertFalse(SpaceUnlockRegistry.valid("music:playlist:1", token + "x"), "错令牌拒");
        assertFalse(SpaceUnlockRegistry.valid("music:playlist:2", token), "跨空间键隔离");
        assertFalse(SpaceUnlockRegistry.valid("music:playlist:1", ""), "空令牌拒");
        assertFalse(SpaceUnlockRegistry.valid("music:playlist:1", null), "null 拒");
        assertFalse(SpaceUnlockRegistry.valid("unknown:space", token), "未签发空间拒");
        SpaceUnlockRegistry.revoke("music:playlist:1");
        assertFalse(SpaceUnlockRegistry.valid("music:playlist:1", token), "吊销后旧令牌失效");
    }
}