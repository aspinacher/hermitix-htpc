package com.bb_docs.hermitix.book;

import com.bb_docs.hermitix.book.service.BookConfig;
import com.bb_docs.hermitix.book.service.BookStorage;
import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.RoutePath;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.http.WsHandler;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;
import java.util.Optional;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;

/**
 * BOO-21 路由顺序回归：宿主 first-match-wins（RouterImpl.invokeRoute 注册序扫描 + RoutePath 匹配，
 * 镜像同 BookShelfRouteOrderTest/BookMarksRouteOrderTest）下，新增 /api/books/{id}/chapters
 * 不得遮蔽既有路由族（wants/stats/{id} 3 段族、categories/tree 静态段族、{id}/* 4 段族），
 * 且新路由自身可达。按 BookPlugin.start 注册序装配全部路由族后做匹配矩阵断言。
 */
class BookAudioRouteOrderTest {

    private FirstMatchRouter router;

    @BeforeEach
    void setUp() {
        BookH2DataAccess data = BookH2DataAccess.start();
        data.migrate(List.of(BookH2DataAccess.MIGRATION_LOCATION), BookH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.book.mapper.BookMappers.all());
        router = new FirstMatchRouter();
        BookEndpoints.Ctx ctx = new BookEndpoints.Ctx(data, BookConfig.empty(),
                BookStorage.degraded(BookConfig.empty()), new BookTestAuthService(), null);
        // 注册序 = BookPlugin.start 实际顺序（静态段先例与嵌套族全量在场）。
        BookReadingStatusEndpoints.register(router, ctx);
        BookEndpoints.register(router, ctx);
        BookMarksEndpoints.register(router, ctx);
        BookFormatEndpoints.register(router, ctx);
        BookMetadataEndpoints.register(router, ctx);
        BookAudioEndpoints.register(router, ctx);
    }

    record Probe(String method, String path, String expectedTemplate) {
    }

    @Test
    @DisplayName("匹配矩阵：新 chapters 路由可达，既有 29 条路由模板不被遮蔽")
    void routeMatchMatrix() {
        List<Probe> matrix = List.of(
                new Probe("POST", "/api/books/upload", "/api/books/upload"),
                new Probe("GET", "/api/books", "/api/books"),
                new Probe("GET", "/api/books/wants", "/api/books/wants"),
                new Probe("GET", "/api/books/stats", "/api/books/stats"),
                new Probe("GET", "/api/books/b1", "/api/books/{id}"),
                new Probe("DELETE", "/api/books/b1", "/api/books/{id}"),
                new Probe("GET", "/api/books/b1/read", "/api/books/{id}/read"),
                new Probe("GET", "/api/books/b1/content", "/api/books/{id}/content"),
                new Probe("GET", "/api/books/b1/progress", "/api/books/{id}/progress"),
                new Probe("PUT", "/api/books/b1/progress", "/api/books/{id}/progress"),
                // 新路由（本批）
                new Probe("GET", "/api/books/b1/chapters", "/api/books/{id}/chapters"),
                new Probe("GET", "/api/books/b1/pages", "/api/books/{id}/pages"),
                new Probe("GET", "/api/books/b1/bookmarks", "/api/books/{id}/bookmarks"),
                new Probe("POST", "/api/books/b1/bookmarks", "/api/books/{id}/bookmarks"),
                new Probe("DELETE", "/api/books/b1/bookmarks/m1", "/api/books/{id}/bookmarks/{markId}"),
                new Probe("GET", "/api/books/b1/notes", "/api/books/{id}/notes"),
                new Probe("POST", "/api/books/b1/notes", "/api/books/{id}/notes"),
                new Probe("PUT", "/api/books/b1/notes/n1", "/api/books/{id}/notes/{noteId}"),
                new Probe("DELETE", "/api/books/b1/notes/n1", "/api/books/{id}/notes/{noteId}"),
                new Probe("PUT", "/api/books/b1/metadata", "/api/books/{id}/metadata"),
                new Probe("GET", "/api/books/b1/metadata/extract", "/api/books/{id}/metadata/extract"),
                new Probe("GET", "/api/books/b1/categories", "/api/books/{id}/categories"),
                new Probe("POST", "/api/books/b1/categories/c1", "/api/books/{id}/categories/{catId}"),
                new Probe("DELETE", "/api/books/b1/categories/c1", "/api/books/{id}/categories/{catId}"),
                new Probe("PUT", "/api/books/{id}/status", "/api/books/{id}/status"),
                new Probe("DELETE", "/api/books/wants/b1", "/api/books/wants/{bookId}"),
                new Probe("GET", "/api/books/categories/tree", "/api/books/categories/tree"),
                new Probe("POST", "/api/books/categories/tree", "/api/books/categories/tree"),
                new Probe("PUT", "/api/books/categories/tree/c1", "/api/books/categories/tree/{id}"),
                new Probe("DELETE", "/api/books/categories/tree/c1", "/api/books/categories/tree/{id}"),
                new Probe("GET", "/api/books/categories/tree/c1/password", "/api/books/categories/tree/{id}/password"),
                new Probe("PUT", "/api/books/categories/tree/c1/password", "/api/books/categories/tree/{id}/password"),
                new Probe("DELETE", "/api/books/categories/tree/c1/password", "/api/books/categories/tree/{id}/password"),
                new Probe("POST", "/api/books/categories/tree/c1/unlock", "/api/books/categories/tree/{id}/unlock"),
                // 边界：categories 字面量与 chapters 字面量互异，互不遮蔽（此 weird 路径按 id=categories 处理属可接受语义）
                new Probe("GET", "/api/books/categories/chapters", "/api/books/{id}/chapters"),
                new Probe("GET", "/api/books/categories/read", "/api/books/{id}/read")
        );
        for (Probe probe : matrix) {
            String matched = router.firstMatchTemplate(probe.method(), probe.path());
            assertNotNull(matched,
                    "路由缺失: " + probe.method() + " " + probe.path());
            assertEquals(probe.expectedTemplate(), matched,
                    "first-match 模板漂移: " + probe.method() + " " + probe.path());
        }
        assertEquals(36, matrix.size(), "矩阵规模（防漏项自检）");
    }

    // ---------- 宿主等价 first-match-wins 路由表（镜像 RouterImpl.invokeRoute；只记模板不执行 handler） ----------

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

        /** 注册序扫描 + RoutePath 匹配 + 方法一致 → 首个命中模板（镜像 invokeRoute；无命中 → null）。 */
        String firstMatchTemplate(String method, String path) {
            for (MRoute route : routes) {
                Optional<java.util.Map<String, String>> vars = RoutePath.match(route.template(), path);
                if (vars.isEmpty()) {
                    continue;
                }
                if (!route.method().equals(method)) {
                    continue;
                }
                return route.template();
            }
            return null;
        }
    }
}
