package com.bb_docs.hermitix.learn;

import com.bb_docs.hermitix.learn.mapper.CardMapper;
import com.bb_docs.hermitix.learn.mapper.DeckMapper;
import com.bb_docs.hermitix.learn.mapper.LearnMappers;
import com.bb_docs.hermitix.learn.model.Card;
import com.bb_docs.hermitix.learn.model.Deck;
import com.bb_docs.hermitix.learn.service.LearnGuard;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.HttpHandler;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.RoutePath;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.http.WsHandler;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 路由顺序回归（模式同 media MediaPlayerRouteOrderTest）：LRN-16/17 新路由必须先于
 * LearnEndpoints 的 /api/learn/decks/{id} 动态段族注册（宿主 RouterImpl first-match-wins），
 * 并按生产装配顺序实际分发验证可达性（静态段不被吞、动态段不受影响、404/405 语义保持）。
 */
class LearnRouteOrderTest {

    private static final String U1 = "u1";

    /** 本批新增的全部路由（METHOD + 模板）。 */
    private static final Set<String> NEW_ROUTES = Set.of(
            "GET /api/learn/shared/decks",
            "GET /api/learn/shared/decks/{id}",
            "GET /api/learn/decks/{id}/share",
            "POST /api/learn/decks/{id}/share",
            "DELETE /api/learn/decks/{id}/share",
            "GET /api/learn/decks/{id}/export",
            "POST /api/learn/decks/import");

    private LearnH2DataAccess data;
    private FirstMatchRouter router;
    private String deck1;
    private String card1;

