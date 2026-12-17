package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.model.Track;
import com.bb_docs.hermitix.music.service.MusicConfig;
import com.bb_docs.hermitix.music.service.MusicEnrichService;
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

import java.sql.Connection;
import java.sql.PreparedStatement;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * MUS-02 刮削完整率端点测试（真实 H2 迁移 + 端点 handler；内存 ByteReader 驱动 enrich，不连 S3）。
 *
 * <p>覆盖：stats 字段填充精度（title/album/artist/trackNo/format/fileSize/duration/core/headline）；
 * 用户级隔离（SEC-02 可见集）；空库全零；enrich 写入/不支持格式计数/读取失败计数/不覆盖既有值/limit 校验；
 * 路由顺序（metadata 静态段不吞既有路由族）+ 405 语义。
 *
 * <p>第279轮·BE-02：enrich 时长解析改走 ffprobe 路线——fixture 为真实 ffmpeg 样本（src/test/resources/audio），
 * 涉及时长写入的 enrich 用例在 ffprobe 缺失时跳过（FfprobeSupport.assumeAvailable）。
 */
class MusicMetadataEndpointsTest {

    private MusicH2DataAccess data;
    private MusicTestRouter router;
    private final Map<String, byte[]> objectBytes = new HashMap<>();

    private static final String WAV_KEY = "music/周杰伦/范特西/01 - 爱情悬崖.wav";
    private static final String MP3_KEY = "music/周杰伦/范特西/02 - 半岛铁盒.mp3";
    private static final String WMA_KEY = "music/周杰伦/范特西/03 - 黑色幽默.wma";
    private static final String U2_KEY = "music/孙燕姿/我要的幸福/01 - 开始懂了.mp3";

