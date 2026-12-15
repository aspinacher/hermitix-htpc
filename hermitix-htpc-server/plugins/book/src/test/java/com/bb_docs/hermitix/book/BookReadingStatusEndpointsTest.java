package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookBookmarkMapper;
import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.mapper.BookNoteMapper;
import com.bb_docs.hermitix.book.mapper.BookStatusMapper;
import com.bb_docs.hermitix.book.mapper.ProgressMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.model.BookBookmark;
import com.bb_docs.hermitix.book.model.BookNote;
import com.bb_docs.hermitix.book.model.ReadingProgress;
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
 * BOO-24 阅读状态/想读清单/统计端点测试（真实 H2 迁移 + 端点 handler，不连 S3）。
 * 覆盖面：想读 3 端点生命周期与幂等 / 状态闭集校验（422）/ 属主隔离（非属主=404）/
 * 统计键值与口径（仅本人书架）/ 想读与状态列统一语义。
 */
class BookReadingStatusEndpointsTest {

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
        bookId = insert("u1", "三体", "epub", 1024L);
        otherBookId = insert("u1", "沙丘", "pdf", 2048L);
        foreignBookId = insert("u2", "基地", "cbz", 512L);
        router = new BookTestRouter();
        BookEndpoints.Ctx ctx = new BookEndpoints.Ctx(data, BookConfig.empty(),
                new BookStorage(BookConfig.empty()), new BookTestAuthService(), null);
        BookReadingStatusEndpoints.register(router, ctx);
    }

    @Test
    @DisplayName("想读清单：加入 201 / 幂等 200 / 列表 / 移出 204 / 再移 404")
    void wantsLifecycleAndIdempotency() throws Exception {
        BookTestExchange added = invoke("POST", "/api/books/wants", Map.of(), null,
                "{\"bookId\":\"" + bookId + "\"}", "u1");
        assertEquals(201, status(added), "新加入想读应 201");
        Map<?, ?> addedBody = (Map<?, ?>) body(added);
        assertEquals(bookId, addedBody.get("bookId"));
        assertEquals("want", addedBody.get("status"));
        assertEquals("want", books().findByIdVisible(bookId, "u1").getReadStatus());

        // 幂等：重复加入 → 200 回同态
        BookTestExchange dup = invoke("POST", "/api/books/wants", Map.of(), null,
                "{\"bookId\":\"" + bookId + "\"}", "u1");
        assertEquals(200, status(dup), "重复加入幂等应 200");
        assertEquals("want", ((Map<?, ?>) body(dup)).get("status"));

        // 列表：属主可见，count 与 items 一致
        Map<?, ?> list = (Map<?, ?>) body(invoke("GET", "/api/books/wants", Map.of(), null, null, "u1"));
        assertEquals(1, ((List<?>) list.get("items")).size());
        assertEquals(1L, list.get("count"));

        // 移出 204；再移 404；状态回 NULL
        assertEquals(204, status(invoke("DELETE", "/api/books/wants/{bookId}", Map.of("bookId", bookId),
                null, null, "u1")), "移出想读应 204");
        assertNull(books().findByIdVisible(bookId, "u1").getReadStatus(), "移出后状态应回 NULL");
        ApiException again = assertThrows(ApiException.class, () -> invoke("DELETE",
                "/api/books/wants/{bookId}", Map.of("bookId", bookId), null, null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, again.code(), "重复移出应 404");
    }

    @Test
    @DisplayName("想读校验：bookId 缺失/空白 400；书不存在 404")
    void wantsValidation() throws Exception {
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> invoke("POST", "/api/books/wants",
                        Map.of(), null, "{}", "u1")).code(), "缺 bookId=400");
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> invoke("POST", "/api/books/wants",
                        Map.of(), null, "{\"bookId\":\"   \"}", "u1")).code(), "空白 bookId=400");
        assertEquals(ErrorCode.NOT_FOUND,
                assertThrows(ApiException.class, () -> invoke("POST", "/api/books/wants",
                        Map.of(), null, "{\"bookId\":\"no-such\"}", "u1")).code(), "书不存在=404");
    }

    @Test
    @DisplayName("想读隔离：非属主加入/列表均摸不到他人书")
    void wantsIsolation() throws Exception {
        ApiException foreign = assertThrows(ApiException.class, () -> invoke("POST", "/api/books/wants",
                Map.of(), null, "{\"bookId\":\"" + bookId + "\"}", "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "u2 对 u1 的书加想读=404");
        assertNull(books().findByIdVisible(bookId, "u1").getReadStatus(), "不得改他人书状态");

        invoke("POST", "/api/books/wants", Map.of(), null, "{\"bookId\":\"" + bookId + "\"}", "u1");
        Map<?, ?> u2List = (Map<?, ?>) body(invoke("GET", "/api/books/wants", Map.of(), null, null, "u2"));
        assertEquals(0L, u2List.get("count"), "u2 看不到 u1 的想读");
        assertEquals(0, ((List<?>) u2List.get("items")).size());
    }

    @Test
    @DisplayName("阅读状态：want→reading→finished 生命周期；非法值 422；缺失 400；非属主 404")
    void statusLifecycleAndValidation() throws Exception {
        for (String state : new String[]{"want", "reading", "finished"}) {
            BookTestExchange e = invoke("PUT", "/api/books/{id}/status", Map.of("id", bookId), null,
                    "{\"status\":\"" + state + "\"}", "u1");
            assertEquals(200, status(e), "状态 " + state + " 应 200");
            Book updated = (Book) body(e);
            assertEquals(state, updated.getReadStatus(), "回包实体应带新状态");
            assertEquals(state, books().findByIdVisible(bookId, "u1").getReadStatus(), "DB 读回一致");
        }
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/status",
                        Map.of("id", bookId), null, "{\"status\":\"abandoned\"}", "u1")).code(),
                "闭集外状态=422");
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/status",
                        Map.of("id", bookId), null, "{}", "u1")).code(), "缺 status=400");
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/status",
                        Map.of("id", bookId), null, "{\"status\":\"   \"}", "u1")).code(), "空白 status=400");
        assertEquals(ErrorCode.NOT_FOUND,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/status",
                        Map.of("id", bookId), null, "{\"status\":\"want\"}", "u2")).code(),
                "非属主改状态=404");
        assertEquals(ErrorCode.NOT_FOUND,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/status",
                        Map.of("id", "no-such"), null, "{\"status\":\"want\"}", "u1")).code(),
                "书不存在=404");
    }

    @Test
    @DisplayName("统一语义：PUT status=want 的书出现在想读清单；DELETE 想读后状态回 NULL")
    void wantsUnifiedWithStatusColumn() throws Exception {
        invoke("PUT", "/api/books/{id}/status", Map.of("id", bookId), null, "{\"status\":\"want\"}", "u1");
        Map<?, ?> list = (Map<?, ?>) body(invoke("GET", "/api/books/wants", Map.of(), null, null, "u1"));
        assertEquals(1L, list.get("count"), "status=want 即入想读清单（单一事实源）");
        assertEquals(204, status(invoke("DELETE", "/api/books/wants/{bookId}", Map.of("bookId", bookId),
                null, null, "u1")));
        assertNull(books().findByIdVisible(bookId, "u1").getReadStatus());
    }

    @Test
    @DisplayName("统计：册数/字节量/格式分布/状态分布/进度覆盖/书签笔记计数（仅本人书架）")
    void statsContentAndIsolation() throws Exception {
        // u1：bookId(epub, want, 有进度+书签+笔记) + otherBookId(pdf, 无状态)
        invoke("PUT", "/api/books/{id}/status", Map.of("id", bookId), null, "{\"status\":\"want\"}", "u1");
        insertProgress("u1", bookId);
        insertBookmark("u1", bookId);
        insertNote("u1", bookId);
        invoke("PUT", "/api/books/{id}/status", Map.of("id", otherBookId), null,
                "{\"status\":\"reading\"}", "u1");

        Map<?, ?> stats = (Map<?, ?>) body(invoke("GET", "/api/books/stats", Map.of(), null, null, "u1"));
        assertEquals(2L, stats.get("totalBooks"));
        assertEquals(1024L + 2048L, stats.get("totalFileSize"));
        Map<?, ?> byFormat = (Map<?, ?>) stats.get("byFormat");
        assertEquals(1L, byFormat.get("epub"));
        assertEquals(1L, byFormat.get("pdf"));
        assertEquals(0L, byFormat.get("cbz"), "白名单格式恒在分布（0 值）");
        Map<?, ?> byStatus = (Map<?, ?>) stats.get("byReadStatus");
        assertEquals(1L, byStatus.get("want"));
        assertEquals(1L, byStatus.get("reading"));
        assertEquals(0L, byStatus.get("finished"));
        assertEquals(0L, byStatus.get("unmarked"));
        assertEquals(1L, stats.get("withProgress"));
        assertEquals(1L, stats.get("bookmarks"));
        assertEquals(1L, stats.get("notes"));

        // u2 统计只含自己的书（基地 cbz 未标记）
        Map<?, ?> foreign = (Map<?, ?>) body(invoke("GET", "/api/books/stats", Map.of(), null, null, "u2"));
        assertEquals(1L, foreign.get("totalBooks"));
        assertEquals(0L, ((Map<?, ?>) foreign.get("byReadStatus")).get("want"));
        assertEquals(1L, ((Map<?, ?>) foreign.get("byFormat")).get("cbz"));
    }

    @Test
    @DisplayName("统计：unmarked 桶=状态 NULL 的书")
    void statsUnmarkedBucket() throws Exception {
        invoke("PUT", "/api/books/{id}/status", Map.of("id", bookId), null, "{\"status\":\"finished\"}", "u1");
        Map<?, ?> stats = (Map<?, ?>) body(invoke("GET", "/api/books/stats", Map.of(), null, null, "u1"));
        Map<?, ?> byStatus = (Map<?, ?>) stats.get("byReadStatus");
        assertEquals(1L, byStatus.get("finished"));
        assertEquals(1L, byStatus.get("unmarked"), "otherBookId 未标记入 unmarked 桶");
    }

    // ---------- 工具 ----------

    private BookStatusMapper statusMapper() {
        return data.mapper(BookStatusMapper.class);
    }

    private BookMapper books() {
        return data.mapper(BookMapper.class);
    }

    private BookTestExchange invoke(String method, String path, Map<String, String> pathVars,
                                    String query, String body, String userId) throws Exception {
        BookTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        BookTestExchange exchange = new BookTestExchange(method, path, pathVars, query, body);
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

    private void insertProgress(String userId, String bkId) {
        ReadingProgress p = new ReadingProgress();
        p.setId(UUID.randomUUID().toString());
        p.setUserId(userId);
        p.setBookId(bkId);
        p.setPosition("epubcfi(/6/4!4)");
        p.setPercent(42);
        p.setUpdatedAt(LocalDateTime.now());
        data.mapper(ProgressMapper.class).insert(p);
    }

    private void insertBookmark(String userId, String bkId) {
        BookBookmark bm = new BookBookmark();
        bm.setId(UUID.randomUUID().toString());
        bm.setUserId(userId);
        bm.setBookId(bkId);
        bm.setPosition("p-1");
        bm.setCreatedAt(LocalDateTime.now());
        data.mapper(BookBookmarkMapper.class).insert(bm);
    }

    private void insertNote(String userId, String bkId) {
        BookNote note = new BookNote();
        note.setId(UUID.randomUUID().toString());
        note.setUserId(userId);
        note.setBookId(bkId);
        note.setPosition("p-1");
        note.setText("这段写得好");
        note.setCreatedAt(LocalDateTime.now());
        data.mapper(BookNoteMapper.class).insert(note);
    }

    private String insert(String userId, String title, String format, long size) {
        Book b = new Book();
        b.setId(UUID.randomUUID().toString());
        b.setUserId(userId);
        b.setTitle(title);
        b.setAuthor("作者");
        b.setFormat(format);
        b.setObjectKey("books/" + userId + "/" + UUID.randomUUID() + "." + format);
        b.setFileSize(size);
        b.setCreatedAt(LocalDateTime.now());
        data.mapper(BookMapper.class).insert(b);
        return b.getId();
    }
}
