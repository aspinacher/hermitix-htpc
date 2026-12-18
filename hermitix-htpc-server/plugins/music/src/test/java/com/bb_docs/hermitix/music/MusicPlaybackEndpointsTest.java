package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.MusicPlayHistoryMapper;
import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.model.MusicPlayHistory;
import com.bb_docs.hermitix.music.model.Track;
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

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.atomic.AtomicBoolean;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * COM-11 续播卡 music 域数据面端点测试（真实 H2 迁移 + 端点 handler；MusicRatingEndpointsTest 同模式）。
 *
 * <p>覆盖：POST record 写入/upsert 幂等（同用户同曲目一行，重复上报只更新）；snake_case 键；400 边界
 * （缺 trackId/空白/空 body/坏 JSON/数组 body，均不落库）；非属主曲目 404 不落行（music 无 403）；
 * 用户级隔离（recent 只见自己的记录）；recent 时间序倒序 + 曲目信息联查；limit 闭集；
 * 删曲级联清播放历史（防孤儿）；路由顺序（先于 MusicEndpoints 注册不吞既有路由）+ guard 401。
 */
class MusicPlaybackEndpointsTest {

    private MusicH2DataAccess data;
    private MusicTestRouter router;
    private String trackId;
    private String quietTrackId;
    private String foreignTrackId;

