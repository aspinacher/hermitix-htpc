package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.mapper.ProgressMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.model.ReadingProgress;
import com.bb_docs.hermitix.book.service.BookConfig;
import com.bb_docs.hermitix.book.service.BookGuard;
import com.bb_docs.hermitix.book.service.BookStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第292轮修复守护（两项）：
 *
 * <p>① seed-data 产品观察 a：DELETE /api/books/{id} 必须随 DB 删除 purge 存储对象——
 * 残留对象=存储泄漏，复播种无从识别残留（music 侧 38≠36 复活同族）；media deleteMedia purge
 * 分支=既有先例口径。对象键真值 = book.object_key（上传写入，NOT NULL 唯一键）。
 *
 * <p>② books-verify ④：book_progress 此前删书不级联（ProgressMapper 无 deleteByBook →
 * 删书留孤儿进度行）→ 补级联 + 孤儿零残留断言；随行李删除同一事务（music deleteTrack
 * audit-286 I1-1/I1-2 同事务纪律）。
 *
 * <p>purge 契约：对象不存在幂等容忍；purge 失败不阻断 DB 删除——告警日志 + 响应披露
 * （purged=false + purgeError），禁静默。夹具：真实 H2 迁移 + 内存对象库替身（ObjectPurger 缝，
 * MusicEndpoints.ObjectPurger 同例，不连 S3）。
 */
class BookDeletePurgeTest {

    /** 内存对象库替身：ObjectPurger 缝的测试驱动（删除=从库中移除）。 */
    static final class FakeStore {
        final Map<String, Long> objects = new LinkedHashMap<>();

        void put(String key) {
            objects.put(key, 1024L);
        }

        boolean contains(String key) {
            return objects.containsKey(key);
        }
    }

    private BookH2DataAccess data;
    private BookTestRouter router;
    private FakeStore store;
    private String bookId;
    private String objectKey;
    private String otherBookId;
    private String otherObjectKey;

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        store = new FakeStore();
        bookId = insert("u1", "三体", "刘慈欣", "pdf", 1024L);
        objectKey = data.mapper(BookMapper.class).findById(bookId).getObjectKey();
        store.put(objectKey);
        otherBookId = insert("u1", "沙丘", "弗兰克·赫伯特", "epub", 2048L);
        otherObjectKey = data.mapper(BookMapper.class).findById(otherBookId).getObjectKey();
        store.put(otherObjectKey);
        // books-verify ④：目标书 + 对照书各一行阅读进度（对照行不得被级联误伤）
        insertProgress("u1", bookId, 50);
        insertProgress("u1", otherBookId, 30);
        router = new BookTestRouter();
        BookEndpoints.register(router,
                new BookEndpoints.Ctx(data, BookConfig.empty(), BookStorage.degraded(BookConfig.empty()),
                        new BookTestAuthService(), null, key -> store.objects.remove(key)));
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    @Test
    @DisplayName("删书 → 对象随删（store 零残留）+ 阅读进度级联零孤儿；对照书进度不受误伤")
    void deleteBookPurgesObjectAndProgressCascadeZeroResidue() throws Exception {
        BookTestExchange ex = invoke("u1", bookId);
        BookTestExchange.CapturedResponse resp = (BookTestExchange.CapturedResponse) ex.response();
        assertEquals(200, resp.status(), "删书响应 200（第292轮契约：status/bookId/objectKey/purged）");
        @SuppressWarnings("unchecked")
        Map<String, Object> body = (Map<String, Object>) resp.body();
        assertEquals("deleted", body.get("status"));
        assertEquals(Boolean.TRUE, body.get("purged"), "purge 成功披露");
        assertEquals(objectKey, body.get("objectKey"), "对象键披露 = book.object_key 真值");
        assertFalse(store.contains(objectKey), "对象已 purge（存储零残留）");
        assertNull(data.mapper(BookMapper.class).findById(bookId), "书籍本体 DB 无行");

        // books-verify ④：阅读进度级联——目标书零孤儿；对照书不受误伤
        assertNull(data.mapper(ProgressMapper.class).find("u1", bookId), "删书后阅读进度零孤儿行");
        assertNotNull(data.mapper(ProgressMapper.class).find("u1", otherBookId), "对照书进度不受误伤");
        assertTrue(store.contains(otherObjectKey), "对照书对象不受误伤");
        assertEquals(1, store.objects.size(), "存储仅余对照书对象（目标书零残留）");
    }

