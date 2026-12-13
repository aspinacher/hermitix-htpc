package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.MusicMappers;
import com.bb_docs.hermitix.music.mapper.PlaylistMapper;
import com.bb_docs.hermitix.music.model.Playlist;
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
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 第239轮·§3 歌单空间密码：mapper 往返 + 空串按无密码 + 注册表跨域键隔离（H2 真迁移 V3）。 */
class PlaylistPasswordTest {

    private MusicH2DataAccess data;
    private PlaylistMapper mapper;

    @BeforeEach
    void setUp() {
        SpaceUnlockRegistry.clear();
        data = MusicH2DataAccess.start();
        data.registerMappers(MusicMappers.all());
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
        mapper = data.mapper(PlaylistMapper.class);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private Playlist playlist(String name) {
        Playlist p = new Playlist();
        p.setId(UUID.randomUUID().toString());
        p.setUserId("u1");
        p.setName(name);
        p.setCreatedAt(LocalDateTime.now());
        mapper.insert(p);
        return p;
    }

    @Test
    @DisplayName("设密/取消往返：状态位翻转，取消归零；空串=无密码")
    void setClearRoundTrip() {
        Playlist p = playlist("锁歌单239");
        assertFalse(p.isPasswordEnabled());
        String hash = com.bb_docs.hermitix.server.api.security.Passwords.hash("secret-123");
        assertEquals(1, mapper.setPassword(p.getId(), hash));
        Playlist stored = mapper.findById(p.getId());
        assertTrue(stored.isPasswordEnabled(), "设密后置位");
        assertFalse(stored.getPasswordHash().contains("secret-123"), "禁落明文");
        assertTrue(com.bb_docs.hermitix.server.api.security.Passwords.verify("secret-123", stored.getPasswordHash()));

        assertEquals(1, mapper.clearPassword(p.getId()));
        assertFalse(mapper.findById(p.getId()).isPasswordEnabled(), "取消后归零");

        mapper.setPassword(p.getId(), "");
        assertFalse(mapper.findById(p.getId()).isPasswordEnabled(), "空串按无密码处理");
    }

    @Test
    @DisplayName("注册表：跨域键隔离（域前缀不同的同 id 不互开）")
    void registryCrossDomainIsolation() {
        String id = UUID.randomUUID().toString();
        String token = SpaceUnlockRegistry.issue("music:playlist:" + id);
        assertTrue(SpaceUnlockRegistry.valid("music:playlist:" + id, token));
        assertFalse(SpaceUnlockRegistry.valid("media:library:" + id, token),
                "同 id 不同域前缀必须隔离（防跨域误开）");
        assertNotNull(token);
    }
}