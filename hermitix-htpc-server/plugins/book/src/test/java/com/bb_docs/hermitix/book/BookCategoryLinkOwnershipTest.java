package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookCategoryMapper;
import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.model.BookCategory;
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
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * 安全收口（SEC-04 同族，book-sec2 批）：POST/DELETE /api/books/{id}/categories/{catId} 分类链接端点
 * 原单侧从属缺口——link 校验书从属但分类仅查存在（A 可把书链入 B 的分类=引用注入）；unlink 零校验
 * （A 可摘除任意书/分类链接）；GET 列表零校验（A 可枚举任意书的分类链接）。
 * 收口口径=ownedCategory 惯例（非属主/不存在=404，book 契约表无 403）+ link/unlink 双侧从属对称
 * （书可见 findByIdVisible + 分类属主）。
 * 正反例：A 链入/摘除 B 分类=404 且数据不动；属主照常（含幂等重链既有语义）；分类/书不存在=404。
 */
class BookCategoryLinkOwnershipTest {

    private BookH2DataAccess data;
    private BookTestRouter router;
    private String bookA;
    private String bookB;
    private String catA;
    private String catB;

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        bookA = insertBook("u1", "u1 的书");
        bookB = insertBook("u2", "u2 的书");
        catA = insertCategory("u1", "u1 的分类");
        catB = insertCategory("u2", "u2 的分类");
        router = new BookTestRouter();
        BookEndpoints.Ctx ctx = new BookEndpoints.Ctx(data, BookConfig.empty(),
                BookStorage.degraded(BookConfig.empty()), new BookTestAuthService(), null);
        BookEndpoints.register(router, ctx);
    }

    @Test
    @DisplayName("非属主把本书链入他人分类 → 404 且不落链接行（原缺口：引用注入）")
    void nonOwnerCannotLinkOwnBookToForeignCategory() throws Exception {
        ApiException failure = assertThrows(ApiException.class, () -> invoke("POST",
                "/api/books/{id}/categories/{catId}", Map.of("id", bookA, "catId", catB), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, failure.code(), "非属主分类=404（无 403）");
        assertTrue(data.mapper(BookCategoryMapper.class).linksByBook(bookA).isEmpty(),
                "拒链后 u1 的书不得产生链接行");
        assertTrue(data.mapper(BookCategoryMapper.class).bookIdsByCategory(catB).isEmpty(),
                "u2 的分类不得被挂外来书链接");
    }

    @Test
    @DisplayName("非属主摘除他人分类链接 → 404 且既有链接行原样（原缺口：unlink 零校验）")
    void nonOwnerCannotUnlinkForeignCategory() throws Exception {
        // 数据准备：u2 把本书链入自己分类（合法路径）
        assertEquals(200, invoke("POST", "/api/books/{id}/categories/{catId}",
                Map.of("id", bookB, "catId", catB), null, "u2"));
        // u1 对 u2 的分类发起摘除（分类非属主 → 分类从属校验拦截）
        ApiException failure = assertThrows(ApiException.class, () -> invoke("DELETE",
                "/api/books/{id}/categories/{catId}", Map.of("id", bookA, "catId", catB), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, failure.code(), "非属主分类=404（无 403）");
        assertTrue(data.mapper(BookCategoryMapper.class).linksByBook(bookA).isEmpty(),
                "拒摘后 u1 的书不得新增链接");
        assertEquals(1, data.mapper(BookCategoryMapper.class).linksByBook(bookB).size(),
                "u2 的既有链接行必须原样");
        assertEquals(List.of(bookB), data.mapper(BookCategoryMapper.class).bookIdsByCategory(catB),
                "u2 分类的书集合不得变化");
    }

    @Test
    @DisplayName("unlink 对称双侧从属：对他人书发起摘除 → 404（书从属校验）")
    void cannotUnlinkForeignBookFromOwnCategory() throws Exception {
        ApiException failure = assertThrows(ApiException.class, () -> invoke("DELETE",
                "/api/books/{id}/categories/{catId}", Map.of("id", bookB, "catId", catA), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, failure.code(), "非属主书=不可见=404");
    }

    @Test
    @DisplayName("属主链入/摘除照常（收口不破既有语义）：链入 200、幂等重链不加行、摘除 200 后行消失")
    void ownerLinkUnlinkStillWorks() throws Exception {
        assertEquals(200, invoke("POST", "/api/books/{id}/categories/{catId}",
                Map.of("id", bookA, "catId", catA), null, "u1"), "属主链入照常");
        assertEquals(1, data.mapper(BookCategoryMapper.class).linksByBook(bookA).size(), "链入后一行");
        assertEquals(200, invoke("POST", "/api/books/{id}/categories/{catId}",
                Map.of("id", bookA, "catId", catA), null, "u1"), "幂等重链（既有语义）");
        assertEquals(1, data.mapper(BookCategoryMapper.class).linksByBook(bookA).size(),
                "幂等重链不得新增行");
        assertEquals(200, invoke("DELETE", "/api/books/{id}/categories/{catId}",
                Map.of("id", bookA, "catId", catA), null, "u1"), "属主摘除照常");
        assertTrue(data.mapper(BookCategoryMapper.class).linksByBook(bookA).isEmpty(), "摘除后链接行消失");
    }

    @Test
    @DisplayName("分类不存在 → link/unlink 均 404（与 ownedCategory 既有口径一致）")
    void missingCategoryNotFound() {
        ApiException link = assertThrows(ApiException.class, () -> invoke("POST",
                "/api/books/{id}/categories/{catId}",
                Map.of("id", bookA, "catId", UUID.randomUUID().toString()), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, link.code());
        ApiException unlink = assertThrows(ApiException.class, () -> invoke("DELETE",
                "/api/books/{id}/categories/{catId}",
                Map.of("id", bookA, "catId", UUID.randomUUID().toString()), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, unlink.code());
    }

    @Test
    @DisplayName("书不存在/非属主 → link/unlink 均 404（书从属校验保持）")
    void missingOrForeignBookNotFound() {
        ApiException missing = assertThrows(ApiException.class, () -> invoke("POST",
                "/api/books/{id}/categories/{catId}",
                Map.of("id", UUID.randomUUID().toString(), "catId", catA), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code(), "书不存在=404");
        ApiException foreign = assertThrows(ApiException.class, () -> invoke("POST",
                "/api/books/{id}/categories/{catId}", Map.of("id", bookB, "catId", catA), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "书非属主=不可见=404");
        ApiException unlinkForeign = assertThrows(ApiException.class, () -> invoke("DELETE",
                "/api/books/{id}/categories/{catId}", Map.of("id", bookB, "catId", catA), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, unlinkForeign.code(), "unlink 书非属主=404");
    }

    @Test
    @DisplayName("GET 链接列表：属主 200 有链接；非属主 404（原缺口：零校验枚举）")
    void bookCategoriesRequiresBookVisibility() throws Exception {
        assertEquals(200, invoke("POST", "/api/books/{id}/categories/{catId}",
                Map.of("id", bookA, "catId", catA), null, "u1"), "数据准备：属主链入");
        assertEquals(200, invoke("GET", "/api/books/{id}/categories",
                Map.of("id", bookA), null, "u1"), "属主枚举自己书的分类链接");
        ApiException foreign = assertThrows(ApiException.class, () -> invoke("GET",
                "/api/books/{id}/categories", Map.of("id", bookA), null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "非属主枚举他人书分类链接=404");
    }

    // ---------- 工具 ----------

    private int invoke(String method, String template, Map<String, String> pathVars, String bodyJson,
            String userId) throws Exception {
        BookTestRouter.Route route = router.route(method, template);
        assertNotNull(route);
        BookTestExchange exchange = new BookTestExchange(method, template, pathVars, null, bodyJson);
        exchange.attr(BookGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return ((BookTestExchange.CapturedResponse) exchange.response()).status();
    }

    private String insertBook(String userId, String title) {
        Book book = new Book();
        book.setId(UUID.randomUUID().toString());
        book.setUserId(userId);
        book.setTitle(title);
        book.setAuthor("tester");
        book.setFormat("epub");
        book.setObjectKey("books/" + userId + "/" + UUID.randomUUID() + ".epub");
        book.setFileSize(1024L);
        book.setCreatedAt(LocalDateTime.now());
        data.mapper(BookMapper.class).insert(book);
        return book.getId();
    }

    private String insertCategory(String userId, String name) {
        BookCategory cat = new BookCategory();
        cat.setId(UUID.randomUUID().toString());
        cat.setUserId(userId);
        cat.setName(name);
        cat.setCreatedAt(LocalDateTime.now());
        data.mapper(BookCategoryMapper.class).insert(cat);
        return cat.getId();
    }
}
