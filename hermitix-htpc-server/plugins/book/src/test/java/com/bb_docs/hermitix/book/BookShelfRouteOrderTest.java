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
 * BOO-24/BOO-11/BOO-02 新路由族顺序回归（对齐 BookMarksRouteOrderTest 模式）：
 * 1) /api/books/wants 与 /api/books/stats 为 3 段静态，与在役 /api/books/{id} 同段数——
 *   宿主 first-match-wins（RouterImpl.invokeRoute 注册序扫描 + RoutePath 匹配）下，
 *   BookPlugin 以「BookReadingStatusEndpoints 先于 BookEndpoints」的顺序注册方可不被 {id} 吞掉；
 * 2) 反证：注册序颠倒时 wants/stats 被 {id} 吞掉（id=wants/stats → 书不存在 404）；
 * 3) 嵌套新路由（status/pages/metadata）与在役路由段数/字面段不同，互不遮蔽；
 * 4) 401 门：新路由族 8 条全部挂 BookGuard——无凭据一律 UNAUTHORIZED。
 */
class BookShelfRouteOrderTest {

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
    @DisplayName("BookPlugin 注册序：wants/stats 命中新端点，{id} 与书架/上传不受影响")
    void pluginOrderGivesStaticRoutesPriority() throws Exception {
        FirstMatchRouter router = new FirstMatchRouter();
        // BookPlugin.start 实际顺序：BookReadingStatusEndpoints 先、BookEndpoints 后
        BookReadingStatusEndpoints.register(router, ctx());
        BookEndpoints.register(router, ctx());
        BookMarksEndpoints.register(router, ctx());
        BookFormatEndpoints.register(router, ctx());
        BookMetadataEndpoints.register(router, ctx());

        // 1) wants 命中想读清单端点（200 {items,count,...}），未被 getBook 吞掉
        HttpExchange wants = router.dispatch(exchange("GET", "/api/books/wants", Map.of(), "u1"));
        Map<?, ?> wantsBody = (Map<?, ?>) captured(wants).body();
        assertEquals(200, captured(wants).status());
        assertTrue(wantsBody.containsKey("count"), "wants 应命中想读清单（回 count 键）");

        // 2) stats 命中统计端点
        HttpExchange stats = router.dispatch(exchange("GET", "/api/books/stats", Map.of(), "u1"));
        Map<?, ?> statsBody = (Map<?, ?>) captured(stats).body();
        assertEquals(200, captured(stats).status());
        assertTrue(statsBody.containsKey("totalBooks"), "stats 应命中统计端点");

        // 3) POST wants 命中加入端点（201 新标记）
        BookTestExchange add = new BookTestExchange("POST", "/api/books/wants", Map.of(), null,
                "{\"bookId\":\"" + bookId + "\"}");
        add.attr(BookGuard.PRINCIPAL_ATTR, principal("u1"));
        HttpExchange added = router.dispatch(add);
        assertEquals(201, captured(added).status(), "加入想读应 201");

        // 4) /api/books/{id} 仍命中 getBook（200 书实体）
        HttpExchange detail = router.dispatch(exchange("GET", "/api/books/" + bookId,
                Map.of("id", bookId), "u1"));
        assertEquals(200, captured(detail).status());
        assertInstanceOf(Book.class, captured(detail).body());

        // 5) 书架（2 段）与上传路由不受影响
        HttpExchange shelf = router.dispatch(exchange("GET", "/api/books", Map.of(), "u1"));
        assertEquals(200, captured(shelf).status());
        assertNotNull(router.findRoute("POST", "/api/books/upload"), "上传路由必须仍在注册表");

        // 6) 未知 id → 404（{id} 语义不变）
        ApiException notFound = assertThrows(ApiException.class,
                () -> router.dispatch(exchange("GET", "/api/books/no-such", Map.of("id", "no-such"), "u1")));
        assertEquals(ErrorCode.NOT_FOUND, notFound.code());
    }

    @Test
    @DisplayName("反证：注册序颠倒时 wants/stats 被 {id} 吞掉（404）——BookPlugin 顺序即契约")
    void reversedOrderWouldBeSwallowed() {
        FirstMatchRouter router = new FirstMatchRouter();
        BookEndpoints.register(router, ctx());
        BookReadingStatusEndpoints.register(router, ctx());
        ApiException swallowed = assertThrows(ApiException.class,
                () -> router.dispatch(exchange("GET", "/api/books/wants", Map.of("id", "wants"), "u1")));
        assertEquals(ErrorCode.NOT_FOUND, swallowed.code(),
                "注册序颠倒时 {id} 先吞 wants → 书不存在 404：证明 BookPlugin 先注册新类不可调换");
        ApiException statsSwallowed = assertThrows(ApiException.class,
                () -> router.dispatch(exchange("GET", "/api/books/stats", Map.of("id", "stats"), "u1")));
        assertEquals(ErrorCode.NOT_FOUND, statsSwallowed.code());
    }

