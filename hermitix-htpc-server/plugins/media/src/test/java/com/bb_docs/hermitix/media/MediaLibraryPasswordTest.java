package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaLibraryMapper;
import com.bb_docs.hermitix.media.mapper.MediaMappers;
import com.bb_docs.hermitix.media.model.MediaLibrary;
import com.bb_docs.hermitix.server.api.security.Passwords;
import com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 第239轮·§3 媒体库空间密码：mapper 往返 + 哈希不落明文 + 解锁注册表语义（H2 真迁移 V11）。 */
class MediaLibraryPasswordTest {

    private MediaH2DataAccess data;
    private MediaLibraryMapper mapper;

    @BeforeEach
    void setUp() {
        SpaceUnlockRegistry.clear();
        data = MediaH2DataAccess.start();
        data.registerMappers(MediaMappers.all());
        data.migrate(List.of(MediaH2DataAccess.MIGRATION_LOCATION), MediaH2DataAccess.HISTORY_TABLE);
        mapper = data.mapper(MediaLibraryMapper.class);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private MediaLibrary libWithProfile(String name, String profileId) {
        MediaLibrary l = new MediaLibrary();
        l.setId(UUID.randomUUID().toString());
        l.setUserId("local");
        l.setName(name);
        l.setType("movie");
        l.setCreatedAt(LocalDateTime.now());
        l.setStorageProfileId(profileId);
        assertEquals(1, mapper.insert(l));
        return l;
    }

    private MediaLibrary lib(String name) {
        MediaLibrary l = new MediaLibrary();
        l.setId(UUID.randomUUID().toString());
        l.setUserId("local");
        l.setName(name);
        l.setType("movie");
        l.setCreatedAt(LocalDateTime.now());
        mapper.insert(l);
        return l;
    }

    @Test
    @DisplayName("设密/取消：落库为散列（非明文），状态位随之翻转，取消后归零")
    void setClearRoundTrip() {
        MediaLibrary lib = lib("带锁库239");
        assertFalse(lib.isPasswordEnabled(), "初始无密码");

        String hash = Passwords.hash("secret-123");
        assertEquals(1, mapper.setPassword(lib.getId(), hash));
        MediaLibrary stored = mapper.findById(lib.getId());
        assertNotNull(stored.getPasswordHash());
        assertTrue(stored.isPasswordEnabled(), "设密后状态位必须置位");
        assertFalse(stored.getPasswordHash().contains("secret-123"), "禁落明文");
        assertTrue(Passwords.verify("secret-123", stored.getPasswordHash()));
        assertFalse(Passwords.verify("wrong", stored.getPasswordHash()), "错口令不得校验通过");

        assertEquals(1, mapper.clearPassword(lib.getId()));
        MediaLibrary cleared = mapper.findById(lib.getId());
        assertFalse(cleared.isPasswordEnabled(), "取消后归零");
    }

    @Test
    @DisplayName("回归：findById 必须读回 password_hash/storage_profile_id（resultMap 显式列，漏映射=读回 null）")
    void findByIdReadsNewColumns() {
        MediaLibrary lib = lib("回归库239");
        mapper.setPassword(lib.getId(), Passwords.hash("secret-123"));
        MediaLibrary stored = mapper.findById(lib.getId());
        assertNotNull(stored.getPasswordHash(), "resultMap 必须映射 password_hash（漏映射曾致闸门失效）");
        assertTrue(stored.isPasswordEnabled(), "状态位由读回的散列派生");
        // 存储绑定列同链路验证（234 轮只验了写入，读路径依赖同一 resultMap）
        MediaLibrary bound = libWithProfile("带存储库239", "profile-239");
        assertEquals("profile-239", mapper.findById(bound.getId()).getStorageProfileId(),
                "storage_profile_id 也必须读回（否则「库选了哪个存储」在读路径不可见）");
    }

    @Test
    @DisplayName("空散列按无密码处理（禁把空串当日志哈希）")
    void blankHashMeansNoPassword() {
        MediaLibrary lib = lib("空锁库239");
        mapper.setPassword(lib.getId(), "");
        assertFalse(mapper.findById(lib.getId()).isPasswordEnabled(), "空串=无密码");
        mapper.setPassword(lib.getId(), null);
        assertFalse(mapper.findById(lib.getId()).isPasswordEnabled(), "null=无密码");
    }

    @Test
    @DisplayName("Passwords：强度门 6..128；散列非明文；错形态不抛细节")
    void passwordsStrengthAndShape() {
        assertThrows(IllegalArgumentException.class, () -> Passwords.hash("123"));
        assertThrows(IllegalArgumentException.class, () -> Passwords.hash("x".repeat(129)));
        assertThrows(IllegalArgumentException.class, () -> Passwords.requireStrength(null));
        String h = Passwords.hash("secret-123");
        assertFalse(h.contains("secret-123"));
        assertTrue(h.startsWith("$argon2"), "Argon2id 散列带算法前缀: " + h.substring(0, Math.min(8, h.length())));
        assertFalse(Passwords.verify(null, h), "空输入不得通过");
        assertFalse(Passwords.verify("secret-123", "not-a-hash"), "畸形散列一律 false（不抛细节）");
    }

    @Test
    @DisplayName("SpaceUnlockRegistry：签发/校验/吊销/跨键隔离")
    void unlockRegistrySemantics() {
        String key = "media:library:lib-239";
        String token = SpaceUnlockRegistry.issue(key);
        assertNotNull(token);
        assertTrue(SpaceUnlockRegistry.valid(key, token), "签发即可用");
        assertFalse(SpaceUnlockRegistry.valid(key, "bogus"), "错令牌拒");
        assertFalse(SpaceUnlockRegistry.valid("media:library:other", token), "跨空间键隔离");
        // 改密即吊销
        SpaceUnlockRegistry.revoke(key);
        assertFalse(SpaceUnlockRegistry.valid(key, token), "吊销后旧令牌失效");
        // 重新签发换新值
        String again = SpaceUnlockRegistry.issue(key);
        assertFalse(again.equals(token), "重复签发必须换新值");
        assertTrue(SpaceUnlockRegistry.valid(key, again));
    }
}