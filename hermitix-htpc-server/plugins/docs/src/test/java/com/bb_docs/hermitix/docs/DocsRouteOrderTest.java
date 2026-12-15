package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.server.api.http.RoutePath;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;
import java.util.Optional;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 路由顺序回归（first-match-wins 纪律）：新路由族 annotation/cell/trash 的静态段必须先于
 * /api/docs/{id} 注册，否则静态路径被动态段吞掉（对齐 tags/block 既有纪律与 media/book/music 批先例）。
 * 纯注册断言——不触库（Ctx 仅 auth 需实例；DocsGuard.guard 在注册期被调用）。
 */
class DocsRouteOrderTest {

    private DocsTestRouter router;

    @BeforeEach
    void setUp() {
        router = new DocsTestRouter();
        DocsEndpoints.register(router, new DocsEndpoints.Ctx(null, null, null, new DocsTestAuthService(), false, null, null));
    }

    /** 模拟宿主 RouterImpl：按注册顺序首个 RoutePath 命中。 */
    private String firstMatch(String method, String path) {
        for (DocsTestRouter.Route route : router.ordered()) {
            if (!route.method().equals(method)) {
                continue;
            }
            Optional<Map<String, String>> matched = RoutePath.match(route.path(), path);
            if (matched.isPresent()) {
                return route.path();
            }
        }
        return null;
    }

    @Test
    @DisplayName("静态段先于 {id}：trash/annotation 全族 + block 子路径命中自身模板")
    void staticRoutesWinOverDynamicSegment() {
        // 探针三元组：{method, path, 期望首个命中模板}
        String[][] probes = {
                {"GET", "/api/docs/trash", "/api/docs/trash"},
                {"DELETE", "/api/docs/trash", "/api/docs/trash"},
                {"DELETE", "/api/docs/trash/x", "/api/docs/trash/{id}"},
                {"POST", "/api/docs/trash/restore", "/api/docs/trash/restore"},
                {"POST", "/api/docs/trash/purge-expired", "/api/docs/trash/purge-expired"},
                {"GET", "/api/docs/annotation", "/api/docs/annotation"},
                {"POST", "/api/docs/annotation", "/api/docs/annotation"},
                {"PUT", "/api/docs/annotation/x", "/api/docs/annotation/{id}"},
                {"DELETE", "/api/docs/annotation/x", "/api/docs/annotation/{id}"},
                {"PUT", "/api/docs/block/x/cell", "/api/docs/block/{id}/cell"},
                // 既有纪律回归（tags/block 族）
                {"GET", "/api/docs/tags", "/api/docs/tags"},
                {"GET", "/api/docs/tags/tree", "/api/docs/tags/tree"},
                {"GET", "/api/docs/block", "/api/docs/block"},
                {"GET", "/api/docs/block/x", "/api/docs/block/{id}"},
                // 动态段仍可达（未被新静态路由误吞）
                {"GET", "/api/docs/some-uuid", "/api/docs/{id}"},
                {"DELETE", "/api/docs/some-uuid", "/api/docs/{id}"},
                {"GET", "/api/docs/some-uuid/preview", "/api/docs/{id}/preview"},
        };
        for (String[] probe : probes) {
            String actual = firstMatch(probe[0], probe[1]);
            assertEquals(probe[2], actual,
                    probe[0] + " " + probe[1] + " 首个命中应为 " + probe[2]);
        }
    }


    @Test
    @DisplayName("新路由族注册齐全（4+1+5=10 条新路由全部在册）")
    void allNewRoutesRegistered() {
        List<String> registered = router.ordered().stream()
                .map(r -> r.method() + " " + r.path())
                .toList();
        for (String expected : List.of(
                "POST /api/docs/annotation",
                "GET /api/docs/annotation",
                "PUT /api/docs/annotation/{id}",
                "DELETE /api/docs/annotation/{id}",
                "PUT /api/docs/block/{id}/cell",
                "GET /api/docs/trash",
                "POST /api/docs/trash/restore",
                "POST /api/docs/trash/purge-expired",
                "DELETE /api/docs/trash",
                "DELETE /api/docs/trash/{id}")) {
            assertTrue(registered.contains(expected), "新路由未注册: " + expected);
        }
    }
}
