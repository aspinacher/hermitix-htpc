package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.model.Book;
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

/**
 * BOO-02 元数据端点测试（真实 H2；extract 的 200 路径依赖真实 S3 不入单测——OPF 解析
 * 已由 BookEpubMetadataTest 全量覆盖，端点层在此钉权限/404/422/字段校验/部分更新/清除语义）。
 */
class BookMetadataEndpointsTest {

    private BookH2DataAccess data;
    private BookTestRouter router;
    private String epubBookId;
    private String pdfBookId;

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        epubBookId = insert("u1", "三体", "epub");
        pdfBookId = insert("u1", "沙丘", "pdf");
        insert("u2", "基地", "epub");
        router = new BookTestRouter();
        BookEndpoints.Ctx ctx = new BookEndpoints.Ctx(data, BookConfig.empty(),
                new BookStorage(BookConfig.empty()), new BookTestAuthService(), null);
        BookMetadataEndpoints.register(router, ctx);
    }

    @Test
    @DisplayName("元数据录入：四字段一次写入（ISBN 归一）；部分更新保留其余；显式 null 清除")
    void metadataLifecycle() throws Exception {
        BookTestExchange full = invoke("PUT", "/api/books/{id}/metadata", Map.of("id", epubBookId),
                "{\"isbn\":\"978-7-5366-9293-0\",\"publisher\":\"重庆出版社\",\"publishedYear\":2008,\"summary\":\"科幻经典\"}",
                "u1");
        assertEquals(200, status(full));
        Book written = (Book) body(full);
        assertEquals("9787536692930", written.getIsbn(), "ISBN 应去连字符归一");
        assertEquals("重庆出版社", written.getPublisher());
        assertEquals(2008, written.getPublishedYear());
        assertEquals("科幻经典", written.getSummary());

        // 部分更新：只改 publisher，其余保留
        Book partial = (Book) body(invoke("PUT", "/api/books/{id}/metadata", Map.of("id", epubBookId),
                "{\"publisher\":\"新出版社\"}", "u1"));
        assertEquals("新出版社", partial.getPublisher());
        assertEquals("9787536692930", partial.getIsbn(), "未提供字段不得被清空");
        assertEquals(2008, partial.getPublishedYear());
        assertEquals("科幻经典", partial.getSummary());

        // 显式 null 清除：只清 summary，其余保留
        Book cleared = (Book) body(invoke("PUT", "/api/books/{id}/metadata", Map.of("id", epubBookId),
                "{\"summary\":null}", "u1"));
        assertNull(cleared.getSummary(), "显式 null 应清除");
        assertEquals("9787536692930", cleared.getIsbn());
    }

    @Test
    @DisplayName("元数据校验：空体 400 / 全缺 422 / 非法 ISBN、年份越界、超列宽 422")
    void metadataValidation() throws Exception {
        assertEquals(ErrorCode.BAD_REQUEST,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/metadata",
                        Map.of("id", epubBookId), "", "u1")).code(), "空体=400");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/metadata",
                        Map.of("id", epubBookId), "{}", "u1")).code(), "四字段全缺=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/metadata",
                        Map.of("id", epubBookId), "{\"isbn\":\"123\"}", "u1")).code(), "非法 ISBN=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/metadata",
                        Map.of("id", epubBookId), "{\"isbn\":123}", "u1")).code(), "ISBN 非文本=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/metadata",
                        Map.of("id", epubBookId), "{\"publishedYear\":0}", "u1")).code(), "年份 0=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/metadata",
                        Map.of("id", epubBookId), "{\"publishedYear\":3000}", "u1")).code(), "年份 3000=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/metadata",
                        Map.of("id", epubBookId), "{\"publishedYear\":\"2008\"}", "u1")).code(), "年份非数字=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/metadata",
                        Map.of("id", epubBookId), "{\"summary\":\"" + "x".repeat(2049) + "\"}", "u1")).code(),
                "summary 超列宽=422");
        assertEquals(ErrorCode.VALIDATION,
                assertThrows(ApiException.class, () -> invoke("PUT", "/api/books/{id}/metadata",
                        Map.of("id", epubBookId), "{\"publisher\":\"   \"}", "u1")).code(), "空白 publisher=422");
        // 边界值合法：summary=2048、年份 1 与 2200
        assertEquals(200, status(invoke("PUT", "/api/books/{id}/metadata", Map.of("id", epubBookId),
                "{\"summary\":\"" + "x".repeat(2048) + "\"}", "u1")), "summary=2048 边界合法");
        assertEquals(200, status(invoke("PUT", "/api/books/{id}/metadata", Map.of("id", epubBookId),
                "{\"publishedYear\":1}", "u1")), "年份下界合法");
        assertEquals(200, status(invoke("PUT", "/api/books/{id}/metadata", Map.of("id", epubBookId),
                "{\"publishedYear\":2200}", "u1")), "年份上界合法");
    }

    @Test
    @DisplayName("属主隔离：非属主/不存在 → 404")
    void metadataOwnershipIsolation() {
        ApiException foreign = assertThrows(ApiException.class, () -> invoke("PUT",
                "/api/books/{id}/metadata", Map.of("id", epubBookId), "{\"publisher\":\"x\"}", "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "u2 改 u1 书元数据=404");
        ApiException missing = assertThrows(ApiException.class, () -> invoke("PUT",
                "/api/books/{id}/metadata", Map.of("id", "no-such"), "{\"publisher\":\"x\"}", "u1"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code(), "书不存在=404");
    }

    @Test
    @DisplayName("OPF 自提取：非 EPUB → 422；非属主 → 404；EPUB 属主路径无 S3 → 500")
    void extractFormatGuardAndOwnership() throws Exception {
        ApiException nonEpub = assertThrows(ApiException.class, () -> invoke("GET",
                "/api/books/{id}/metadata/extract", Map.of("id", pdfBookId), null, "u1"));
        assertEquals(ErrorCode.VALIDATION, nonEpub.code(), "非 EPUB 应 422");

        ApiException foreign = assertThrows(ApiException.class, () -> invoke("GET",
                "/api/books/{id}/metadata/extract", Map.of("id", epubBookId), null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "非属主=404");

        ApiException storage = assertThrows(ApiException.class, () -> invoke("GET",
                "/api/books/{id}/metadata/extract", Map.of("id", epubBookId), null, "u1"));
        assertEquals(ErrorCode.INTERNAL, storage.code(), "EPUB 属主路径无 S3 时应 500");
    }

    // ---------- 工具 ----------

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