    @BeforeEach
    void setUp() {
        data = MusicH2DataAccess.start();
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.music.mapper.MusicMappers.all());
        new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects(WAV_KEY, MP3_KEY, WMA_KEY)).scan(null, "u1");
        new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects(U2_KEY)).scan(null, "u2");
        // enrich 字节源（第279轮·BE-02：真实 ffmpeg 样本，ffprobe 路线解析）：wav/mp3=2s 真实样本；wma=垃圾（不支持）
        objectBytes.put(WAV_KEY, AudioFixtures.load("real-2s.wav"));
        objectBytes.put(MP3_KEY, AudioFixtures.load("real-2s.mp3"));
        objectBytes.put(WMA_KEY, new byte[]{1, 2, 3, 4});
        objectBytes.put(U2_KEY, AudioFixtures.load("real-2s.mp3"));
        router = new MusicTestRouter();
        MusicMetadataEndpoints.register(router, ctx(), enrichService(key -> {
            byte[] bytes = objectBytes.get(key);
            if (bytes == null) {
                throw new IllegalStateException("对象不存在: " + key);
            }
            return bytes;
        }));
    }

    private MusicEnrichService enrichService(MusicEnrichService.ByteReader reader) {
        return new MusicEnrichService(data, reader);
    }

    private MusicEndpoints.Ctx ctx() {
        return new MusicEndpoints.Ctx(data, MusicConfig.empty(), new MusicStorage(MusicConfig.empty()),
                null, new MusicTestAuthService(), null);
    }

    // ---------- stats ----------

    @Test
    @DisplayName("stats：扫描链确定性字段全齐（headline=1.0）；duration=0（T-MUS-08 增强项单列）")
    @SuppressWarnings("unchecked")
    void statsFieldAccuracy() throws Exception {
        Map<String, Object> body = stats("u1");
        Map<String, Object> tracks = (Map<String, Object>) body.get("tracks");
        assertEquals(3L, tracks.get("total"));
        assertEquals(3L, tracks.get("coreFilled"));
        assertEquals(Double.valueOf(1.0), tracks.get("headlineRate"));
        Map<String, Object> fields = (Map<String, Object>) tracks.get("fields");
        assertEquals(3L, field(fields, "title").get("filled"));
        assertEquals(3L, field(fields, "album").get("filled"));
        assertEquals(3L, field(fields, "artist").get("filled"));
        assertEquals(3L, field(fields, "trackNo").get("filled"));
        assertEquals(3L, field(fields, "format").get("filled"));
        assertEquals(3L, field(fields, "fileSize").get("filled"));
        assertEquals(0L, field(fields, "duration").get("filled"), "扫描不写 duration（T-MUS-08）");
        assertEquals(Double.valueOf(0.0), field(fields, "duration").get("rate"));
        Map<String, Object> artists = (Map<String, Object>) body.get("artists");
        assertEquals(1L, artists.get("total"));
        assertEquals(Double.valueOf(1.0), artists.get("rate"));
        Map<String, Object> albums = (Map<String, Object>) body.get("albums");
        assertEquals(1L, albums.get("total"));
        assertEquals(1L, albums.get("artistLinked"));
        assertEquals(Double.valueOf(1.0), albums.get("rate"));
    }

    @Test
    @DisplayName("stats 用户级隔离：u2 只见自己的集；未扫描用户全零 200")
    @SuppressWarnings("unchecked")
    void statsScopedPerUser() throws Exception {
        Map<String, Object> u2 = stats("u2");
        assertEquals(1L, ((Map<String, Object>) u2.get("tracks")).get("total"));
        assertEquals(1L, ((Map<String, Object>) u2.get("artists")).get("total"));
        Map<String, Object> u3 = stats("u3");
        Map<String, Object> emptyTracks = (Map<String, Object>) u3.get("tracks");
        assertEquals(0L, emptyTracks.get("total"));
        assertEquals(Double.valueOf(0.0), emptyTracks.get("headlineRate"), "空库 rate=0 不抛错");
        assertEquals(0L, ((Map<String, Object>) u3.get("artists")).get("total"));
        assertEquals(0L, ((Map<String, Object>) u3.get("albums")).get("total"));
    }

    // ---------- enrich ----------

    @Test
    @DisplayName("enrich：wav/mp3 写入时长（2s）；wma 不支持计数；stats duration 进度随之上升")
    @SuppressWarnings("unchecked")
    void enrichFillsDurationsAndCountsUnsupported() throws Exception {
        FfprobeSupport.assumeAvailable();
        Map<String, Object> body = enrich("u1", null);
        assertEquals(3, body.get("scanned"));
        assertEquals(2, body.get("updated"));
        assertEquals(1, body.get("unsupported"), "wma 无解析器：不猜值");
        assertEquals(0, body.get("failed"));
        assertEquals(2, durationOf(WAV_KEY));
        assertEquals(2, durationOf(MP3_KEY));
        assertNull(durationRaw(WMA_KEY), "不支持格式不得落值");
        Map<String, Object> stats = stats("u1");
        Map<String, Object> fields = (Map<String, Object>) ((Map<String, Object>) stats.get("tracks")).get("fields");
        assertEquals(2L, field(fields, "duration").get("filled"));
        assertEquals(Double.valueOf(1.0), ((Map<String, Object>) stats.get("tracks")).get("headlineRate"),
                "duration 不计入核心完整率");
    }

    @Test
    @DisplayName("enrich 不覆盖既有值：已有 duration 的曲目退出待补集（IS NULL 守卫）")
    void enrichNeverOverwrites() throws Exception {
        String trackId = trackIdOf(WAV_KEY);
        rawSetDuration(trackId, 99);
        Map<String, Object> body = enrich("u1", null);
        assertEquals(2, body.get("scanned"), "已有值曲目不进待补集");
        assertEquals(99, durationOf(WAV_KEY), "既有值不得被覆盖");
    }

    @Test
    @DisplayName("enrich 读取失败计数不阻断批量")
    void enrichReadFailureCountedNotFatal() throws Exception {
        FfprobeSupport.assumeAvailable();
        MusicTestRouter failRouter = new MusicTestRouter();
        MusicMetadataEndpoints.register(failRouter, ctx(), enrichService(key -> {
            if (MP3_KEY.equals(key)) {
                throw new IllegalStateException("存储读取失败");
            }
            byte[] bytes = objectBytes.get(key);
            return bytes == null ? new byte[0] : bytes;
        }));
        MusicTestExchange e = invoke(failRouter, "POST", "/api/music/metadata/enrich", Map.of(), null, "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) e.response()).status());
        @SuppressWarnings("unchecked")
        Map<String, Object> body = (Map<String, Object>) ((MusicTestExchange.CapturedResponse) e.response()).body();
        assertEquals(3, body.get("scanned"));
        assertEquals(1, body.get("failed"), "读取失败单曲计数");
        assertEquals(1, body.get("updated"), "其余曲目照常补全");
        assertEquals(1, body.get("unsupported"));
        List<Map<String, Object>> failures = (List<Map<String, Object>>) body.get("failures");
        assertTrue(failures.stream().anyMatch(f -> String.valueOf(f.get("reason")).contains("对象读取失败")),
                "失败明细须含读取失败原因");
    }

    @Test
    @DisplayName("enrich 可见集隔离：u2 补全不触碰 u1 曲目")
    void enrichScopedToRequester() throws Exception {
        FfprobeSupport.assumeAvailable();
        Map<String, Object> body = enrich("u2", null);
        assertEquals(1, body.get("scanned"));
        assertEquals(1, body.get("updated"));
        assertEquals(2, durationOf(U2_KEY));
        assertNull(durationRaw(WAV_KEY), "u1 曲目不得被 u2 的补全触碰");
        assertNull(durationRaw(MP3_KEY));
    }

    @Test
    @DisplayName("enrich limit：缺省 20；0/101/非整数/坏 JSON → 400；越界不静默改参")
    void enrichLimitValidation() throws Exception {
        // 先验 limit=2 截断（全库 3 首缺失 → 只取前两首）
        Map<String, Object> limited = enrich("u1", "{\"limit\":2}");
        assertEquals(2, limited.get("scanned"), "limit=2 只取前两首");
        assertEquals(2, limited.get("limit"));
        for (String bad : new String[]{"{\"limit\":0}", "{\"limit\":101}", "{\"limit\":\"abc\"}",
                "{\"limit\":true}", "not-json"}) {
            ApiException failure = assertThrows(ApiException.class, () -> enrich("u1", bad),
                    "应拒绝: " + bad);
            assertEquals(ErrorCode.BAD_REQUEST, failure.code(), "应 400: " + bad);
        }
        // 再验空 body 缺省 limit=20：已写入时长的曲目退出待补集（wma 不支持恒缺失）。
        // 取回顺序按 created_at,id 非确定 → 断言不变式：第二次 scanned = 3 - 第一次 updated
        Map<String, Object> defaulted = enrich("u1", null);
        assertEquals(20, defaulted.get("limit"), "缺省 limit=20");
        assertEquals(3 - (Integer) limited.get("updated"), defaulted.get("scanned"),
                "已有时长的曲目退出待补集");
    }

    // ---------- 路由顺序 ----------

    @Test
    @DisplayName("插件实际注册顺序：metadata 路由可达；错误方法 405；既有路由族不被吞")
    void metadataRouteOrderIntact() throws Exception {
        OrderedTestRouter ordered = new OrderedTestRouter();
        MusicLyricsEndpoints.register(ordered, ctx());
        MusicRatingEndpoints.register(ordered, ctx());
        MusicMetadataEndpoints.register(ordered, ctx(), enrichService(objectBytes::get));
        MusicEndpoints.register(ordered, ctx());

        MusicTestExchange statsGet = principal("u1", "GET", "/api/music/metadata/stats", null);
        ordered.dispatch(statsGet);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) statsGet.response()).status());

        MusicTestExchange enrichPost = principal("u1", "POST", "/api/music/metadata/enrich", null);
        ordered.dispatch(enrichPost);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) enrichPost.response()).status());

        MusicTestExchange statsList = principal("u1", "GET", "/api/music/tracks", null);
        ordered.dispatch(statsList);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) statsList.response()).status());

        MusicTestExchange wrongMethod = principal("u1", "POST", "/api/music/metadata/stats", null);
        ApiException failure = assertThrows(ApiException.class, () -> ordered.dispatch(wrongMethod));
        assertEquals(ErrorCode.METHOD_NOT_ALLOWED, failure.code());
    }

    // ---------- 工具 ----------

    @SuppressWarnings("unchecked")
    private Map<String, Object> stats(String userId) throws Exception {
        MusicTestExchange e = invoke(router, "GET", "/api/music/metadata/stats", Map.of(), null, userId);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) e.response()).status());
        return (Map<String, Object>) ((MusicTestExchange.CapturedResponse) e.response()).body();
    }

    @SuppressWarnings("unchecked")
    private Map<String, Object> enrich(String userId, String body) throws Exception {
        MusicTestExchange e = invoke(router, "POST", "/api/music/metadata/enrich", Map.of(), body, userId);
        assertEquals(200, ((MusicTestExchange.CapturedResponse) e.response()).status());
        return (Map<String, Object>) ((MusicTestExchange.CapturedResponse) e.response()).body();
    }

    private MusicTestExchange invoke(MusicTestRouter target, String method, String path,
                                     Map<String, String> pathVars, String body, String userId) throws Exception {
        MusicTestRouter.Route route = target.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        MusicTestExchange exchange = new MusicTestExchange(method, path, pathVars, null, body);
        exchange.attr(MusicGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private MusicTestExchange principal(String userId, String method, String path, String body) {
        MusicTestExchange exchange = new MusicTestExchange(method, path, Map.of(), null, body);
        exchange.attr(MusicGuard.PRINCIPAL_ATTR, new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        return exchange;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> field(Map<String, Object> fields, String name) {
        return (Map<String, Object>) fields.get(name);
    }

    private String trackIdOf(String objectKey) {
        return data.mapper(TrackMapper.class).search("", 100, 0).stream()
                .filter(t -> objectKey.equals(t.getObjectKey()))
                .map(Track::getId).findFirst().orElseThrow();
    }

    private Integer durationOf(String objectKey) {
        Integer raw = durationRaw(objectKey);
        assertNotNull(raw, "时长应已写入: " + objectKey);
        return raw;
    }

    private Integer durationRaw(String objectKey) {
        Track found = data.mapper(TrackMapper.class).search("", 100, 0).stream()
                .filter(t -> objectKey.equals(t.getObjectKey()))
                .findFirst().orElseThrow();
        return found.getDurationSeconds();
    }

    private void rawSetDuration(String trackId, int seconds) throws Exception {
        try (Connection conn = data.dataSource().getConnection();
             PreparedStatement ps = conn.prepareStatement(
                     "UPDATE music_track SET duration_seconds = ? WHERE id = ?")) {
            ps.setInt(1, seconds);
            ps.setString(2, trackId);
            ps.executeUpdate();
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
    }
}
