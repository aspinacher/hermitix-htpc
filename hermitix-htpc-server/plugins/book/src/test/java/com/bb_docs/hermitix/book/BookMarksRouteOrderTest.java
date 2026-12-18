package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.mapper.BookMapper;
import com.bb_docs.hermitix.book.model.Book;
import com.bb_docs.hermitix.book.service.BookConfig;
import com.bb_docs.hermitix.book.service.BookGuard;
import com.bb_docs.hermitix.book.service.BookStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.RoutePath;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.http.WsHandler;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * BOO-04 路由顺序回归（对齐 MediaPlayerRouteOrderTest 模式）：
 * 1) 嵌套形态 /api/books/{id}/bookmarks|notes 与在役 /api/books/{id} 在宿主 first-match-wins
 *    （注册序扫描 + RoutePath 匹配，镜像 RouterImpl.invokeRoute）下互不遮蔽——按 BookPlugin.start
 *    实际注册序（BookEndpoints 先、BookMarksEndpoints 后）装配并分发验证；
 * 2) 反证：扁平 /api/books/bookmarks 形态会被 {id} 吞掉（404），故本批拒绝扁平形态；
 * 3) 401 门：全部标记路由均挂 BookGuard——无凭据一律 UNAUTHORIZED。
 */
class BookMarksRouteOrderTest {

    private BookH2DataAccess data;
    private String bookId;

    @BeforeEach
    void setUp() {
        data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        bookId = insertBook("u1", "三体", "epub");
    }

    @Test
    @DisplayName("嵌套形态与 {id} 路由共存：bookmarks/notes 命中标记端点，书路由不受影响")
    void nestedMarksRoutesCoexistWithItemIdRoutes() throws Exception {
        FirstMatchRouter router = new FirstMatchRouter();
        // BookPlugin.start 实际顺序：BookEndpoints 先、BookMarksEndpoints 后
        BookEndpoints.register(router, ctx());
        BookMarksEndpoints.register(router, ctx());

        // 1) 嵌套 bookmarks 命中标记端点（200 数组）——未被 {id} 端点吞掉
        HttpExchange marks = exchange("GET", "/api/books/" + bookId + "/bookmarks", Map.of("id", bookId), "u1");
        HttpExchange marksBound = router.dispatch(marks);
        assertEquals(200, captured(marksBound).status(), "嵌套 bookmarks 必须命中标记端点");
        assertInstanceOf(List.class, captured(marksBound).body(), "标记列表应为数组");

        // 2) /api/books/{id} 仍命中 getBook（200 书实体）
        HttpExchange detail = exchange("GET", "/api/books/" + bookId, Map.of("id", bookId), "u1");
        HttpExchange detailBound = router.dispatch(detail);
        assertEquals(200, captured(detailBound).status());
        assertInstanceOf(Book.class, captured(detailBound).body());

        // 3) 未知 id → 404（{id} 路由语义不变）
        HttpExchange missing = exchange("GET", "/api/books/no-such", Map.of("id", "no-such"), "u1");
        ApiException notFound = assertThrows(ApiException.class, () -> router.dispatch(missing));
        assertEquals(ErrorCode.NOT_FOUND, notFound.code());

        // 4) 同深度 categories 路由不受影响（字面段不同，互不遮蔽）
        HttpExchange categories = exchange("GET", "/api/books/" + bookId + "/categories",
                Map.of("id", bookId), "u1");
        HttpExchange categoriesBound = router.dispatch(categories);
        assertEquals(200, captured(categoriesBound).status());

        // 5) 3 段 DELETE /api/books/{id} 不被 5 段标记路由影响（级联删除路径可达；第292轮契约：200 {status/bookId/objectKey/purged}）
        HttpExchange del = exchange("DELETE", "/api/books/" + bookId, Map.of("id", bookId), "u1");
        HttpExchange delBound = router.dispatch(del);
        assertEquals(200, captured(delBound).status(), "删书可达且 200（第292轮契约升级）");
    }

    @Test
    @DisplayName("反证：扁平 /api/books/bookmarks 被 {id} 吞掉（404）——本批因此拒绝扁平形态")
    void flatFormWouldBeSwallowedByItemId() {
        FirstMatchRouter router = new FirstMatchRouter();
        BookEndpoints.register(router, ctx());
        BookMarksEndpoints.register(router, ctx());
        HttpExchange flat = exchange("GET", "/api/books/bookmarks", Map.of("id", "bookmarks"), "u1");
        ApiException swallowed = assertThrows(ApiException.class, () -> router.dispatch(flat));
        assertEquals(ErrorCode.NOT_FOUND, swallowed.code(),
                "扁平形态落入 {id}（id=bookmarks）→ 书不存在 404：注册序无法补救，故弃用");
    }

