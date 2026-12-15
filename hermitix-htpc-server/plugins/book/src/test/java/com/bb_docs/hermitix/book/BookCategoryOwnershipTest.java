package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookCategoryMapper;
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
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * 安全收口（SEC-04 同型，docs-security 批基线，boo-audio 批顺带）：
 * PUT/DELETE /api/books/categories/tree/{id} 原无属主校验（任何认证用户可改/删他人分类）
 * → ownedCategory 收口（对齐四密码路由既有惯例：非属主/不存在=404，book 契约表无 403）。
 * 正反例：非属主改/删=404 且数据不动；属主改/删照常。
 *
 * <p>读口径核验登记（不改）：GET /api/books/categories/tree 为全局树（findAll，第187轮 V2 建成形态，
 * bookshelf category_id 筛选契约依赖）——按任务书「全局口径有先例则登记不改」留证回报，
 * 是否用户化待契约归属裁决。
 */
class BookCategoryOwnershipTest {

    private BookH2DataAccess data;
    private BookTestRouter router;
    private String catA;
    private String catB;

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        catA = insertCategory("u1", "A 的文学");
        catB = insertCategory("u2", "B 的推理");
        router = new BookTestRouter();
        BookEndpoints.Ctx ctx = new BookEndpoints.Ctx(data, BookConfig.empty(),
                BookStorage.degraded(BookConfig.empty()), new BookTestAuthService(), null);
        BookEndpoints.register(router, ctx);
    }

    @Test
    @DisplayName("非属主 PUT 改分类 → 404 且名称不动（原缺口：任何认证用户可改）")
    void nonOwnerCannotUpdate() throws Exception {
        ApiException failure = assertThrows(ApiException.class, () -> invoke("PUT",
                "/api/books/categories/tree/{id}", Map.of("id", catB),
                """
                {"name":"被篡改"}
                """
                , "u1"));
        assertEquals(ErrorCode.NOT_FOUND, failure.code(), "非属主=404（无 403）");
        assertEquals("B 的推理", data.mapper(BookCategoryMapper.class).findById(catB).getName(),
                "数据必须原样（拒改后禁产生副作用）");
    }

    @Test
    @DisplayName("非属主 DELETE 删分类 → 404 且行还在（原缺口：任何认证用户可删）")
    void nonOwnerCannotDelete() throws Exception {
        ApiException failure = assertThrows(ApiException.class, () -> invoke("DELETE",
                "/api/books/categories/tree/{id}", Map.of("id", catB), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, failure.code(), "非属主=404（无 403）");
        assertNotNull(data.mapper(BookCategoryMapper.class).findById(catB),
                "非属主拒删后行必须还在");
    }

    @Test
    @DisplayName("属主 PUT/DELETE 照常（收口不破既有语义）：改名 200、删除 204")
    void ownerStillWorks() throws Exception {
        assertEquals(200, invoke("PUT", "/api/books/categories/tree/{id}", Map.of("id", catA),
                """
                {"name":"A 的文学（改名）"}
                """
                , "u1"), "属主改名照常");
        assertEquals("A 的文学（改名）", data.mapper(BookCategoryMapper.class).findById(catA).getName());
        // deleteCategory 既有契约 = 200 {deleted, rows}（非 noContent；本批只收口属主校验，不改回包形态）。
        assertEquals(200, invoke("DELETE", "/api/books/categories/tree/{id}", Map.of("id", catA), null, "u1"),
                "属主删除照常");
        assertNull(data.mapper(BookCategoryMapper.class).findById(catA), "删除后行消失");
    }

    @Test
    @DisplayName("分类不存在 → 404（与 ownedCategory 既有口径一致）")
    void missingCategoryNotFound() {
        ApiException putFailure = assertThrows(ApiException.class, () -> invoke("PUT",
                "/api/books/categories/tree/{id}", Map.of("id", UUID.randomUUID().toString()),
                """
                {"name":"x"}
                """
                , "u1"));
        assertEquals(ErrorCode.NOT_FOUND, putFailure.code());
        ApiException delFailure = assertThrows(ApiException.class, () -> invoke("DELETE",
                "/api/books/categories/tree/{id}", Map.of("id", UUID.randomUUID().toString()), null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, delFailure.code());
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
