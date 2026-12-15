package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookBookmarkMapper;
import com.bb_docs.hermitix.book.mapper.BookNoteMapper;
import com.bb_docs.hermitix.book.model.BookBookmark;
import com.bb_docs.hermitix.book.model.BookNote;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.sql.Connection;
import java.sql.DatabaseMetaData;
import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * BOO-04 V5 迁移实测（H2 MODE=MySQL 真实跑，口径同 MediaMigrationTest）：
 * history 表全部行 success=true 且版本清单 V1~V5 齐备、book_bookmark/book_note 表结构
 * （列齐备）与读写验证（含唯一索引真实拦截重复书签）。
 * 注意：H2 MySQL 模式下 Flyway history 表/列是带引号的小写标识符，查询必须原样加双引号。
 */
class BookMarksMigrationTest {

    @Test
    @DisplayName("V5 迁移：V1~V7 全成功（V5=书签/笔记，V6=阅读状态，V7=元数据）+ 双表结构读写 + 书签唯一索引拦截")
    void v5MigrationRunsOnH2() throws Exception {
        BookH2DataAccess data = BookH2DataAccess.start();
        // 迁移失败会直接抛 FlywayException（测试即红）；成功证据以 history 表为准。
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());

        // history 表直接证据：全部迁移 success 且版本清单含 V5（基线行 version 为 null 不计）
        List<String> versions = new ArrayList<>();
        String sql = "SELECT \"version\", \"success\" FROM \"" + BookH2DataAccess.HISTORY_TABLE
                + "\" ORDER BY \"installed_rank\"";
        try (Connection conn = data.dataSource().getConnection();
             PreparedStatement st = conn.prepareStatement(sql);
             ResultSet rs = st.executeQuery()) {
            while (rs.next()) {
                assertTrue(rs.getBoolean(2), "迁移必须执行成功: " + rs.getString(1));
                String version = rs.getString(1);
                if (version != null) {
                    versions.add(version);
                }
            }
        }
        assertEquals(List.of("1", "2", "3", "4", "5", "6", "7"), versions,
                "V1~V7 must all run on H2 (V5 = bookmark/note; V6 = reading status; V7 = metadata)");

        // 表结构：双表存在 + 关键列齐备（未加引号建表→H2 大写存储）
        try (Connection conn = data.dataSource().getConnection()) {
            DatabaseMetaData md = conn.getMetaData();
            assertTrue(hasTable(md, "BOOK_BOOKMARK"), "book_bookmark 表必须存在");
            assertTrue(hasTable(md, "BOOK_NOTE"), "book_note 表必须存在");
            assertTrue(hasColumn(md, "BOOK_BOOKMARK", "POSITION"));
            assertTrue(hasColumn(md, "BOOK_BOOKMARK", "LABEL"));
            assertTrue(hasColumn(md, "BOOK_BOOKMARK", "CREATED_AT"));
            assertTrue(hasColumn(md, "BOOK_NOTE", "POSITION"));
            assertTrue(hasColumn(md, "BOOK_NOTE", "TEXT"));
            assertTrue(hasColumn(md, "BOOK_NOTE", "UPDATED_AT"));
        }

        // 书签读写：insert → findByPosition 读回 → 唯一索引拦截同 user×book×position 重复
        BookBookmarkMapper bm = data.mapper(BookBookmarkMapper.class);
        BookBookmark first = bookmark("u1", "bk-1", "epubcfi(/6/4!4)", "首条");
        bm.insert(first);
        BookBookmark readBack = bm.findByPosition("u1", "bk-1", "epubcfi(/6/4!4)");
        assertNotNull(readBack, "书签必须可读回");
        assertEquals(first.getId(), readBack.getId());
        assertEquals("首条", readBack.getLabel());
        assertThrows(RuntimeException.class,
                () -> bm.insert(bookmark("u1", "bk-1", "epubcfi(/6/4!4)", "重复")),
                "唯一索引必须拦截同 user×book×position 重复插入（幂等语义的 DB 兜底）");
        assertEquals(1, bm.listByBook("u1", "bk-1").size(), "重复插入被拦后仍只一行");

        // 笔记读写：insert → find 读回 → update 改文 → delete 清除
        BookNoteMapper nm = data.mapper(BookNoteMapper.class);
        BookNote note = new BookNote();
        note.setId(UUID.randomUUID().toString());
        note.setUserId("u1");
        note.setBookId("bk-1");
        note.setPosition("page-3");
        note.setText("初版正文");
        note.setCreatedAt(LocalDateTime.now());
        nm.insert(note);
        assertEquals("初版正文", nm.find(note.getId(), "u1", "bk-1").getText());
        assertEquals(1, nm.update(note.getId(), "u1", "bk-1", "page-4", "改版正文"), "update 应命中一行");
        BookNote updated = nm.find(note.getId(), "u1", "bk-1");
        assertEquals("page-4", updated.getPosition());
        assertEquals("改版正文", updated.getText());
        assertNotNull(updated.getUpdatedAt(), "update 应刷新 updated_at");
        assertEquals(1, nm.delete(note.getId(), "u1", "bk-1"), "delete 应命中一行");
        assertEquals(0, nm.listByBook("u1", "bk-1").size(), "删除后不得残留");
    }

    // ---------- 工具 ----------

    private BookBookmark bookmark(String userId, String bookId, String position, String label) {
        BookBookmark bm = new BookBookmark();
        bm.setId(UUID.randomUUID().toString());
        bm.setUserId(userId);
        bm.setBookId(bookId);
        bm.setPosition(position);
        bm.setLabel(label);
        bm.setCreatedAt(LocalDateTime.now());
        return bm;
    }

    private boolean hasTable(DatabaseMetaData md, String table) throws Exception {
        try (ResultSet rs = md.getTables(null, null, table, new String[]{"TABLE"})) {
            return rs.next();
        }
    }

    private boolean hasColumn(DatabaseMetaData md, String table, String column) throws Exception {
        try (ResultSet rs = md.getColumns(null, null, table, column)) {
            return rs.next();
        }
    }
}
