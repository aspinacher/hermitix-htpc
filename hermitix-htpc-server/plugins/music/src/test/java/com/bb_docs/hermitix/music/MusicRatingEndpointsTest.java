package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.mapper.TrackRatingMapper;
import com.bb_docs.hermitix.music.model.TrackRating;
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
 * MUS-04 曲目评分端点测试（真实 H2 迁移 + 端点 handler；MusicOwnershipTest/MusicLyricsEndpointsTest 同模式）。
 *
 * <p>覆盖：PUT 1~5 写入/覆盖/0 清除；GET 全函数（未评分=0）；边界 400（越界/非整数/缺字段/坏 JSON）；
 * 404（非属主=不可见=不存在，music 契约表无 403）；用户级隔离（一人一曲目一行）；唯一键 DB 实证；
 * 路由顺序（先于 MusicEndpoints 注册不吞 DELETE /tracks/{id} 与歌词族）+ guard 401。
 */
class MusicRatingEndpointsTest {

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
        MusicRatingEndpoints.register(router, ctx());
        MusicEndpoints.register(router, ctx());
    }

    private MusicEndpoints.Ctx ctx() {
        return new MusicEndpoints.Ctx(data, MusicConfig.empty(), new MusicStorage(MusicConfig.empty()),
                null, new MusicTestAuthService(), null, key -> {
                });
    }

    // ---------- 写入/覆盖/清除 ----------

    @Test
    @DisplayName("PUT 1~5 写入成功；重复 PUT 覆盖同一行（用户级唯一）")
    void putRatingWritesAndOverwrites() throws Exception {
        MusicTestExchange first = invoke("PUT", "/api/music/tracks/{id}/rating",
                Map.of("id", trackId), null, "{\"rating\":4}", "u1");
        assertEquals(200, status(first));
        assertEquals(4, body(first).get("rating"));
        assertEquals(trackId, body(first).get("trackId"));

        MusicTestExchange second = invoke("PUT", "/api/music/tracks/{id}/rating",
                Map.of("id", trackId), null, "{\"rating\":5}", "u1");
        assertEquals(200, status(second));
        assertEquals(5, body(second).get("rating"));

        TrackRatingMapper ratings = data.mapper(TrackRatingMapper.class);
        assertEquals(1, ratings.countByUser("u1"), "覆盖不得产生第二行");
        TrackRating row = ratings.findByUserAndTrack("u1", trackId);
        assertNotNull(row);
        assertEquals(5, row.getRating());
        assertNotNull(row.getCreatedAt());
        assertNotNull(row.getUpdatedAt());
    }

    @Test
    @DisplayName("PUT rating=0 清除（删行，幂等）；字符串数字亦收")
    void putRatingZeroClearsAndStringAccepted() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/rating", Map.of("id", trackId), null,
                "{\"rating\":\"4\"}", "u1");
        assertEquals(4, data.mapper(TrackRatingMapper.class).findByUserAndTrack("u1", trackId).getRating());

        MusicTestExchange cleared = invoke("PUT", "/api/music/tracks/{id}/rating",
                Map.of("id", trackId), null, "{\"rating\":0}", "u1");
        assertEquals(200, status(cleared));
        assertEquals(0, body(cleared).get("rating"));
        assertNull(data.mapper(TrackRatingMapper.class).findByUserAndTrack("u1", trackId),
                "rating=0=清除（行删除，回到未评分基线）");

        MusicTestExchange again = invoke("PUT", "/api/music/tracks/{id}/rating",
                Map.of("id", trackId), null, "{\"rating\":0}", "u1");
        assertEquals(200, status(again), "重复清除幂等 200");
    }

    // ---------- 读取全函数 ----------

    @Test
    @DisplayName("GET 未评分恒回 rating=0（全函数不 404）；写入后回写值")
    void getRatingIsTotalFunction() throws Exception {
        MusicTestExchange fresh = invoke("GET", "/api/music/tracks/{id}/rating",
                Map.of("id", trackId), null, null, "u1");
        assertEquals(200, status(fresh));
        assertEquals(0, body(fresh).get("rating"), "未评分=0 基线");

        invoke("PUT", "/api/music/tracks/{id}/rating", Map.of("id", trackId), null,
                "{\"rating\":3}", "u1");
        MusicTestExchange rated = invoke("GET", "/api/music/tracks/{id}/rating",
                Map.of("id", trackId), null, null, "u1");
        assertEquals(3, body(rated).get("rating"));
    }

    // ---------- 400 边界 ----------

    @Test
    @DisplayName("评分边界 400：-1/6/3.5/非数字/布尔/缺字段/空 body/坏 JSON；均不落库")
    void ratingBoundaryRejects400() throws Exception {
        String[] badBodies = {
                "{\"rating\":-1}", "{\"rating\":6}", "{\"rating\":3.5}",
                "{\"rating\":\"abc\"}", "{\"rating\":true}", "{\"rating\":null}",
                "{\"stars\":4}", "{\"rating\":}", "", "not-json"
        };
        for (String bad : badBodies) {
            ApiException failure = assertThrows(ApiException.class,
                    () -> invoke("PUT", "/api/music/tracks/{id}/rating",
                            Map.of("id", trackId), null, bad, "u1"),
                    "应拒绝: " + bad);
            assertEquals(ErrorCode.BAD_REQUEST, failure.code(), "应 400: " + bad);
        }
        assertEquals(0, data.mapper(TrackRatingMapper.class).countByUser("u1"), "拒绝不得落库");
    }

    @Test
    @DisplayName("边界内 0 与 5 合法；track id 空白 → 400")
    void ratingEndpointsBoundaries() throws Exception {
        assertEquals(5, body(invoke("PUT", "/api/music/tracks/{id}/rating",
                Map.of("id", trackId), null, "{\"rating\":5}", "u1")).get("rating"));
        assertEquals(1, body(invoke("PUT", "/api/music/tracks/{id}/rating",
                Map.of("id", trackId), null, "{\"rating\":1}", "u1")).get("rating"));
        ApiException blank = assertThrows(ApiException.class, () -> invoke("GET",
                "/api/music/tracks/{id}/rating", Map.of("id", "  "), null, null, "u1"));
        assertEquals(ErrorCode.BAD_REQUEST, blank.code());
    }

    // ---------- 404 属主隔离 ----------

    @Test
    @DisplayName("非属主曲目 GET/PUT 均 404 且不落评分行（不可见=不存在，无 403）")
    void foreignTrackRejected404() throws Exception {
        ApiException get = assertThrows(ApiException.class, () -> invoke("GET",
                "/api/music/tracks/{id}/rating", Map.of("id", foreignTrackId), null, null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, get.code());
        ApiException put = assertThrows(ApiException.class, () -> invoke("PUT",
                "/api/music/tracks/{id}/rating", Map.of("id", foreignTrackId), null,
                "{\"rating\":5}", "u1"));
        assertEquals(ErrorCode.NOT_FOUND, put.code());
        assertEquals(0, data.mapper(TrackRatingMapper.class).countByUser("u1"),
                "不得为不可见曲目落评分行");

        ApiException missing = assertThrows(ApiException.class, () -> invoke("PUT",
                "/api/music/tracks/{id}/rating", Map.of("id", "no-such-track"), null,
                "{\"rating\":5}", "u1"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code());
    }

    @Test
    @DisplayName("用户级隔离：u1/u2 各自评分互不可见（一人一曲目一行）")
    void userLevelIsolation() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/rating", Map.of("id", trackId), null,
                "{\"rating\":2}", "u1");
        invoke("PUT", "/api/music/tracks/{id}/rating", Map.of("id", foreignTrackId), null,
                "{\"rating\":5}", "u2");
        TrackRatingMapper ratings = data.mapper(TrackRatingMapper.class);
        assertEquals(1, ratings.countByUser("u1"));
        assertEquals(1, ratings.countByUser("u2"));
        assertNull(ratings.findByUserAndTrack("u2", trackId), "u2 不得见 u1 的评分行");
        assertNull(ratings.findByUserAndTrack("u1", foreignTrackId));
        assertEquals(2, ratings.findByUserAndTrack("u1", trackId).getRating(), "u1 行不受 u2 影响");
    }

    @Test
    @DisplayName("唯一键 DB 实证：同 (user_id, track_id) 第二次插入被拒，首行不丢")
    void ratingUniqueKeyEnforced() {
        TrackRatingMapper ratings = data.mapper(TrackRatingMapper.class);
        TrackRating first = ratingRow("u1", trackId, 3);
        assertEquals(1, ratings.insert(first));
        TrackRating second = ratingRow("u1", trackId, 5);
        assertThrows(Exception.class, () -> ratings.insert(second));
        assertEquals(3, ratings.findByUserAndTrack("u1", trackId).getRating(), "首行不得丢失");
    }

    // ---------- 路由顺序 + guard ----------

    @Test
    @DisplayName("插件实际注册顺序：评分路由可达且不吞 DELETE /tracks/{id} 与歌词族；错误方法 405")
    void pluginOrderKeepsRoutesIntact() throws Exception {
        OrderedTestRouter ordered = new OrderedTestRouter();
        // 按 MusicPlugin.start 实际顺序：歌词 → 评分 → MusicEndpoints
        MusicLyricsEndpoints.register(ordered, ctx());
        MusicRatingEndpoints.register(ordered, ctx());
        MusicEndpoints.register(ordered, ctx());

        MusicTestExchange put = principal("u1", "PUT", "/api/music/tracks/" + trackId + "/rating",
                Map.of("id", trackId), "{\"rating\":4}");
        ordered.dispatch(put);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) put.response()).status());

        MusicTestExchange get = principal("u1", "GET", "/api/music/tracks/" + trackId + "/rating",
                Map.of("id", trackId), null);
        ordered.dispatch(get);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) get.response()).status());

        // 歌词路由族仍可达（PUT 歌词 200）
        MusicTestExchange lyrics = principal("u1", "PUT", "/api/music/tracks/" + trackId + "/lyrics",
                Map.of("id", trackId), "{\"content\":\"[00:01.00]词\"}");
        ordered.dispatch(lyrics);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) lyrics.response()).status());

        // DELETE /api/music/tracks/{id} 必须仍命中 deleteTrack（不被评分路由族吞掉）
        MusicTestExchange deleteTrack = principal("u1", "DELETE", "/api/music/tracks/" + trackId,
                Map.of("id", trackId), null);
        ordered.dispatch(deleteTrack);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) deleteTrack.response()).status(),
                "第292轮契约：删曲 200 {status/trackId/objectKey/purged}");
        assertNull(data.mapper(TrackMapper.class).findById(trackId), "删曲后 DB 查不到");

        // 路径命中但方法不符 → 405（宿主语义）
        MusicTestExchange wrongMethod = principal("u1", "POST", "/api/music/tracks/" + foreignTrackId + "/rating",
                Map.of("id", foreignTrackId), "{\"rating\":1}");
        ApiException failure = assertThrows(ApiException.class, () -> ordered.dispatch(wrongMethod));
        assertEquals(ErrorCode.METHOD_NOT_ALLOWED, failure.code());
    }

    @Test
    @DisplayName("评分两条路由均挂且仅挂一个路由级 guard 中间件（401 纪律）")
    void ratingRoutesCarryGuardMiddleware() {
        OrderedTestRouter ordered = new OrderedTestRouter();
        MusicRatingEndpoints.register(ordered, ctx());
        assertEquals(1, ordered.middlewareCount("GET /api/music/tracks/{id}/rating"));
        assertEquals(1, ordered.middlewareCount("PUT /api/music/tracks/{id}/rating"));
    }

    @Test
    @DisplayName("guard 401：评分路由无凭证 → UNAUTHORIZED（链不执行）")
    void guardRejectsMissingCredentials() {
        AuthServiceStub auth = new AuthServiceStub();
        Middleware guard = MusicGuard.guard(auth);
        MusicTestExchange exchange = new MusicTestExchange("GET", "/api/music/tracks/t1/rating",
                Map.of(), null, (String) null);
        AtomicBoolean proceeded = new AtomicBoolean(false);
        ApiException failure = assertThrows(ApiException.class,
                () -> guard.handle(exchange, ex -> proceeded.set(true)));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
        assertFalse(proceeded.get(), "无凭证不得放行到 handler");
    }

    // ---------- 工具 ----------

    private TrackRating ratingRow(String userId, String trackId, int rating) {
        TrackRating row = new TrackRating();
        row.setId(UUID.randomUUID().toString());
        row.setUserId(userId);
        row.setTrackId(trackId);
        row.setRating(rating);
        row.setCreatedAt(LocalDateTime.now());
        row.setUpdatedAt(LocalDateTime.now());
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
                                        Map<String, String> pathVars, String body) {
        MusicTestExchange exchange = new MusicTestExchange(method, path, pathVars, null, body);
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

    /** guard 401 单测用最小 AuthService 替身（MusicLyricsGuardTest 同口径）。 */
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

    /** 保序 first-match-wins 路由表（宿主 RouterImpl.invokeRoute 同语义；RoutePath 复用）。 */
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
