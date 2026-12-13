package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookCategoryMapper;
import com.bb_docs.hermitix.book.model.BookCategory;
import com.bb_docs.hermitix.server.api.security.SpaceUnlockRegistry;
import com.bb_docs.hermitix.book.mapper.BookMappers;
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

/** 第240轮·§3 Book空间密码：mapper 往返 + **resultMap 必须读回散列与存储绑定列**（media 239 轮同型断线复发防护）。 */
class BookCategoryPasswordTest {

    private BookH2DataAccess data;
    private BookCategoryMapper mapper;

    @BeforeEach
    void setUp() {
        SpaceUnlockRegistry.clear();
        data = BookH2DataAccess.start();
        data.registerMappers(BookMappers.all());
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        mapper = data.mapper(BookCategoryMapper.class);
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
        BookCategory m = cat("锁分类240");
        assertFalse(m.isPasswordEnabled(), "初始无密码");
        String hash = com.bb_docs.hermitix.server.api.security.Passwords.hash("secret-123");
        assertEquals(1, mapper.setPassword(m.getId(), hash));
        BookCategory stored = mapper.findById(m.getId());
        assertNotNull(stored.getPasswordHash(), "resultMap 必须映射 password_hash");
        assertTrue(stored.isPasswordEnabled(), "设密后状态位置位");
        assertFalse(stored.getPasswordHash().contains("secret-123"), "禁落明文");
        assertTrue(com.bb_docs.hermitix.server.api.security.Passwords.verify("secret-123", stored.getPasswordHash()));

        assertEquals(1, mapper.clearPassword(m.getId()));
        assertFalse(mapper.findById(m.getId()).isPasswordEnabled(), "取消后归零");
    }

    @Test
    @DisplayName("空散列按无密码处理")
    void blankHashMeansNoPassword() {
        BookCategory m = cat("锁分类240");
        mapper.setPassword(m.getId(), "");
        assertFalse(mapper.findById(m.getId()).isPasswordEnabled(), "空串=无密码");
        mapper.setPassword(m.getId(), null);
        assertFalse(mapper.findById(m.getId()).isPasswordEnabled(), "null=无密码");
    }

    private BookCategory cat(String name) {
        BookCategory c = new BookCategory();
        c.setId(UUID.randomUUID().toString());
        c.setUserId("u1");
        c.setName(name);
        c.setCreatedAt(LocalDateTime.now());
        mapper.insert(c);
        return c;
    }
}
