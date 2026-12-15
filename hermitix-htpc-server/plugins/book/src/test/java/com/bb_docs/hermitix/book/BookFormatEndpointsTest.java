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
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * BOO-11 CBZ 页面清单端点测试（真实 H2；存储 200 路径依赖真实 S3 不入单测——解析逻辑
 * 已由 BookCbzReaderTest 全量覆盖，端点层在此只钉权限/404/422/存储失败 500 口径）。
 */
class BookFormatEndpointsTest {

    private BookH2DataAccess data;
    private BookTestRouter router;
    private String cbzBookId;
    private String epubBookId;

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        cbzBookId = insert("u1", "漫画合集", "cbz");
        epubBookId = insert("u1", "三体", "epub");
        insert("u2", "基地", "cbz");
        router = new BookTestRouter();
        BookEndpoints.Ctx ctx = new BookEndpoints.Ctx(data, BookConfig.empty(),
                new BookStorage(BookConfig.empty()), new BookTestAuthService(), null);
        BookFormatEndpoints.register(router, ctx);
    }

    @Test
    @DisplayName("非 CBZ 书 → 422；CBZ 书属主访问触存储（测试环境无 S3 → 500，解析面另测）")
    void pagesFormatGuardAndStoragePath() throws Exception {
        ApiException nonCbz = assertThrows(ApiException.class, () -> invoke("GET", "/api/books/{id}/pages",
                Map.of("id", epubBookId), "u1"));
        assertEquals(ErrorCode.VALIDATION, nonCbz.code(), "非 CBZ 应 422");

        ApiException storage = assertThrows(ApiException.class, () -> invoke("GET", "/api/books/{id}/pages",
                Map.of("id", cbzBookId), "u1"));
        assertEquals(ErrorCode.INTERNAL, storage.code(), "CBZ 属主路径无 S3 时应 500（与 /content 同口径）");
    }

    @Test
    @DisplayName("属主隔离：非属主/不存在 → 404")
    void pagesOwnershipIsolation() {
        ApiException foreign = assertThrows(ApiException.class, () -> invoke("GET", "/api/books/{id}/pages",
                Map.of("id", cbzBookId), "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "u2 读 u1 的 CBZ 清单=404");
        ApiException missing = assertThrows(ApiException.class, () -> invoke("GET", "/api/books/{id}/pages",
                Map.of("id", "no-such"), "u1"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code(), "书不存在=404");
    }

    // ---------- 工具 ----------

    private BookTestExchange invoke(String method, String path, Map<String, String> pathVars,
                                    String userId) throws Exception {
        BookTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        BookTestExchange exchange = new BookTestExchange(method, path, pathVars, null, null);
        exchange.attr(BookGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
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
