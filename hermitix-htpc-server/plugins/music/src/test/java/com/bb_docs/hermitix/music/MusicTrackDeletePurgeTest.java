package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.mapper.TrackMapper;
import com.bb_docs.hermitix.music.service.MusicConfig;
import com.bb_docs.hermitix.music.service.MusicGuard;
import com.bb_docs.hermitix.music.service.MusicScanService;
import com.bb_docs.hermitix.music.service.MusicStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.security.Principal;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;
import software.amazon.awssdk.services.s3.model.S3Object;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第292轮 seed-data 产品观察 a 修复守护：DELETE /api/music/tracks/{id} 必须随 DB 删除 purge 存储对象。
 *
 * <p>缺陷真值（seed-data 源码实证+实测复活）：deleteTrack 此前只删 DB 行，残留对象被复扫
 * 复活成重复曲目（首轮播种实测 38≠36）；media deleteMedia purge 分支=既有先例口径。
 *
 * <p>修复契约：对象键真值 = music_track.object_key（扫描/上传写入，NOT NULL 唯一键），
 * 非「prefix+trackId.扩展名」推导；DB 级联提交后 purge；对象不存在幂等容忍（404 容忍）；
 * purge 失败不阻断 DB 删除——告警日志 + 响应披露（purged=false + purgeError），禁静默。
 *
 * <p>复活回归断言（核心）：种对象 → 扫描入库 → 删曲（purge）→ **同一列举面复扫 → 不复活**
 * （added=0、DB 无行）。夹具：真实 H2 迁移 + 内存对象库替身（KeyLister/ObjectPurger 共用同一
 * Map——复扫看到真实残留面；MusicScanServiceTest 内存 KeyLister 同例，不连 S3）。
 */
class MusicTrackDeletePurgeTest {

    private static final String KEY_A = "music/周杰伦/范特西/01 - 爱情悬崖.mp3";
    private static final String KEY_B = "music/周杰伦/范特西/02 - 安静.mp3";

    /** 内存对象库替身：列举（KeyLister）与删除（ObjectPurger）共用同一 Map——purge 后复扫见真实残留面。 */
    static final class FakeStore {
        final Map<String, Long> objects = new LinkedHashMap<>();

        void put(String key) {
            objects.put(key, 1024L);
        }

        boolean contains(String key) {
            return objects.containsKey(key);
        }

        /** KeyLister 缝：按前缀列举（镜像 MusicStorage.listKeys——扫描入口只见库中残留对象）。 */
        List<S3Object> list(String prefix, int limit) {
            return objects.keySet().stream()
                    .filter(k -> prefix == null || prefix.isBlank() || k.startsWith(prefix))
                    .limit(limit)
                    .map(k -> S3Object.builder().key(k).size(1024L).build())
                    .toList();
        }
    }

    private MusicH2DataAccess data;
    private MusicTestRouter router;
    private FakeStore store;
    private MusicScanService scan;
    private String trackId;
    private String survivorId;

    @BeforeEach
    void setUp() {
        data = MusicH2DataAccess.start();
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.music.mapper.MusicMappers.all());
        store = new FakeStore();
        store.put(KEY_A);
        store.put(KEY_B);
        scan = new MusicScanService(MusicConfig.empty(), data, store::list);
        MusicScanService.Result first = scan.scan(null, "u1");
        assertEquals(2, first.added(), "首扫两首曲目入库");
        trackId = data.mapper(TrackMapper.class).search("爱情悬崖", 10, 0).get(0).getId();
        survivorId = data.mapper(TrackMapper.class).search("安静", 10, 0).get(0).getId();
        router = new MusicTestRouter();
        MusicEndpoints.register(router, ctx(key -> store.objects.remove(key)));
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private MusicEndpoints.Ctx ctx(MusicEndpoints.ObjectPurger purger) {
        return new MusicEndpoints.Ctx(data, MusicConfig.empty(), MusicStorage.degraded(MusicConfig.empty()),
                scan, new MusicTestAuthService(), null, purger);
    }