    @BeforeEach
    void setUp() {
        data = LearnH2DataAccess.start();
        data.migrate(List.of(LearnH2DataAccess.MIGRATION_LOCATION), LearnH2DataAccess.HISTORY_TABLE);
        data.registerMappers(LearnMappers.all());
        router = new FirstMatchRouter();
        LearnEndpoints.Ctx ctx = new LearnEndpoints.Ctx(data, new LearnTestAuthService(), null);
        // 与 LearnPlugin.start 完全一致的注册顺序
        LearnDeckShareEndpoints.register(router, ctx);
        LearnDeckTransferEndpoints.register(router, ctx);
        LearnEndpoints.register(router, ctx);

        DeckMapper decks = data.mapper(DeckMapper.class);
        Deck d = new Deck();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(U1);
        d.setName("路由顺序卡组");
        d.setCreatedAt(LocalDateTime.now());
        decks.insert(d);
        deck1 = d.getId();
        Card c = new Card();
        c.setId(UUID.randomUUID().toString());
        c.setDeckId(deck1);
        c.setUserId(U1);
        c.setFront("f1");
        c.setBack("b1");
        c.setEase(250);
        c.setIntervalDays(0);
        c.setDueAt(LocalDateTime.now().minusHours(1));
        c.setCreatedAt(LocalDateTime.now());
        data.mapper(CardMapper.class).insert(c);
        card1 = c.getId();
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    @Test
    @DisplayName("注册顺序不变式：全部新路由先于 LearnEndpoints 的 /api/learn/decks/{id} 动态段族")
    void newRoutesRegisteredBeforeLegacyDynamicRoutes() {
        List<String> order = router.templates();
        int legacyDynamic = -1;
        for (int i = 0; i < order.size(); i++) {
            String template = order.get(i);
            if (template.contains("/api/learn/decks/{id}") && !NEW_ROUTES.contains(template)) {
                legacyDynamic = i;
                break;
            }
        }
        assertTrue(legacyDynamic >= 0, "对照组：必须存在既有 /api/learn/decks/{id} 动态段路由");
        for (String route : NEW_ROUTES) {
            int index = order.indexOf(route);
            assertTrue(index >= 0, "路由必须注册: " + route);
            assertTrue(index < legacyDynamic, route + " 必须先于既有动态段路由注册（first-match-wins 纪律）");
        }
    }

    @Test
    @DisplayName("分发可达：shared 列表/详情、import、export、share 管理全部命中新端点")
    @SuppressWarnings("unchecked")
    void newRoutesReachableInProductionOrder() throws Exception {
        HttpExchange list = dispatch("GET", "/api/learn/shared/decks", null, Map.of(), null);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) list.response()).status());
        assertTrue(((List<Object>) ((LearnTestExchange.CapturedResponse) list.response()).body()).size() >= 1,
                "shared 列表必须命中新端点而非 404/被吞");

        HttpExchange detail = dispatch("GET", "/api/learn/shared/decks/" + deck1, null, Map.of(), null);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) detail.response()).status());

        HttpExchange imported = dispatch("POST", "/api/learn/decks/import", null, Map.of(),
                "{\"format\":\"hermitix-learn-deck\",\"formatVersion\":1,\"deck\":{\"name\":\"导入\"},\"cards\":[]}");
        assertEquals(200, ((LearnTestExchange.CapturedResponse) imported.response()).status());

        HttpExchange exported = dispatch("GET", "/api/learn/decks/" + deck1 + "/export", null, Map.of(), null);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) exported.response()).status());
        Map<String, Object> payload = (Map<String, Object>) ((LearnTestExchange.CapturedResponse) exported.response()).body();
        assertEquals("hermitix-learn-deck", payload.get("format"));

        HttpExchange shared = dispatch("POST", "/api/learn/decks/" + deck1 + "/share", null, Map.of(),
                "{\"userId\":\"u2\"}");
        assertEquals(200, ((LearnTestExchange.CapturedResponse) shared.response()).status());
        HttpExchange members = dispatch("GET", "/api/learn/decks/" + deck1 + "/share", null, Map.of(), null);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) members.response()).status());
        HttpExchange unshared = dispatch("DELETE", "/api/learn/decks/" + deck1 + "/share", "userId=u2",
                Map.of(), null);
        assertTrue(((LearnTestExchange.CapturedResponse) unshared.response()).isNoContent());
    }

    @Test
    @DisplayName("既有路由不受影响：decks 列表、卡片列表、复习队列仍按原样命中")
    @SuppressWarnings("unchecked")
    void legacyRoutesUnaffected() throws Exception {
        HttpExchange decks = dispatch("GET", "/api/learn/decks", null, Map.of(), null);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) decks.response()).status());

        HttpExchange cards = dispatch("GET", "/api/learn/decks/" + deck1 + "/cards", null, Map.of(), null);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) cards.response()).status());
        assertEquals(1, ((List<Card>) ((LearnTestExchange.CapturedResponse) cards.response()).body()).size());

        HttpExchange review = dispatch("GET", "/api/learn/review", null, Map.of(), null);
        assertEquals(200, ((LearnTestExchange.CapturedResponse) review.response()).status());
        // 注：/api/learn/stats 不在本测试分发——dailyStats 用 DATE_SUB/INTERVAL（H2 2.x 不支持，G20 已知项）。
    }

    @Test
    @DisplayName("匹配语义保持：未知路径 404；路径命中但方法不符 405（宿主 RouterImpl 口径）")
    void unknownPath404AndWrongMethod405() throws Exception {
        ApiException notFound = assertThrows(ApiException.class,
                () -> dispatch("GET", "/api/learn/nope", null, Map.of(), null));
        assertEquals(ErrorCode.NOT_FOUND, notFound.code());

        ApiException wrongMethod = assertThrows(ApiException.class,
                () -> dispatch("PUT", "/api/learn/shared/decks", null, Map.of(), null));
        assertEquals(ErrorCode.METHOD_NOT_ALLOWED, wrongMethod.code());
    }

    private LearnTestExchange dispatch(String method, String template, String query,
                                       Map<String, String> pathVars, String body) throws Exception {
        LearnTestExchange exchange = new LearnTestExchange(method, template, query, pathVars, body);
        exchange.attr(LearnGuard.PRINCIPAL_ATTR,
                new Principal(U1, U1, Set.of(), Set.of(), "test-device"));
        router.dispatch(exchange);
        return exchange;
    }

    /** first-match-wins 路由表：与宿主 RouterImpl 语义一致（RoutePath.match + 登记序 + 405/404）。 */
    private static final class FirstMatchRouter implements Router {

        private record Entry(String method, String template, HttpHandler handler) {
        }

        private final List<Entry> entries = new ArrayList<>();

        @Override
        public Router get(String path, HttpHandler handler) {
            entries.add(new Entry("GET", path, handler));
            return this;
        }

        @Override
        public Router post(String path, HttpHandler handler) {
            entries.add(new Entry("POST", path, handler));
            return this;
        }

        @Override
        public Router put(String path, HttpHandler handler) {
            entries.add(new Entry("PUT", path, handler));
            return this;
        }

        @Override
        public Router delete(String path, HttpHandler handler) {
            entries.add(new Entry("DELETE", path, handler));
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

        List<String> templates() {
            return entries.stream().map(entry -> entry.method() + " " + entry.template()).toList();
        }

        void dispatch(HttpExchange exchange) throws Exception {
            String path = exchange.request().path();
            boolean pathMatched = false;
            for (Entry entry : entries) {
                Optional<Map<String, String>> vars = RoutePath.match(entry.template(), path);
                if (vars.isEmpty()) {
                    continue;
                }
                pathMatched = true;
                if (!entry.method().equals(exchange.request().method())) {
                    continue;
                }
                entry.handler().handle(exchange.withPathVars(vars.get()));
                return;
            }
            if (pathMatched) {
                throw new ApiException(ErrorCode.METHOD_NOT_ALLOWED, "方法不允许: " + path);
            }
            throw new ApiException(ErrorCode.NOT_FOUND, "路径不存在: " + path);
        }
    }
}