    @Test
    @DisplayName("401 门：7 条标记路由全部挂 BookGuard，无凭据一律 UNAUTHORIZED")
    void allMarksRoutesRequireAuth() throws Exception {
        MiddlewareCapturingRouter router = new MiddlewareCapturingRouter();
        BookMarksEndpoints.register(router, ctx());
        Map<String, Middleware> registered = router.registered();
        // 契约钉死：3 书签 + 4 笔记 = 7 条，且每条都带路由级中间件
        assertEquals(7, registered.size(), "标记路由应恰为 7 条");
        assertTrue(registered.containsKey("GET /api/books/{id}/bookmarks"));
        assertTrue(registered.containsKey("POST /api/books/{id}/bookmarks"));
        assertTrue(registered.containsKey("DELETE /api/books/{id}/bookmarks/{markId}"));
        assertTrue(registered.containsKey("GET /api/books/{id}/notes"));
        assertTrue(registered.containsKey("POST /api/books/{id}/notes"));
        assertTrue(registered.containsKey("PUT /api/books/{id}/notes/{noteId}"));
        assertTrue(registered.containsKey("DELETE /api/books/{id}/notes/{noteId}"));
        for (Middleware guard : registered.values()) {
            assertNotNull(guard, "每条标记路由必须挂中间件（鉴权门）");
            // 无 Authorization 头、无 token 查询参数 → BookGuard 直接 401（不触达 auth 服务）
            BookTestExchange anonymous = new BookTestExchange("GET", "/api/books/x/bookmarks",
                    Map.of("id", "x"), null, null);
            ApiException unauthorized = assertThrows(ApiException.class,
                    () -> guard.handle(anonymous, ex -> {
                        throw new AssertionError("无凭据不得放行到业务链");
                    }));
            assertEquals(ErrorCode.UNAUTHORIZED, unauthorized.code());
        }
    }

    // ---------- 宿主等价 first-match-wins 路由表（镜像 RouterImpl.invokeRoute） ----------

    /** 注册序扫描 + RoutePath 匹配 + 首个 path+method 命中即分发（中间件剥离：鉴权单独测）。 */
    private static final class FirstMatchRouter implements Router {

        private record MRoute(String method, String template, HttpHandler handler) {
        }

        private final List<MRoute> routes = new ArrayList<>();

        @Override
        public Router get(String path, HttpHandler handler) {
            routes.add(new MRoute("GET", path, handler));
            return this;
        }

        @Override
        public Router post(String path, HttpHandler handler) {
            routes.add(new MRoute("POST", path, handler));
            return this;
        }

        @Override
        public Router put(String path, HttpHandler handler) {
            routes.add(new MRoute("PUT", path, handler));
            return this;
        }

        @Override
        public Router delete(String path, HttpHandler handler) {
            routes.add(new MRoute("DELETE", path, handler));
            return this;
        }

        @Override
        public Router ws(String path, WsHandler handler) {
            return this;
        }

        @Override
        public Router use(Middleware middleware) {
            return this;
        }

        @Override
        public Router get(String path, Middleware middleware, HttpHandler handler) {
            return get(path, handler);
        }

        @Override
        public Router post(String path, Middleware middleware, HttpHandler handler) {
            return post(path, handler);
        }

        @Override
        public Router put(String path, Middleware middleware, HttpHandler handler) {
            return put(path, handler);
        }

        @Override
        public Router delete(String path, Middleware middleware, HttpHandler handler) {
            return delete(path, handler);
        }

        /** 返回实际承接响应的 bound exchange（withPathVars 在测试夹具里是复制语义，响应挂在副本上）。 */
        HttpExchange dispatch(HttpExchange exchange) throws Exception {
            boolean pathMatched = false;
            for (MRoute route : routes) {
                Optional<Map<String, String>> vars = RoutePath.match(route.template(), exchange.request().path());
                if (vars.isEmpty()) {
                    continue;
                }
                pathMatched = true;
                if (!route.method().equals(exchange.request().method())) {
                    continue;
                }
                HttpExchange bound = exchange.withPathVars(vars.get());
                route.handler().handle(bound);
                return bound;
            }
            if (pathMatched) {
                throw new ApiException(ErrorCode.METHOD_NOT_ALLOWED, "方法不允许");
            }
            throw new ApiException(ErrorCode.NOT_FOUND, "路径不存在");
        }
    }

    /** 只记录路由级中间件（键=方法+模板），供 401 门断言。 */
    private static final class MiddlewareCapturingRouter implements Router {

        private final Map<String, Middleware> registered = new LinkedHashMap<>();

        Map<String, Middleware> registered() {
            return registered;
        }

        @Override
        public Router get(String path, HttpHandler handler) {
            return this;
        }

        @Override
        public Router post(String path, HttpHandler handler) {
            return this;
        }

        @Override
        public Router put(String path, HttpHandler handler) {
            return this;
        }

        @Override
        public Router delete(String path, HttpHandler handler) {
            return this;
        }

        @Override
        public Router ws(String path, WsHandler handler) {
            return this;
        }

        @Override
        public Router use(Middleware middleware) {
            return this;
        }

        @Override
        public Router get(String path, Middleware middleware, HttpHandler handler) {
            registered.put("GET " + path, middleware);
            return this;
        }

        @Override
        public Router post(String path, Middleware middleware, HttpHandler handler) {
            registered.put("POST " + path, middleware);
            return this;
        }

        @Override
        public Router put(String path, Middleware middleware, HttpHandler handler) {
            registered.put("PUT " + path, middleware);
            return this;
        }

        @Override
        public Router delete(String path, Middleware middleware, HttpHandler handler) {
            registered.put("DELETE " + path, middleware);
            return this;
        }
    }

    // ---------- 工具 ----------

    private BookEndpoints.Ctx ctx() {
        // 第292轮：purge 缝 no-op 替身（删曲路径可达性测试不连 S3；purge 语义由 BookDeletePurgeTest 守护）
        return new BookEndpoints.Ctx(data, BookConfig.empty(),
                new BookStorage(BookConfig.empty()), new BookTestAuthService(), null, key -> {
                });
    }

    private HttpExchange exchange(String method, String path, Map<String, String> pathVars,
                                  String userId) {
        BookTestExchange exchange = new BookTestExchange(method, path, pathVars, null, null);
        exchange.attr(BookGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        return exchange;
    }

    private BookTestExchange.CapturedResponse captured(HttpExchange exchange) {
        return (BookTestExchange.CapturedResponse) exchange.response();
    }

    private String insertBook(String userId, String title, String format) {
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
