package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.TrackLyricMapper;
import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.model.TrackLyric;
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

import java.nio.charset.StandardCharsets;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * 路由顺序回归（对齐 MediaPlayerRouteOrderTest 模式）：歌词路由必须先于 MusicEndpoints 注册
 * （宿主 RouterImpl.invokeRoute first-match-wins），且不得吞掉既有 /api/music/tracks/{id} 路由族。
 * 本测试按 MusicPlugin.start 的实际顺序装配并分发验证；中间件只计数不执行（Principal 由 attr 预置）。
 */
class MusicLyricsRouteOrderTest {

    private MusicH2DataAccess data;
    private String trackId;

    @BeforeEach
    void setUp() {
        data = MusicH2DataAccess.start();
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.music.mapper.MusicMappers.all());
        new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects("music/周杰伦/范特西/01 - 爱情悬崖.mp3")).scan(null, "u1");
        trackId = data.mapper(TrackMapper.class).search("爱情悬崖", 10, 0).get(0).getId();
        // 种子歌词行（GET 断言用）
        TrackLyric lyric = new TrackLyric();
        lyric.setId("lyr-order");
        lyric.setTrackId(trackId);
        lyric.setFormat("lrc");
        lyric.setContent("[00:01.00]词");
        lyric.setSource("sidecar");
        lyric.setOffsetMs(0L);
        lyric.setCreatedAt(LocalDateTime.now());
        lyric.setUpdatedAt(LocalDateTime.now());
        data.mapper(TrackLyricMapper.class).insert(lyric);
    }

    private MusicEndpoints.Ctx ctx() {
        return new MusicEndpoints.Ctx(data, MusicConfig.empty(), new MusicStorage(MusicConfig.empty()),
                null, new MusicTestAuthService(), null, key -> {
                });
    }

    private MusicTestExchange principal(String userId, String method, String path,
                                       Map<String, String> pathVars, String query, byte[] body) {
        MusicTestExchange exchange = new MusicTestExchange(method, path, pathVars, query, body);
        exchange.attr(MusicGuard.PRINCIPAL_ATTR, new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        return exchange;
    }

    @Test
    @DisplayName("插件实际顺序：歌词路由可达；{id} 路由族不被吞；静态段错误方法 → 405")
    void pluginOrderKeepsAllRoutesIntact() throws Exception {
        OrderedTestRouter router = new OrderedTestRouter();
        // 按 MusicPlugin.start 顺序：先歌词后 MusicEndpoints
        MusicLyricsEndpoints.register(router, ctx());
        MusicEndpoints.register(router, ctx());

        MusicTestExchange get = principal("u1", "GET", "/api/music/tracks/" + trackId + "/lyrics",
                Map.of("id", trackId), null, null);
        router.dispatch(get);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) get.response()).status());

        MusicTestExchange upload = principal("u1", "POST", "/api/music/tracks/" + trackId + "/lyrics/upload",
                Map.of("id", trackId), null, "[00:01.00]上传".getBytes(StandardCharsets.UTF_8));
        router.dispatch(upload);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) upload.response()).status());

        // DELETE /api/music/tracks/{id} 必须仍命中 deleteTrack（不被歌词路由族吞掉）；删曲级联清歌词
        MusicTestExchange deleteTrack = principal("u1", "DELETE", "/api/music/tracks/" + trackId,
                Map.of("id", trackId), null, null);
        router.dispatch(deleteTrack);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) deleteTrack.response()).status(),
                "第292轮契约：删曲 200 {status/trackId/objectKey/purged}");
        assertNull(data.mapper(TrackLyricMapper.class).findByTrackId(trackId), "删曲后歌词级联清理");

        // 静态段路径 + 错误方法 → 405（宿主语义：路径命中但方法不符）
        MusicTestExchange wrongMethod = principal("u1", "GET", "/api/music/tracks/" + trackId + "/lyrics/upload",
                Map.of("id", trackId), null, null);
        ApiException failure = assertThrows(ApiException.class, () -> router.dispatch(wrongMethod));
        assertEquals(ErrorCode.METHOD_NOT_ALLOWED, failure.code());
    }

    @Test
    @DisplayName("歌词五条路由（含 1:N 清单 list）均挂且仅挂一个路由级 guard 中间件（401 纪律）")
    void lyricsRoutesCarryGuardMiddleware() {
        OrderedTestRouter router = new OrderedTestRouter();
        MusicLyricsEndpoints.register(router, ctx());
        List<String> expected = List.of(
                "GET /api/music/tracks/{id}/lyrics",
                "GET /api/music/tracks/{id}/lyrics/list",
                "PUT /api/music/tracks/{id}/lyrics",
                "DELETE /api/music/tracks/{id}/lyrics",
                "POST /api/music/tracks/{id}/lyrics/upload");
        for (String key : expected) {
            assertEquals(1, router.middlewareCount(key), "路由级 guard 缺失: " + key);
        }
    }

    /** 保序 first-match-wins 路由表（与宿主 RouterImpl.invokeRoute 同匹配语义；RoutePath 复用）。 */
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
