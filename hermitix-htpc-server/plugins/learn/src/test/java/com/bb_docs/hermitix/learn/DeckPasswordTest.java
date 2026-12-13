package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.DeckMapper;
import com.bb_docs.hermitix.learn.model.Deck;
import com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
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

/** 第240轮·§3 Learn空间密码：mapper 往返 + **resultMap 必须读回散列与存储绑定列**（media 239 轮同型断线复发防护）。 */
class DeckPasswordTest {

    private LearnH2DataAccess data;
    private DeckMapper mapper;

    @BeforeEach
    void setUp() {
        SpaceUnlockRegistry.clear();
        data = LearnH2DataAccess.start();
        data.registerMappers(LearnMappers.all());
        data.migrate(List.of(LearnH2DataAccess.MIGRATION_LOCATION), LearnH2DataAccess.HISTORY_TABLE);
        mapper = data.mapper(DeckMapper.class);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    @Test
    @DisplayName("设密/取消往返；findById 必须读回 password_hash（resultMap 显式列，漏映射=闸门静默失效）")
    void setClearRoundTripAndReadBack() {
        Deck m = deck("锁卡组240");
        assertFalse(m.isPasswordEnabled(), "初始无密码");
        String hash = com.bb_docs.hermitix.server.api.security.Passwords.hash("secret-123");
        assertEquals(1, mapper.setPassword(m.getId(), hash));
        Deck stored = mapper.findByOwner(m.getId(), "u1");
        assertNotNull(stored.getPasswordHash(), "resultMap 必须映射 password_hash");
        assertTrue(stored.isPasswordEnabled(), "设密后状态位置位");
        assertFalse(stored.getPasswordHash().contains("secret-123"), "禁落明文");
        assertTrue(com.bb_docs.hermitix.server.api.security.Passwords.verify("secret-123", stored.getPasswordHash()));

        assertEquals(1, mapper.clearPassword(m.getId()));
        assertFalse(mapper.findByOwner(m.getId(), "u1").isPasswordEnabled(), "取消后归零");
    }

    @Test
    @DisplayName("空散列按无密码处理")
    void blankHashMeansNoPassword() {
        Deck m = deck("锁卡组240");
        mapper.setPassword(m.getId(), "");
        assertFalse(mapper.findByOwner(m.getId(), "u1").isPasswordEnabled(), "空串=无密码");
        mapper.setPassword(m.getId(), null);
        assertFalse(mapper.findByOwner(m.getId(), "u1").isPasswordEnabled(), "null=无密码");
    }

    private Deck deck(String name) {
        Deck d = new Deck();
        d.setId(UUID.randomUUID().toString());
        d.setUserId("u1");
        d.setName(name);
        d.setCreatedAt(LocalDateTime.now());
        mapper.insert(d);
        return d;
    }
}