    @Test
    @DisplayName("嵌套新路由（status/pages/metadata）与在役路由共存不遮蔽")
    void nestedRoutesCoexist() throws Exception {
        FirstMatchRouter router = new FirstMatchRouter();
        BookReadingStatusEndpoints.register(router, ctx());
        BookEndpoints.register(router, ctx());
        BookMarksEndpoints.register(router, ctx());
        BookFormatEndpoints.register(router, ctx());
        BookMetadataEndpoints.register(router, ctx());

        // PUT status 命中新端点（200 实体）
        BookTestExchange status = new BookTestExchange("PUT", "/api/books/" + bookId + "/status",
                Map.of("id", bookId), null, "{\"status\":\"reading\"}");
        status.attr(BookGuard.PRINCIPAL_ATTR, principal("u1"));
        assertEquals(200, captured(router.dispatch(status)).status());

        // GET pages 命中新端点（非 CBZ → 422，证明未被 {id}/read 等吞掉）
        ApiException pages = assertThrows(ApiException.class, () -> router.dispatch(
                exchange("GET", "/api/books/" + bookId + "/pages", Map.of("id", bookId), "u1")));
        assertEquals(ErrorCode.VALIDATION, pages.code(), "epub 书 pages 应 422（命中新端点而非 404）");

        // GET metadata/extract 命中新端点（非 EPUB 之外的路径可达性：epub 书 → 存储层 500）
        ApiException extract = assertThrows(ApiException.class, () -> router.dispatch(
                exchange("GET", "/api/books/" + bookId + "/metadata/extract", Map.of("id", bookId), "u1")));
        assertEquals(ErrorCode.INTERNAL, extract.code(), "epub 书 extract 无 S3 应 500（命中新端点）");

        // 在役嵌套路由（bookmarks/progress）不受影响
        HttpExchange marks = router.dispatch(exchange("GET", "/api/books/" + bookId + "/bookmarks",
                Map.of("id", bookId), "u1"));
        assertEquals(200, captured(marks).status());
        HttpExchange progress = router.dispatch(exchange("GET", "/api/books/" + bookId + "/progress",
                Map.of("id", bookId), "u1"));
        assertEquals(200, captured(progress).status());
    }

    @Test
    @DisplayName("401 门：新路由族 8 条全部挂 BookGuard，无凭据一律 UNAUTHORIZED")
    void allNewRoutesRequireAuth() {
        MiddlewareCapturingRouter router = new MiddlewareCapturingRouter();
        BookReadingStatusEndpoints.register(router, ctx());
        BookFormatEndpoints.register(router, ctx());
        BookMetadataEndpoints.register(router, ctx());
        Map<String, Middleware> registered = router.registered();
        assertEquals(8, registered.size(), "新路由族应恰为 8 条（想读3+统计1+状态1+pages1+元数据2）");
        assertTrue(registered.containsKey("GET /api/books/wants"));
        assertTrue(registered.containsKey("POST /api/books/wants"));
        assertTrue(registered.containsKey("DELETE /api/books/wants/{bookId}"));
        assertTrue(registered.containsKey("GET /api/books/stats"));
        assertTrue(registered.containsKey("PUT /api/books/{id}/status"));
        assertTrue(registered.containsKey("GET /api/books/{id}/pages"));
        assertTrue(registered.containsKey("PUT /api/books/{id}/metadata"));
        assertTrue(registered.containsKey("GET /api/books/{id}/metadata/extract"));
        for (Middleware guard : registered.values()) {
            assertNotNull(guard, "每条新路由必须挂中间件（鉴权门）");
            BookTestExchange anonymous = new BookTestExchange("GET", "/api/books/wants",
                    Map.of(), null, null);
            ApiException unauthorized = assertThrows(ApiException.class,
                    () -> guard.handle(anonymous, ex -> {
                        throw new AssertionError("无凭据不得放行到业务链");
                    }));
            assertEquals(ErrorCode.UNAUTHORIZED, unauthorized.code());
        }
    }

    // ---------- 宿主等价 first-match-wins 路由表（镜像 RouterImpl.invokeRoute） ----------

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

        MRoute findRoute(String method, String template) {
            return routes.stream()
                    .filter(r -> r.method().equals(method) && r.template().equals(template))
                    .findFirst().orElse(null);
        }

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
        return new BookEndpoints.Ctx(data, BookConfig.empty(),
                new BookStorage(BookConfig.empty()), new BookTestAuthService(), null);
    }

    private Principal principal(String userId) {
        return new Principal(userId, userId, Set.of(), Set.of(), "test-device");
    }

    private HttpExchange exchange(String method, String path, Map<String, String> pathVars, String userId) {
        BookTestExchange exchange = new BookTestExchange(method, path, pathVars, null, null);
        exchange.attr(BookGuard.PRINCIPAL_ATTR, principal(userId));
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