    @Test
    @DisplayName("复活回归：删曲 → 对象随删（store 零残留）→ 复扫不复活（added=0、DB 无行）；对照曲目不受误伤")
    void deleteTrackPurgesObjectAndRescanDoesNotRevive() throws Exception {
        MusicTestExchange ex = invoke("u1", trackId);
        MusicTestExchange.CapturedResponse resp = (MusicTestExchange.CapturedResponse) ex.response();
        assertEquals(200, resp.status(), "删曲响应 200（第292轮契约：status/trackId/objectKey/purged）");
        @SuppressWarnings("unchecked")
        Map<String, Object> body = (Map<String, Object>) resp.body();
        assertEquals("deleted", body.get("status"));
        assertEquals(Boolean.TRUE, body.get("purged"), "purge 成功披露");
        assertEquals(KEY_A, body.get("objectKey"), "对象键披露 = music_track.object_key 真值");
        assertFalse(store.contains(KEY_A), "对象已 purge（存储零残留）");
        assertNull(data.mapper(TrackMapper.class).findById(trackId), "曲目本体 DB 无行");

        // 复活回归核心：复扫与首扫同一列举面（内存对象库）。未 purge 时残留对象会在此复活成重复曲目。
        MusicScanService.Result rescan = scan.scan(null, "u1");
        assertEquals(0, rescan.added(), "复扫不得复活已删曲目（对象已 purge）");
        assertTrue(data.mapper(TrackMapper.class).search("爱情悬崖", 10, 0).isEmpty(), "复扫后 DB 仍无该曲目");

        // 对照曲目：对象仍在库中、DB 行仍在，复扫仅见它（不误伤）
        assertTrue(store.contains(KEY_B), "对照曲目对象不受误伤");
        assertEquals(1, rescan.objects(), "复扫仅列对照曲目对象");
        assertNotNull(data.mapper(TrackMapper.class).findById(survivorId), "对照曲目行不受误伤");
    }

    @Test
    @DisplayName("幂等容忍：对象已不在（404）→ 删除仍成功（purged=true），不抛异常")
    void deleteWithObjectAlreadyGoneIsIdempotent() throws Exception {
        store.objects.remove(KEY_A); // 模拟对象已不在（先前 purge 成功/人工清理）
        MusicTestExchange ex = invoke("u1", trackId);
        MusicTestExchange.CapturedResponse resp = (MusicTestExchange.CapturedResponse) ex.response();
        assertEquals(200, resp.status());
        @SuppressWarnings("unchecked")
        Map<String, Object> body = (Map<String, Object>) resp.body();
        assertEquals(Boolean.TRUE, body.get("purged"), "对象不存在=删除成功（404 幂等容忍）");
        assertNull(data.mapper(TrackMapper.class).findById(trackId), "DB 删除不受影响");
    }

    @Test
    @DisplayName("purge 失败不阻断 DB 删除 + 响应披露（purged=false + purgeError），禁静默")
    void purgeFailureDoesNotBlockDbDeleteAndIsDisclosed() throws Exception {
        MusicTestRouter failRouter = new MusicTestRouter();
        MusicEndpoints.register(failRouter, ctx(key -> {
            throw new IllegalStateException("对象存储不可用（模拟）");
        }));
        MusicTestRouter.Route route = failRouter.route("DELETE", "/api/music/tracks/{id}");
        assertNotNull(route, "路由必须注册: DELETE /api/music/tracks/{id}");
        MusicTestExchange ex = new MusicTestExchange("DELETE", "/api/music/tracks/" + trackId,
                Map.of("id", trackId), null, (String) null);
        ex.attr(MusicGuard.PRINCIPAL_ATTR,
                new Principal("u1", "u1", Set.of(), Set.of(), "test-device"));
        route.handler().handle(ex);
        MusicTestExchange.CapturedResponse resp = (MusicTestExchange.CapturedResponse) ex.response();
        assertEquals(200, resp.status(), "purge 失败不阻断删除响应（DB 已删）");
        @SuppressWarnings("unchecked")
        Map<String, Object> body = (Map<String, Object>) resp.body();
        assertEquals(Boolean.FALSE, body.get("purged"), "purge 失败披露");
        assertTrue(String.valueOf(body.get("purgeError")).contains("对象存储不可用"),
                "响应披露字段不得静默（告警日志同记）");
        assertNull(data.mapper(TrackMapper.class).findById(trackId), "DB 删除不被 purge 失败阻断");
    }

    @Test
    @DisplayName("非属主 404：不触发 purge（对象仍在库中）、DB 行无损")
    void nonOwnerDeleteDoesNotPurge() throws Exception {
        ApiException failure = assertThrows(ApiException.class, () -> invoke("u2", trackId));
        assertEquals(ErrorCode.NOT_FOUND, failure.code(), "非属主=不可见=404（既有语义不变）");
        assertTrue(store.contains(KEY_A), "非属主删除不得触碰对象");
        assertNotNull(data.mapper(TrackMapper.class).findById(trackId), "DB 行无损");
    }

    private MusicTestExchange invoke(String userId, String id) throws Exception {
        MusicTestRouter.Route route = router.route("DELETE", "/api/music/tracks/{id}");
        assertNotNull(route, "路由必须注册: DELETE /api/music/tracks/{id}");
        MusicTestExchange exchange = new MusicTestExchange("DELETE", "/api/music/tracks/" + id,
                Map.of("id", id), null, (String) null);
        exchange.attr(MusicGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }
}