    @BeforeEach
    void setUp() {
        data = MusicH2DataAccess.start();
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.music.mapper.MusicMappers.all());
        new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects("music/周杰伦/范特西/01 - 爱情悬崖.mp3",
                        "music/周杰伦/范特西/02 - 安静.mp3")).scan(null, "u1");
        new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects("music/孙燕姿/我要的幸福/01 - 开始懂了.mp3")).scan(null, "u2");
        trackId = data.mapper(TrackMapper.class).search("爱情悬崖", 10, 0).get(0).getId();
        quietTrackId = data.mapper(TrackMapper.class).search("安静", 10, 0).get(0).getId();
        foreignTrackId = data.mapper(TrackMapper.class).search("开始懂了", 10, 0).get(0).getId();
        router = new MusicTestRouter();
        MusicPlaybackEndpoints.register(router, ctx());
        MusicEndpoints.register(router, ctx());
    }

    private MusicEndpoints.Ctx ctx() {
        return new MusicEndpoints.Ctx(data, MusicConfig.empty(), new MusicStorage(MusicConfig.empty()),
                null, new MusicTestAuthService(), null, key -> {
                });
    }

    // ---------- 写入/upsert 幂等 ----------

    @Test
    @DisplayName("POST record 首次落行；重复上报 upsert 同一行（count 不增，更新路径实证 position 写入）")
    void recordWritesAndUpsertsSameRow() throws Exception {
        MusicTestExchange first = invoke("POST", "/api/music/playback/record", Map.of(), null,
                "{\"trackId\":\"" + trackId + "\"}", "u1");
        assertEquals(200, status(first));
        assertEquals("ok", body(first).get("status"));
        assertEquals(trackId, body(first).get("trackId"));

        MusicPlayHistoryMapper history = data.mapper(MusicPlayHistoryMapper.class);
        assertEquals(1, history.countByUser("u1"));
        MusicPlayHistory row = history.find("u1", trackId);
        assertNotNull(row);
        assertNotNull(row.getLastPlayedAt(), "last_played_at 必须落库（续播卡时间序键）");
        assertNull(row.getPositionSeconds(), "首次未上报位置=空");

        // 第二次上报：同一行更新（不产生第二行；position 由空变 42=更新路径实证）
        MusicTestExchange second = invoke("POST", "/api/music/playback/record", Map.of(), null,
                "{\"trackId\":\"" + trackId + "\",\"positionSeconds\":42}", "u1");
        assertEquals(200, status(second));
        assertEquals(1, history.countByUser("u1"), "upsert 不得产生第二行");
        MusicPlayHistory updated = history.find("u1", trackId);
        assertEquals(row.getId(), updated.getId(), "同一行（id 不变）");
        assertEquals(Long.valueOf(42L), updated.getPositionSeconds(), "更新路径写入 position");
        assertNotNull(updated.getLastPlayedAt());
    }

    @Test
    @DisplayName("snake_case 键亦收（track_id/position_seconds/duration_seconds，media 双键先例）")
    void recordAcceptsSnakeCaseKeys() throws Exception {
        MusicTestExchange e = invoke("POST", "/api/music/playback/record", Map.of(), null,
                "{\"track_id\":\"" + trackId + "\",\"position_seconds\":7,\"duration_seconds\":200}", "u1");
        assertEquals(200, status(e));
        MusicPlayHistory row = data.mapper(MusicPlayHistoryMapper.class).find("u1", trackId);
        assertNotNull(row);
        assertEquals(Long.valueOf(7L), row.getPositionSeconds());
        assertEquals(Long.valueOf(200L), row.getDurationSeconds());
    }

    // ---------- 400 边界 ----------

    @Test
    @DisplayName("record 边界 400：缺 trackId/空白/空 body/坏 JSON/数组 body；均不落库")
    void recordBoundaryRejects400() throws Exception {
        String[] badBodies = {
                "{\"stars\":1}", "{\"trackId\":\"  \"}", "", "not-json", "[1,2]", "42"
        };
        for (String bad : badBodies) {
            ApiException failure = assertThrows(ApiException.class,
                    () -> invoke("POST", "/api/music/playback/record", Map.of(), null, bad, "u1"),
                    "应拒绝: " + bad);
            assertEquals(ErrorCode.BAD_REQUEST, failure.code(), "应 400: " + bad);
        }
        assertEquals(0, data.mapper(MusicPlayHistoryMapper.class).countByUser("u1"), "拒绝不得落库");
    }

    // ---------- 404 可见性（music 无 403） ----------

    @Test
    @DisplayName("非属主曲目/不存在曲目 record 均 404 且不落行（不可见=不存在）")
    void foreignOrMissingTrackRejected404() throws Exception {
        ApiException foreign = assertThrows(ApiException.class,
                () -> invoke("POST", "/api/music/playback/record", Map.of(), null,
                        "{\"trackId\":\"" + foreignTrackId + "\"}", "u1"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "u2 曲目对 u1 不可见=404");
        ApiException missing = assertThrows(ApiException.class,
                () -> invoke("POST", "/api/music/playback/record", Map.of(), null,
                        "{\"trackId\":\"no-such-track\"}", "u1"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code(), "不存在曲目=404（不泄露存在性）");
        assertEquals(0, data.mapper(MusicPlayHistoryMapper.class).countByUser("u1"), "拒绝不得落库");
    }

    // ---------- 用户级隔离 ----------

    @Test
    @DisplayName("用户级隔离：u1/u2 各自播放记录互不可见；u2 不能替 u1 落行")
    void userLevelIsolation() throws Exception {
        invoke("POST", "/api/music/playback/record", Map.of(), null,
                "{\"trackId\":\"" + trackId + "\"}", "u1");
        assertThrows(ApiException.class, () -> invoke("POST", "/api/music/playback/record", Map.of(), null,
                "{\"trackId\":\"" + trackId + "\"}", "u2"), "u2 不得为不可见曲目落行");
        invoke("POST", "/api/music/playback/record", Map.of(), null,
                "{\"trackId\":\"" + foreignTrackId + "\"}", "u2");

        MusicPlayHistoryMapper history = data.mapper(MusicPlayHistoryMapper.class);
        assertEquals(1, history.countByUser("u1"));
        assertEquals(1, history.countByUser("u2"));
        assertNull(history.find("u2", trackId), "u2 不得见 u1 的播放行");

        List<Map<String, Object>> u1Recent = listBody(invoke("GET", "/api/music/playback/history",
                Map.of(), null, null, "u1"));
        assertEquals(1, u1Recent.size());
        assertEquals(trackId, u1Recent.get(0).get("trackId"), "u1 recent 只见自己的记录");
        List<Map<String, Object>> u2Recent = listBody(invoke("GET", "/api/music/playback/history",
                Map.of(), null, null, "u2"));
        assertEquals(1, u2Recent.size());
        assertEquals(foreignTrackId, u2Recent.get(0).get("trackId"));
    }

    // ---------- recent 时间序 + 曲目信息 ----------

    @Test
    @DisplayName("recent：lastPlayedAt 倒序 + 曲目信息联查（title/artistName/albumName；未上报 position=0）")
    void recentOrdersByLastPlayedDescWithTrackInfo() throws Exception {
        invoke("POST", "/api/music/playback/record", Map.of(), null,
                "{\"trackId\":\"" + quietTrackId + "\"}", "u1");
        Thread.sleep(40); // H2 TIMESTAMP 微秒精度内可区分先后
        invoke("POST", "/api/music/playback/record", Map.of(), null,
                "{\"trackId\":\"" + trackId + "\"}", "u1");

        List<Map<String, Object>> recent = listBody(invoke("GET", "/api/music/playback/history",
                Map.of(), null, null, "u1"));
        assertEquals(2, recent.size());
        assertEquals(trackId, recent.get(0).get("trackId"), "最近播放置顶（倒序）");
        assertEquals(quietTrackId, recent.get(1).get("trackId"));
        Map<String, Object> top = recent.get(0);
        assertEquals("爱情悬崖", top.get("title"));
        assertEquals("周杰伦", top.get("artistName"));
        assertEquals("范特西", top.get("albumName"));
        assertEquals(0L, top.get("positionSeconds"), "未上报位置=0（视图兜底）");
        assertTrue(top.containsKey("durationSeconds"), "曲目时长键必须在视图内（扫描未补全时=null）");
        assertNotNull(top.get("lastPlayedAt"));
    }

    @Test
    @DisplayName("recent limit 闭集：limit=1 截断；limit=0 钳到最小 1（music listTracks 惯例）；坏值回落默认 50；上限 500 不报错")
    void recentLimitClamped() throws Exception {
        invoke("POST", "/api/music/playback/record", Map.of(), null,
                "{\"trackId\":\"" + quietTrackId + "\"}", "u1");
        invoke("POST", "/api/music/playback/record", Map.of(), null,
                "{\"trackId\":\"" + trackId + "\"}", "u1");
        assertEquals(1, listBody(invoke("GET", "/api/music/playback/history", Map.of(), "limit=1", null, "u1")).size());
        assertEquals(1, listBody(invoke("GET", "/api/music/playback/history", Map.of(), "limit=0", null, "u1")).size(),
                "limit=0 钳到最小 1（端点 clamp(1,500)，music listTracks 惯例）");
        assertEquals(2, listBody(invoke("GET", "/api/music/playback/history", Map.of(), "limit=abc", null, "u1")).size(),
                "坏值回落默认 50");
        assertEquals(2, listBody(invoke("GET", "/api/music/playback/history", Map.of(), "limit=999", null, "u1")).size(),
                "上限 500 钳制不报错");
    }

    // ---------- 删曲级联（防孤儿） ----------

    @Test
    @DisplayName("删曲级联：DELETE /api/music/tracks/{id} 后播放历史行一并清理（防孤儿）")
    void deleteTrackCascadesPlayHistory() throws Exception {
        invoke("POST", "/api/music/playback/record", Map.of(), null,
                "{\"trackId\":\"" + trackId + "\"}", "u1");
        MusicTestExchange gone = invoke("DELETE", "/api/music/tracks/{id}", Map.of("id", trackId), null, null, "u1");
        assertEquals(200, status(gone), "第292轮契约：删曲 200 {status/trackId/objectKey/purged}");
        assertNull(data.mapper(MusicPlayHistoryMapper.class).find("u1", trackId), "播放历史须随曲目清理");
        assertEquals(0, listBody(invoke("GET", "/api/music/playback/history", Map.of(), null, null, "u1")).size());
    }

    // ---------- 路由顺序 + guard ----------

    @Test
    @DisplayName("插件实际注册顺序：playback 路由可达且不吞 MusicEndpoints 既有路由；错误方法 405")
    void pluginOrderKeepsRoutesIntact() throws Exception {
        OrderedTestRouter ordered = new OrderedTestRouter();
        // 按 MusicPlugin.start 实际顺序：playback → MusicEndpoints
        MusicPlaybackEndpoints.register(ordered, ctx());
        MusicEndpoints.register(ordered, ctx());

        MusicTestExchange record = principal("u1", "POST", "/api/music/playback/record",
                Map.of(), "{\"trackId\":\"" + trackId + "\"}");
        ordered.dispatch(record);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) record.response()).status());

        MusicTestExchange history = principal("u1", "GET", "/api/music/playback/history", Map.of(), null);
        ordered.dispatch(history);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) history.response()).status());

        // MusicEndpoints 既有路由不受影响：曲目列表可达
        MusicTestExchange tracks = principal("u1", "GET", "/api/music/tracks", Map.of(), null);
        ordered.dispatch(tracks);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) tracks.response()).status());

        // DELETE /api/music/tracks/{id} 必须仍命中 deleteTrack（不被 playback 路由族吞掉）
        MusicTestExchange deleteTrack = principal("u1", "DELETE", "/api/music/tracks/" + trackId,
                Map.of("id", trackId), null);
        ordered.dispatch(deleteTrack);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) deleteTrack.response()).status(),
                "第292轮契约：删曲 200 {status/trackId/objectKey/purged}");
        assertNull(data.mapper(TrackMapper.class).findById(trackId), "删曲后 DB 查不到");

        // 路径命中但方法不符 → 405（宿主语义）
        MusicTestExchange wrongMethod = principal("u1", "GET", "/api/music/playback/record", Map.of(), null);
        ApiException failure = assertThrows(ApiException.class, () -> ordered.dispatch(wrongMethod));
        assertEquals(ErrorCode.METHOD_NOT_ALLOWED, failure.code());
    }

    @Test
    @DisplayName("playback 两条路由均挂且仅挂一个路由级 guard 中间件（401 纪律）")
    void playbackRoutesCarryGuardMiddleware() {
        OrderedTestRouter ordered = new OrderedTestRouter();
        MusicPlaybackEndpoints.register(ordered, ctx());
        assertEquals(1, ordered.middlewareCount("POST /api/music/playback/record"));
        assertEquals(1, ordered.middlewareCount("GET /api/music/playback/history"));
    }

    @Test
    @DisplayName("guard 401：playback 路由无凭证 → UNAUTHORIZED（链不执行）")
    void guardRejectsMissingCredentials() {
        AuthServiceStub auth = new AuthServiceStub();
        Middleware guard = MusicGuard.guard(auth);
        MusicTestExchange exchange = new MusicTestExchange("GET", "/api/music/playback/history",
                Map.of(), null, (String) null);
        AtomicBoolean proceeded = new AtomicBoolean(false);
        ApiException failure = assertThrows(ApiException.class,
                () -> guard.handle(exchange, ex -> proceeded.set(true)));
        assertEquals(ErrorCode.UNAUTHORIZED, failure.code());
        assertFalse(proceeded.get(), "无凭证不得放行到 handler");
    }

    // ---------- 工具 ----------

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

    @SuppressWarnings("unchecked")
    private static List<Map<String, Object>> listBody(MusicTestExchange e) {
        return (List<Map<String, Object>>) ((MusicTestExchange.CapturedResponse) e.response()).body();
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

    /** 保序 first-match-wins 路由表（宿主 RouterImpl.invokeRoute 同语义；MusicRatingEndpointsTest 同款）。 */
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
                    .mapToInt(r -> r.middlewares().size())
                    .sum();
        }
    }
}