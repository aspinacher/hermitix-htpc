package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookBookmarkMapper;
import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.mapper.BookNoteMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.model.BookBookmark;
import com.bb_docs.hermitix.book.model.BookNote;
import com.bb_docs.hermitix.book.service.BookConfig;
import com.bb_docs.hermitix.book.service.BookGuard;
import com.bb_docs.hermitix.book.service.BookStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * BOO-04 书签/笔记端点测试（真实 H2 迁移 + 端点 handler，不连 S3）。
 * 覆盖面：CRUD 生命周期 / 书签幂等（同 user×book×position）/ 属主隔离（非属主=404，契约无 403）/
 * 字段校验（400/422 与上限）/ 书删除级联 / 列表排序（显式时间戳定序）。
 */
class BookBookmarkNoteEndpointsTest {

    private BookH2DataAccess data;
    private BookTestRouter router;
    private String bookId;
    private String otherBookId;
    private String foreignBookId;

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        bookId = insert("u1", "三体", "pdf");
        otherBookId = insert("u1", "沙丘", "epub");
        foreignBookId = insert("u2", "基地", "epub");
        router = new BookTestRouter();
        BookEndpoints.Ctx ctx = new BookEndpoints.Ctx(data, BookConfig.empty(),
                new BookStorage(BookConfig.empty()), new BookTestAuthService(), null, key -> {
                });
        BookEndpoints.register(router, ctx);
        BookMarksEndpoints.register(router, ctx);
    }

    @Test
    @DisplayName("书签：新增 201 / 同位置幂等 200 同 id / 列表 / 删除 204 / 再删 404")
    void bookmarkLifecycleAndIdempotency() throws Exception {
        BookTestExchange created = invoke("POST", "/api/books/{id}/bookmarks", Map.of("id", bookId),
                "{\"position\":\"epubcfi(/6/4[chap01]!4)\",\"label\":\"开篇\"}", "u1");
        assertEquals(201, status(created), "新增书签应 201");
        BookBookmark bm = (BookBookmark) body(created);
        assertNotNull(bm.getId());
        assertEquals("u1", bm.getUserId());
        assertEquals(bookId, bm.getBookId());
        assertEquals("epubcfi(/6/4[chap01]!4)", bm.getPosition());
        assertEquals("开篇", bm.getLabel());
        assertNotNull(bm.getCreatedAt());

        // 幂等：同 user×book×position 重复添加 → 200 且回同一行，DB 不增行
        BookTestExchange dup = invoke("POST", "/api/books/{id}/bookmarks", Map.of("id", bookId),
                "{\"position\":\"epubcfi(/6/4[chap01]!4)\",\"label\":\"别的标签也不新增\"}", "u1");
        assertEquals(200, status(dup), "重复位置幂等应 200");
        assertEquals(bm.getId(), ((BookBookmark) body(dup)).getId(), "幂等回已有行（同 id）");
        assertEquals(1, bookmarks().listByBook("u1", bookId).size(), "幂等不得增行");

        // 列表：属主可见
        List<?> list = (List<?>) body(invoke("GET", "/api/books/{id}/bookmarks", Map.of("id", bookId), null, "u1"));
        assertEquals(1, list.size());

        // 删除 204 + 再删 404
        assertEquals(204, status(invoke("DELETE", "/api/books/{id}/bookmarks/{markId}",
                Map.of("id", bookId, "markId", bm.getId()), null, "u1")), "删除应 204");
        assertTrue(bookmarks().listByBook("u1", bookId).isEmpty(), "删除后不得残留");
        ApiException again = assertThrows(ApiException.class, () -> invoke("DELETE",
                "/api/books/{id}/bookmarks/{markId}", Map.of("id", bookId, "markId", bm.getId()), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, again.code(), "重复删除应 404");
    }

    @Test
    @DisplayName("书签：label 可选；同书多位置互不影响；书间隔离")
    void bookmarkLabelOptionalAndScoping() throws Exception {
        BookTestExchange noLabel = invoke("POST", "/api/books/{id}/bookmarks", Map.of("id", bookId),
                "{\"position\":\"page-42\"}", "u1");
        assertEquals(201, status(noLabel));
        assertNull(((BookBookmark) body(noLabel)).getLabel(), "label 缺省为 null");

        // 书间隔离：otherBookId 的书签不进 bookId 列表
        invoke("POST", "/api/books/{id}/bookmarks", Map.of("id", otherBookId),
                "{\"position\":\"cfi-1\"}", "u1");
        assertEquals(1, bookmarks().listByBook("u1", bookId).size(), "他书书签不得串书");
        assertEquals(1, bookmarks().listByBook("u1", otherBookId).size());
    }

    @Test
    @DisplayName("书签隔离：非属主书 404 不落行；他书书签不得经他人书删除")
    void bookmarkOwnershipIsolation() throws Exception {
        ApiException foreign = assertThrows(ApiException.class, () -> invoke("POST",
                "/api/books/{id}/bookmarks", Map.of("id", bookId), "{\"position\":\"p1\"}", "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "u2 对 u1 的书加书签=404（不可见）");
        assertTrue(bookmarks().listByBook("u2", bookId).isEmpty(), "不得为不可见书落书签行");

        ApiException foreignList = assertThrows(ApiException.class, () -> invoke("GET",
                "/api/books/{id}/bookmarks", Map.of("id", bookId), null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreignList.code(), "u2 列 u1 的书书签=404");

        // u1 落书签后：u2 经自己的书也摸不到（行级 user+book 作用域）
        BookTestExchange own = invoke("POST", "/api/books/{id}/bookmarks", Map.of("id", bookId),
                "{\"position\":\"p1\"}", "u1");
        String markId = ((BookBookmark) body(own)).getId();
        assertNull(bookmarks().find(markId, "u2", bookId), "行级作用域：他用户查不到");
        assertNull(bookmarks().find(markId, "u1", otherBookId), "行级作用域：他书查不到");
    }

    @Test
    @DisplayName("书签校验：position 必填 400 / 空白 400 / 超 500 与 label 超 255 为 422 / 边界 500 合法")
    void bookmarkValidation() throws Exception {
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> invoke("POST", "/api/books/{id}/bookmarks",
                        Map.of("id", bookId), "{}", "u1")).code(), "缺 position=400");
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> invoke("POST", "/api/books/{id}/bookmarks",
                        Map.of("id", bookId), "{\"position\":\"   \"}", "u1")).code(), "空白 position=400");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("POST", "/api/books/{id}/bookmarks",
                        Map.of("id", bookId), "{\"position\":\"" + "x".repeat(501) + "\"}", "u1")).code(),
                "position 超列宽=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("POST", "/api/books/{id}/bookmarks",
                        Map.of("id", bookId), "{\"position\":\"p1\",\"label\":\"" + "y".repeat(256) + "\"}",
                        "u1")).code(), "label 超列宽=422");
        assertEquals(201, status(invoke("POST", "/api/books/{id}/bookmarks", Map.of("id", bookId),
                "{\"position\":\"" + "x".repeat(500) + "\"}", "u1")), "position=500 边界合法");
    }

    @Test
    @DisplayName("笔记：新增 201 / 改 text / 改 position / 空更新 422 / 删除 204 / 再删 404")
    void noteLifecycle() throws Exception {
        BookTestExchange created = invoke("POST", "/api/books/{id}/notes", Map.of("id", bookId),
                "{\"position\":\"page-7\",\"text\":\"这段写得好\"}", "u1");
        assertEquals(201, status(created), "新增笔记应 201");
        BookNote note = (BookNote) body(created);
        assertNotNull(note.getId());
        assertEquals("page-7", note.getPosition());
        assertEquals("这段写得好", note.getText());
        assertNotNull(note.getCreatedAt());
        assertNotNull(notes().find(note.getId(), "u1", bookId), "笔记应落库");

        // 改 text（position 保持不变）
        BookTestExchange edited = invoke("PUT", "/api/books/{id}/notes/{noteId}",
                Map.of("id", bookId, "noteId", note.getId()), "{\"text\":\"改后的正文\"}", "u1");
        assertEquals(200, status(edited));
        BookNote after = (BookNote) body(edited);
        assertEquals("改后的正文", after.getText());
        assertEquals("page-7", after.getPosition(), "未提供的字段不得被清空");
        assertNotNull(after.getUpdatedAt(), "更新应刷新 updated_at");

        // 改 position（text 保持不变）
        BookTestExchange moved = invoke("PUT", "/api/books/{id}/notes/{noteId}",
                Map.of("id", bookId, "noteId", note.getId()), "{\"position\":\"page-9\"}", "u1");
        assertEquals("page-9", ((BookNote) body(moved)).getPosition());
        assertEquals("改后的正文", ((BookNote) body(moved)).getText());

        // 空更新 422；删除 204；再删 404；更新不存在 404
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/notes/{noteId}",
                        Map.of("id", bookId, "noteId", note.getId()), "{}", "u1")).code(),
                "text/position 全缺=422");
        assertEquals(204, status(invoke("DELETE", "/api/books/{id}/notes/{noteId}",
                Map.of("id", bookId, "noteId", note.getId()), null, "u1")), "删除应 204");
        assertEquals(ErrorCode.NOT_FOUND,
                assertThrows(ApiException.class, () -> invoke("DELETE", "/api/books/{id}/notes/{noteId}",
                        Map.of("id", bookId, "noteId", note.getId()), null, "u1")).code(),
                "重复删除=404");
        assertEquals(ErrorCode.NOT_FOUND,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/notes/{noteId}",
                        Map.of("id", bookId, "noteId", "no-such"), "{\"text\":\"x\"}", "u1")).code(),
                "更新不存在笔记=404");
    }

    @Test
    @DisplayName("笔记：同位置可多条；非属主 404 不落行；列表按书隔离")
    void noteMultiplePerPositionAndIsolation() throws Exception {
        for (int i = 0; i < 2; i++) {
            assertEquals(201, status(invoke("POST", "/api/books/{id}/notes", Map.of("id", bookId),
                    "{\"position\":\"page-7\",\"text\":\"第" + (i + 1) + "条\"}", "u1")),
                    "同位置多条笔记应均合法");
        }
        assertEquals(2, notes().listByBook("u1", bookId).size(), "同位置多条不互覆");

        ApiException foreign = assertThrows(ApiException.class, () -> invoke("POST",
                "/api/books/{id}/notes", Map.of("id", bookId),
                "{\"position\":\"page-1\",\"text\":\"x\"}", "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "u2 对 u1 的书写笔记=404");
        assertTrue(notes().listByBook("u2", bookId).isEmpty(), "不得为不可见书落笔记行");

        ApiException foreignList = assertThrows(ApiException.class, () -> invoke("GET",
                "/api/books/{id}/notes", Map.of("id", bookId), null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreignList.code());
    }

    @Test
    @DisplayName("笔记校验：position/text 必填 400 / text 超 10240 为 422 / 边界 10240 合法")
    void noteValidation() throws Exception {
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> invoke("POST", "/api/books/{id}/notes",
                        Map.of("id", bookId), "{}", "u1")).code(), "空体=400");
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> invoke("POST", "/api/books/{id}/notes",
                        Map.of("id", bookId), "{\"text\":\"x\"}", "u1")).code(), "缺 position=400");
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> invoke("POST", "/api/books/{id}/notes",
                        Map.of("id", bookId), "{\"position\":\"p1\"}", "u1")).code(), "缺 text=400");
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> invoke("POST", "/api/books/{id}/notes",
                        Map.of("id", bookId), "{\"position\":\"p1\",\"text\":\"  \"}", "u1")).code(),
                "空白 text=400");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("POST", "/api/books/{id}/notes",
                        Map.of("id", bookId),
                        "{\"position\":\"p1\",\"text\":\"" + "t".repeat(10241) + "\"}", "u1")).code(),
                "text 超上限=422");
        assertEquals(201, status(invoke("POST", "/api/books/{id}/notes", Map.of("id", bookId),
                "{\"position\":\"p1\",\"text\":\"" + "t".repeat(10240) + "\"}", "u1")),
                "text=10240 边界合法");
    }

    @Test
    @DisplayName("删除联动：删书级联清理该书书签与笔记；他书标记不受影响")
    void deleteBookCascadesMarks() throws Exception {
        invoke("POST", "/api/books/{id}/bookmarks", Map.of("id", bookId),
                "{\"position\":\"p1\"}", "u1");
        invoke("POST", "/api/books/{id}/notes", Map.of("id", bookId),
                "{\"position\":\"p1\",\"text\":\"n\"}", "u1");
        invoke("POST", "/api/books/{id}/bookmarks", Map.of("id", otherBookId),
                "{\"position\":\"p2\"}", "u1");

        assertEquals(200, status(invoke("DELETE", "/api/books/{id}", Map.of("id", bookId), null, "u1")),
                "第292轮契约：删书应 200 {status/bookId/objectKey/purged}");
        assertTrue(bookmarks().listByBook("u1", bookId).isEmpty(), "删书后书签须级联清理（防孤儿行）");
        assertTrue(notes().listByBook("u1", bookId).isEmpty(), "删书后笔记须级联清理（防孤儿行）");
        assertEquals(1, bookmarks().listByBook("u1", otherBookId).size(), "他书书签不受影响");
    }

    @Test
    @DisplayName("列表排序：created_at 升序（显式时间戳定序，破同刻平票）")
    void listOrderedByCreatedAtAsc() {
        LocalDateTime base = LocalDateTime.now();
        insertBookmark("u1", bookId, "p-early", base.minusMinutes(3));
        insertBookmark("u1", bookId, "p-late", base.minusMinutes(1));
        insertBookmark("u1", bookId, "p-mid", base.minusMinutes(2));
        List<BookBookmark> list = bookmarks().listByBook("u1", bookId);
        assertEquals(3, list.size());
        assertEquals("p-early", list.get(0).getPosition(), "最早在前");
        assertEquals("p-mid", list.get(1).getPosition());
        assertEquals("p-late", list.get(2).getPosition());

        insertNote("u1", bookId, "n-early", "a", base.minusMinutes(3));
        insertNote("u1", bookId, "n-late", "c", base.minusMinutes(1));
        insertNote("u1", bookId, "n-mid", "b", base.minusMinutes(2));
        List<BookNote> notes = notes().listByBook("u1", bookId);
        assertEquals(3, notes.size());
        assertEquals("n-early", notes.get(0).getPosition());
        assertEquals("n-mid", notes.get(1).getPosition());
        assertEquals("n-late", notes.get(2).getPosition());
    }

    // ---------- 工具 ----------

    private BookBookmarkMapper bookmarks() {
        return data.mapper(BookBookmarkMapper.class);
    }

    private BookNoteMapper notes() {
        return data.mapper(BookNoteMapper.class);
    }

    private BookTestExchange invoke(String method, String path, Map<String, String> pathVars,
                                    String body, String userId) throws Exception {
        BookTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        BookTestExchange exchange = new BookTestExchange(method, path, pathVars, null, body);
        exchange.attr(BookGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private int status(BookTestExchange e) {
        return ((BookTestExchange.CapturedResponse) e.response()).status();
    }

    private Object body(BookTestExchange e) {
        return ((BookTestExchange.CapturedResponse) e.response()).body();
    }

    private void insertBookmark(String userId, String bkId, String position, LocalDateTime createdAt) {
        BookBookmark bm = new BookBookmark();
        bm.setId(UUID.randomUUID().toString());
        bm.setUserId(userId);
        bm.setBookId(bkId);
        bm.setPosition(position);
        bm.setCreatedAt(createdAt);
        bookmarks().insert(bm);
    }

    private void insertNote(String userId, String bkId, String position, String text,
                            LocalDateTime createdAt) {
        BookNote note = new BookNote();
        note.setId(UUID.randomUUID().toString());
        note.setUserId(userId);
        note.setBookId(bkId);
        note.setPosition(position);
        note.setText(text);
        note.setCreatedAt(createdAt);
        notes().insert(note);
    }

    private String insert(String userId, String title, String format) {
        Book b = new Book();
        b.setId(UUID.randomUUID().toString());
        b.setUserId(userId);
        b.setTitle(title);
        b.setAuthor("作者");
        b.setFormat(format);
        b.setObjectKey("books/" + userId + "/" + UUID.randomUUID() + "." + format);
        b.setFileSize(1024L);
        b.setCreatedAt(LocalDateTime.now());
        data.mapper(BookMapper.class).insert(b);
        return b.getId();
    }
}
