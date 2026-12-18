package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.mapper.TrackTagMapper;
import com.bb_docs.hermitix.music.model.TrackTag;
import com.bb_docs.hermitix.music.service.MusicConfig;
import com.bb_docs.hermitix.music.service.MusicGuard;
import com.bb_docs.hermitix.music.service.MusicScanService;
import com.bb_docs.hermitix.music.service.MusicStorage;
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
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * MUS-04 曲目标签端点测试（契约盘点卷3 T-MUS-05 planned POST/DELETE /tracks/{id}/tags；
 * 真实 H2 迁移 + 端点 handler；MusicRatingEndpointsTest 同模式）。
 *
 * <p>覆盖：POST 写入/幂等（唯一键去重）/trim/边界 400（空串/超长/非字符串/缺字段/坏 JSON）；
 * DELETE 移除/幂等 204/query 参数 400；404（非属主=不可见=不存在，music 契约表无 403）；
 * 用户级 (user_id, track_id, tag) 数据层隔离；唯一键 DB 实证；
 * 路由顺序（先于 MusicEndpoints 注册不吞 DELETE /tracks/{id} 与歌词/评分族）+ guard 401。
 */
class MusicTagEndpointsTest {

    private MusicH2DataAccess data;
    private MusicTestRouter router;
    private String trackId;
    private String foreignTrackId;