    @Test
    @DisplayName("purge 失败不阻断 DB 删除 + 响应披露（purged=false + purgeError），禁静默；进度级联仍提交")
    void purgeFailureDoesNotBlockDbDeleteAndIsDisclosed() throws Exception {
        BookTestRouter failRouter = new BookTestRouter();
        BookEndpoints.register(failRouter,
                new BookEndpoints.Ctx(data, BookConfig.empty(), BookStorage.degraded(BookConfig.empty()),
                        new BookTestAuthService(), null, key -> {
                            throw new IllegalStateException("对象存储不可用（模拟）");
                        }));
        BookTestRouter.Route route = failRouter.route("DELETE", "/api/books/{id}");
        assertNotNull(route, "路由必须注册: DELETE /api/books/{id}");
        BookTestExchange ex = new BookTestExchange("DELETE", "/api/books/" + bookId,
                Map.of("id", bookId), null, null);
        ex.attr(BookGuard.PRINCIPAL_ATTR,
                new Principal("u1", "u1", Set.of(), Set.of(), "test-device"));
        route.handler().handle(ex);
        BookTestExchange.CapturedResponse resp = (BookTestExchange.CapturedResponse) ex.response();
        assertEquals(200, resp.status(), "purge 失败不阻断删除响应（DB 已删）");
        @SuppressWarnings("unchecked")
        Map<String, Object> body = (Map<String, Object>) resp.body();
        assertEquals(Boolean.FALSE, body.get("purged"), "purge 失败披露");
        assertTrue(String.valueOf(body.get("purgeError")).contains("对象存储不可用"),
                "响应披露字段不得静默（告警日志同记）");
        assertNull(data.mapper(BookMapper.class).findById(bookId), "DB 删除不被 purge 失败阻断");
        assertNull(data.mapper(ProgressMapper.class).find("u1", bookId), "进度级联随 DB 事务提交（不被 purge 失败回滚）");
    }

    @Test
    @DisplayName("非属主 404：不触发 purge（对象仍在库中）、DB 行与进度无损")
    void nonOwnerDeleteDoesNotPurge() throws Exception {
        ApiException failure = assertThrows(ApiException.class, () -> invoke("u2", bookId));
        assertEquals(ErrorCode.NOT_FOUND, failure.code(), "非属主=不可见=404（既有语义不变）");
        assertTrue(store.contains(objectKey), "非属主删除不得触碰对象");
        assertNotNull(data.mapper(BookMapper.class).findById(bookId), "DB 行无损");
        assertNotNull(data.mapper(ProgressMapper.class).find("u1", bookId), "进度行无损");
    }

    // ---------- 工具 ----------

    private BookTestExchange invoke(String userId, String id) throws Exception {
        BookTestRouter.Route route = router.route("DELETE", "/api/books/{id}");
        assertNotNull(route, "路由必须注册: DELETE /api/books/{id}");
        BookTestExchange exchange = new BookTestExchange("DELETE", "/api/books/" + id,
                Map.of("id", id), null, null);
        exchange.attr(BookGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private String insert(String userId, String title, String author, String format, long size) {
        Book b = new Book();
        b.setId(UUID.randomUUID().toString());
        b.setUserId(userId);
        b.setTitle(title);
        b.setAuthor(author);
        b.setFormat(format);
        b.setObjectKey("books/" + userId + "/" + UUID.randomUUID() + "." + format);
        b.setFileSize(size);
        b.setCreatedAt(LocalDateTime.now());
        data.mapper(BookMapper.class).insert(b);
        return b.getId();
    }

    private void insertProgress(String userId, String book, int percent) {
        ReadingProgress p = new ReadingProgress();
        p.setId(UUID.randomUUID().toString());
        p.setUserId(userId);
        p.setBookId(book);
        p.setPosition("p" + percent);
        p.setPercent(percent);
        p.setUpdatedAt(LocalDateTime.now());
        data.mapper(ProgressMapper.class).insert(p);
    }
}