    @BeforeEach
    void setUp() {
        data = MusicH2DataAccess.start();
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.music.mapper.MusicMappers.all());
        new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects("music/周杰伦/范特西/01 - 爱情悬崖.mp3")).scan(null, "u1");
        new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects("music/孙燕姿/我要的幸福/01 - 开始懂了.mp3")).scan(null, "u2");
        trackId = data.mapper(TrackMapper.class).search("爱情悬崖", 10, 0).get(0).getId();
        foreignTrackId = data.mapper(TrackMapper.class).search("开始懂了", 10, 0).get(0).getId();
        router = new MusicTestRouter();
        MusicTagEndpoints.register(router, ctx());
        MusicEndpoints.register(router, ctx());
    }

    private MusicEndpoints.Ctx ctx() {
        return new MusicEndpoints.Ctx(data, MusicConfig.empty(), new MusicStorage(MusicConfig.empty()),
                null, new MusicTestAuthService(), null, key -> {
                });
    }

    // ---------- POST 写入/幂等 ----------

    @Test
    @DisplayName("POST 标签写入成功；重复 POST 幂等（唯一键去重不落新行）")
    void postTagWritesAndIsIdempotent() throws Exception {
        MusicTestExchange first = invoke("POST", "/api/music/tracks/{id}/tags",
                Map.of("id", trackId), null, "{\"tag\":\"摇滚\"}", "u1");
        assertEquals(200, status(first));
        assertEquals(trackId, body(first).get("trackId"));
        assertEquals("摇滚", body(first).get("tag"));

        MusicTestExchange second = invoke("POST", "/api/music/tracks/{id}/tags",
                Map.of("id", trackId), null, "{\"tag\":\"摇滚\"}", "u1");
        assertEquals(200, status(second), "重复 POST 幂等 200");

        TrackTagMapper tags = data.mapper(TrackTagMapper.class);
        assertEquals(1, tags.countByUserAndTrack("u1", trackId), "幂等不得产生第二行");
        TrackTag row = tags.findByUserAndTrackAndTag("u1", trackId, "摇滚");
        assertNotNull(row);
        assertNotNull(row.getCreatedAt());

        // 同曲目不同标签并存
        invoke("POST", "/api/music/tracks/{id}/tags", Map.of("id", trackId), null,
                "{\"tag\":\"华语\"}", "u1");
        assertEquals(2, tags.countByUserAndTrack("u1", trackId));
    }

    @Test
    @DisplayName("POST 标签名 trim 后存储（\" 摇滚 \" → \"摇滚\"）")
    void postTagTrimsSurroundingWhitespace() throws Exception {
        MusicTestExchange e = invoke("POST", "/api/music/tracks/{id}/tags",
                Map.of("id", trackId), null, "{\"tag\":\"  摇滚  \"}", "u1");
        assertEquals(200, status(e));
        assertEquals("摇滚", body(e).get("tag"));
        assertNotNull(data.mapper(TrackTagMapper.class).findByUserAndTrackAndTag("u1", trackId, "摇滚"));
        assertNull(data.mapper(TrackTagMapper.class).findByUserAndTrackAndTag("u1", trackId, "  摇滚  "));
    }

    @Test
    @DisplayName("POST 边界 400：空串/空白/超长/非字符串/缺字段/空 body/坏 JSON；均不落库")
    void postTagBoundaryRejects400() throws Exception {
        String long65 = "x".repeat(65);
        String[] badBodies = {
                "{\"tag\":\"\"}", "{\"tag\":\"   \"}", "{\"tag\":\"" + long65 + "\"}",
                "{\"tag\":123}", "{\"tag\":true}", "{\"tag\":null}",
                "{\"tag\":[\"a\"]}", "{\"tag\":{\"n\":\"a\"}}",
                "{\"tags\":\"a\"}", "", "not-json"
        };
        for (String bad : badBodies) {
            ApiException failure = assertThrows(ApiException.class,
                    () -> invoke("POST", "/api/music/tracks/{id}/tags",
                            Map.of("id", trackId), null, bad, "u1"),
                    "应拒绝: " + bad);
            assertEquals(ErrorCode.BAD_REQUEST, failure.code(), "应 400: " + bad);
        }
        assertEquals(0, data.mapper(TrackTagMapper.class).countByUserAndTrack("u1", trackId),
                "拒绝不得落库");
        assertEquals(64, body(invoke("POST", "/api/music/tracks/{id}/tags", Map.of("id", trackId),
                null, "{\"tag\":\"" + "x".repeat(64) + "\"}", "u1")).get("tag").toString().length(),
                "64 字符边界内合法");
    }

    // ---------- DELETE 移除/幂等 ----------

    @Test
    @DisplayName("DELETE 标签移除 204；重复 DELETE 幂等（无行亦 204）")
    void deleteTagRemovesAndIsIdempotent() throws Exception {
        invoke("POST", "/api/music/tracks/{id}/tags", Map.of("id", trackId), null,
                "{\"tag\":\"摇滚\"}", "u1");
        MusicTestExchange removed = invoke("DELETE", "/api/music/tracks/{id}/tags",
                Map.of("id", trackId), "tag=摇滚", null, "u1");
        assertEquals(204, status(removed));
        assertNull(data.mapper(TrackTagMapper.class).findByUserAndTrackAndTag("u1", trackId, "摇滚"));

        MusicTestExchange again = invoke("DELETE", "/api/music/tracks/{id}/tags",
                Map.of("id", trackId), "tag=摇滚", null, "u1");
        assertEquals(204, status(again), "重复删除幂等 204");
    }

    @Test
    @DisplayName("DELETE 边界 400：缺 tag 参数/空值/超长；既有标签不受影响")
    void deleteTagRequiresValidQueryParam() throws Exception {
        invoke("POST", "/api/music/tracks/{id}/tags", Map.of("id", trackId), null,
                "{\"tag\":\"摇滚\"}", "u1");
        String long65 = "x".repeat(65);
        String[] badQueries = { null, "", "tag=", "tag=" + long65 };
        for (String bad : badQueries) {
            ApiException failure = assertThrows(ApiException.class,
                    () -> invoke("DELETE", "/api/music/tracks/{id}/tags",
                            Map.of("id", trackId), bad, null, "u1"),
                    "应拒绝 query: " + bad);
            assertEquals(ErrorCode.BAD_REQUEST, failure.code(), "应 400: " + bad);
        }
        assertEquals(1, data.mapper(TrackTagMapper.class).countByUserAndTrack("u1", trackId),
                "400 拒绝不得误删既有标签");
    }

    // ---------- 404 属主隔离 ----------

    @Test
    @DisplayName("非属主曲目 POST/DELETE 均 404 且不落标签行（不可见=不存在，无 403）")
    void foreignTrackRejected404OnWrite() throws Exception {
        ApiException post = assertThrows(ApiException.class, () -> invoke("POST",
                "/api/music/tracks/{id}/tags", Map.of("id", foreignTrackId), null,
                "{\"tag\":\"摇滚\"}", "u1"));
        assertEquals(ErrorCode.NOT_FOUND, post.code());
        ApiException delete = assertThrows(ApiException.class, () -> invoke("DELETE",
                "/api/music/tracks/{id}/tags", Map.of("id", foreignTrackId), "tag=摇滚", null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, delete.code());
        assertEquals(0, data.mapper(TrackTagMapper.class).countByUserAndTrack("u1", foreignTrackId),
                "不得为不可见曲目落标签行");

        ApiException missing = assertThrows(ApiException.class, () -> invoke("POST",
                "/api/music/tracks/{id}/tags", Map.of("id", "no-such-track"), null,
                "{\"tag\":\"摇滚\"}", "u1"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code());
    }

    @Test
    @DisplayName("用户级隔离：(user_id, track_id, tag) 三维作用域，跨用户行互不可见不误删")
    void userLevelIsolationAtDataLayer() throws Exception {
        invoke("POST", "/api/music/tracks/{id}/tags", Map.of("id", trackId), null,
                "{\"tag\":\"摇滚\"}", "u1");
        // 数据层直接落一行 u2 的同名标签（绕过端点，模拟他用户行）
        TrackTag foreign = tagRow("u2", trackId, "摇滚");
        assertEquals(1, data.mapper(TrackTagMapper.class).insert(foreign));

        TrackTagMapper tags = data.mapper(TrackTagMapper.class);
        assertEquals(1, tags.countByUserAndTrack("u1", trackId));
        assertEquals(1, tags.countByUserAndTrack("u2", trackId));
        TrackTag u1Row = tags.findByUserAndTrackAndTag("u1", trackId, "摇滚");
        TrackTag u2Row = tags.findByUserAndTrackAndTag("u2", trackId, "摇滚");
        assertNotNull(u1Row);
        assertNotNull(u2Row);
        assertFalse(u1Row.getId().equals(u2Row.getId()), "两用户各自独立行");

        // u1 端点删除只移除 u1 行，u2 行保留
        assertEquals(204, status(invoke("DELETE", "/api/music/tracks/{id}/tags",
                Map.of("id", trackId), "tag=摇滚", null, "u1")));
        assertNull(tags.findByUserAndTrackAndTag("u1", trackId, "摇滚"));
        assertNotNull(tags.findByUserAndTrackAndTag("u2", trackId, "摇滚"), "u2 行不得被 u1 删除波及");
    }

    @Test
    @DisplayName("唯一键 DB 实证：同 (user_id, track_id, tag) 第二次插入被拒，首行不丢")
    void tagUniqueKeyEnforced() {
        TrackTagMapper tags = data.mapper(TrackTagMapper.class);
        assertEquals(1, tags.insert(tagRow("u1", trackId, "摇滚")));
        assertThrows(Exception.class, () -> tags.insert(tagRow("u1", trackId, "摇滚")));
        assertNotNull(tags.findByUserAndTrackAndTag("u1", trackId, "摇滚"), "首行不得丢失");
    }

    // ---------- 路由顺序 + guard ----------

    @Test
    @DisplayName("插件实际注册顺序：标签路由可达且不吞 DELETE /tracks/{id} 与歌词/评分族；错误方法 405")
    void pluginOrderKeepsRoutesIntact() throws Exception {
        OrderedTestRouter ordered = new OrderedTestRouter();
        // 按 MusicPlugin.start 实际顺序：歌词 → 评分 → 标签 → MusicEndpoints
        MusicLyricsEndpoints.register(ordered, ctx());
        MusicRatingEndpoints.register(ordered, ctx());
        MusicTagEndpoints.register(ordered, ctx());
        MusicEndpoints.register(ordered, ctx());

        MusicTestExchange post = principal("u1", "POST", "/api/music/tracks/" + trackId + "/tags",
                Map.of("id", trackId), null, "{\"tag\":\"摇滚\"}");
        ordered.dispatch(post);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) post.response()).status());

        MusicTestExchange delete = principal("u1", "DELETE", "/api/music/tracks/" + trackId + "/tags",
                Map.of("id", trackId), "tag=摇滚", null);
        ordered.dispatch(delete);
        assertEquals(204, ((MusicTestExchange.CapturedResponse) delete.response()).status());

        // 评分/歌词路由族仍可达
        MusicTestExchange rating = principal("u1", "PUT", "/api/music/tracks/" + trackId + "/rating",
                Map.of("id", trackId), null, "{\"rating\":4}");
        ordered.dispatch(rating);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) rating.response()).status());

        MusicTestExchange lyrics = principal("u1", "PUT", "/api/music/tracks/" + trackId + "/lyrics",
                Map.of("id", trackId), null, "{\"content\":\"[00:01.00]词\"}");
        ordered.dispatch(lyrics);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) lyrics.response()).status());

        // DELETE /api/music/tracks/{id} 必须仍命中 deleteTrack（不被标签路由族吞掉）
        MusicTestExchange deleteTrack = principal("u1", "DELETE", "/api/music/tracks/" + trackId,
                Map.of("id", trackId), null, null);
        ordered.dispatch(deleteTrack);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) deleteTrack.response()).status(),
                "第292轮契约：删曲 200 {status/trackId/objectKey/purged}");
        assertNull(data.mapper(TrackMapper.class).findById(trackId), "删曲后 DB 查不到");

        // 路径命中但方法不符 → 405（宿主语义）
        MusicTestExchange wrongMethod = principal("u1", "GET", "/api/music/tracks/" + foreignTrackId + "/tags",
                Map.of("id", foreignTrackId), null, null);
        ApiException failure = assertThrows(ApiException.class, () -> ordered.dispatch(wrongMethod));
        assertEquals(ErrorCode.METHOD_NOT_ALLOWED, failure.code());
    }

    @Test
    @DisplayName("标签两条路由均挂且仅挂一个路由级 guard 中间件（401 纪律）")
    void tagRoutesCarryGuardMiddleware() {
        OrderedTestRouter ordered = new OrderedTestRouter();
        MusicTagEndpoints.register(ordered, ctx());
        assertEquals(1, ordered.middlewareCount("POST /api/music/tracks/{id}/tags"));
        assertEquals(1, ordered.middlewareCount("DELETE /api/music/tracks/{id}/tags"));
    }

    @Test
    @DisplayName("guard 401：标签路由无凭证 → UNAUTHORIZED（链不执行）")
    void guardRejectsMissingCredentials() {
        AuthServiceStub auth = new AuthServiceStub();
        Middleware guard = MusicGuard.guard(auth);
        MusicTestExchange exchange = new MusicTestExchange("POST", "/api/music/tracks/t1/tags",
                Map.of(), null, (String) null);
        AtomicBoolean proceeded = new AtomicBoolean(false);
        ApiException failure = assertThrows(ApiException.class,
                () -> guard.handle(exchange, ex -> proceeded.set(true)));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
        assertFalse(proceeded.get(), "无凭证不得放行到 handler");
    }

    // ---------- 工具 ----------

    private TrackTag tagRow(String userId, String trackId, String tag) {
        TrackTag row = new TrackTag();
        row.setId(UUID.randomUUID().toString());
        row.setUserId(userId);
        row.setTrackId(trackId);
        row.setTag(tag);
        row.setCreatedAt(LocalDateTime.now());
        return row;
    }

    private MusicTestExchange invoke(String method, String path, Map<String, String> pathVars,
                                     String query, String body, String userId) throws Exception {
        MusicTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        MusicTestExchange exchange = new MusicTestExchange(method, path, pathVars, query, body);
        exchange.attr(MusicGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private MusicTestExchange principal(String userId, String method, String path,
                                        Map<String, String> pathVars, String query, String body) {
        MusicTestExchange exchange = new MusicTestExchange(method, path, pathVars, query, body);
        exchange.attr(MusicGuard.PRINCIPAL_ATTR, new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        return exchange;
    }

    private static int status(MusicTestExchange e) {
        return ((MusicTestExchange.CapturedResponse) e.response()).status();
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> body(MusicTestExchange e) {
        return (Map<String, Object>) ((MusicTestExchange.CapturedResponse) e.response()).body();
    }

    /** guard 401 单测用最小 AuthService 替身（MusicRatingEndpointsTest 同口径）。 */
    private static final class AuthServiceStub implements com.bb_docs.hermitix.server.api.spi.AuthService {
        @Override
        public Middleware guard() {
            return (exchange, chain) -> chain.proceed(exchange);
        }

        @Override
        public Principal authenticate(String token) {
            throw new UnsupportedOperationException();
        }

        @Override
        public void setUserRole(String userId, String role) {
            throw new UnsupportedOperationException();
        }

        @Override
        public void setUserDisabled(String userId, boolean disabled) {
            throw new UnsupportedOperationException();
        }

        @Override
        public void resetUserPassword(String userId, String newPassword) {
            throw new UnsupportedOperationException();
        }

        @Override
        public void requirePermission(String permission) {
            throw new UnsupportedOperationException();
        }

        @Override
        public Principal current() {
            throw new UnsupportedOperationException();
        }
    }

    /** 保序 first-match-wins 路由表（宿主 RouterImpl.invokeRoute 同语义；RoutePath 复用；两先例测试同构）。 */
    static final class OrderedTestRouter implements Router {

        record Route(String method, String template, HttpHandler handler, List<Middleware> middlewares) {
        }

        private final List<Route> routes = new ArrayList<>();

        @Override
        public Router get(String path, HttpHandler handler) {
            routes.add(new Route("GET", path, handler, List.of()));
            return this;
        }

        @Override
        public Router post(String path, HttpHandler handler) {
            routes.add(new Route("POST", path, handler, List.of()));
            return this;
        }

        @Override
        public Router put(String path, HttpHandler handler) {
            routes.add(new Route("PUT", path, handler, List.of()));
            return this;
        }

        @Override
        public Router delete(String path, HttpHandler handler) {
            routes.add(new Route("DELETE", path, handler, List.of()));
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
            routes.add(new Route("GET", path, handler, List.of(middleware)));
            return this;
        }

        @Override
        public Router post(String path, Middleware middleware, HttpHandler handler) {
            routes.add(new Route("POST", path, handler, List.of(middleware)));
            return this;
        }

        @Override
        public Router put(String path, Middleware middleware, HttpHandler handler) {
            routes.add(new Route("PUT", path, handler, List.of(middleware)));
            return this;
        }

        @Override
        public Router delete(String path, Middleware middleware, HttpHandler handler) {
            routes.add(new Route("DELETE", path, handler, List.of(middleware)));
            return this;
        }

        void dispatch(HttpExchange exchange) throws Exception {
            String path = exchange.request().path();
            String method = exchange.request().method();
            boolean pathMatched = false;
            for (Route route : routes) {
                Optional<Map<String, String>> vars = RoutePath.match(route.template(), path);
                if (vars.isEmpty()) {
                    continue;
                }
                pathMatched = true;
                if (!route.method().equals(method)) {
                    continue;
                }
                route.handler().handle(exchange.withPathVars(vars.get()));
                return;
            }
            if (pathMatched) {
                throw new ApiException(ErrorCode.METHOD_NOT_ALLOWED, "方法不允许: " + method + " " + path);
            }
            throw new ApiException(ErrorCode.NOT_FOUND, "路径不存在: " + path);
        }

        int middlewareCount(String methodAndTemplate) {
            int space = methodAndTemplate.indexOf(' ');
            String method = methodAndTemplate.substring(0, space);
            String template = methodAndTemplate.substring(space + 1);
            return routes.stream()
                    .filter(r -> r.method().equals(method) && r.template().equals(template))
                    .map(r -> r.middlewares().size())
                    .findFirst().orElse(-1);
        }
    }
}
