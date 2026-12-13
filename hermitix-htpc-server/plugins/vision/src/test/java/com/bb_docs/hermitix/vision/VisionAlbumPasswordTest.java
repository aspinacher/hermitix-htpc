package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Passwords;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.vision.mapper.AlbumMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Album;
import com.bb_docs.hermitix.vision.service.AlbumUnlockRegistry;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionGuard;
import com.bb_docs.hermitix.vision.service.VisionScanService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.io.ByteArrayInputStream;
import java.time.LocalDateTime;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第238轮·§3 空间密码（相册首发）正反例：设密后读相册 423 → 解锁发令牌 → 带令牌直读
 * → 哈希绝不入响应 → 改密吊销旧令牌 → 取消密码后直读；弱口令/非属主/状态查询边界。
 */
class VisionAlbumPasswordTest {

    private VisionH2DataAccess data;
    private VisionTestRouter router;
    private String photoId;

    @BeforeEach
    void setUp() {
        AlbumUnlockRegistry.clear();
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        VisionScanService scan = new VisionScanService(
                VisionConfig.empty(), data,
                (prefix, limit) -> VisionScanServiceTest.objects("photos/2026/05/IMG_0001.jpg"),
                key -> new ByteArrayInputStream(new byte[0]));
        scan.scan(null, "u1");
        photoId = data.mapper(com.bb_docs.hermitix.vision.mapper.PhotoMapper.class).timeline(gid(), null, 10, 0).get(0).getId();
        router = new VisionTestRouter();
        VisionEndpoints.register(router, new VisionEndpoints.Ctx(
                data, VisionConfig.empty(), null, null, null, null, new VisionTestAuthService(), null, null));
    }

    @Test
    @DisplayName("设密→读 423→解锁发令牌→带令牌 200→哈希不外泄→改密吊销→取消直读")
    void lockThenUnlockThenRead() throws Exception {
        String albumId = insertAlbum("u1", "带锁相册");
        data.mapper(AlbumMapper.class).insertPhoto(UUID.randomUUID().toString(), albumId, photoId);

        VisionTestExchange.CapturedResponse set = (VisionTestExchange.CapturedResponse) invoke(
                "PUT", "/api/vision/albums/{id}/password", Map.of("id", albumId),
                "{\"password\":\"secret-123\"}", "u1").response();
        assertEquals(200, set.status());
        assertTrue(Boolean.TRUE.equals(((Map<?, ?>) set.body()).get("hasPassword")));

        Album stored = data.mapper(AlbumMapper.class).findById(albumId);
        assertTrue(stored.isPasswordEnabled(), "password_enabled 必须置位");
        assertNotNull(stored.getPasswordHash());
        assertFalse(stored.getPasswordHash().contains("secret-123"), "禁存明文");
        assertTrue(Passwords.verify("secret-123", stored.getPasswordHash()));

        ApiException locked = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/vision/albums/{id}/photos", Map.of("id", albumId), null, "u1"));
        assertEquals(ErrorCode.LOCKED, locked.code());
        assertEquals(423, locked.httpStatus());

        ApiException wrong = assertThrows(ApiException.class, () -> invoke(
                "POST", "/api/vision/albums/{id}/unlock", Map.of("id", albumId),
                "{\"password\":\"nope\"}", "u1"));
        assertEquals(ErrorCode.LOCKED, wrong.code());

        VisionTestExchange.CapturedResponse ok = (VisionTestExchange.CapturedResponse) invoke(
                "POST", "/api/vision/albums/{id}/unlock", Map.of("id", albumId),
                "{\"password\":\"secret-123\"}", "u1").response();
        assertEquals(200, ok.status());
        String body = ok.body().toString();
        assertTrue(body.contains("token=") && body.contains("locked=false"), "解锁响应带令牌: " + body);
        String token = String.valueOf(((Map<?, ?>) ok.body()).get("token"));

        HttpExchange read = invokeWithHeader("GET", "/api/vision/albums/{id}/photos",
                Map.of("id", albumId), null, "u1", "X-Album-Unlock", token);
        VisionTestExchange.CapturedResponse readRes = (VisionTestExchange.CapturedResponse) read.response();
        assertEquals(200, readRes.status());
        assertEquals(1, ((List<?>) readRes.body()).size());
        assertFalse(readRes.body().toString().contains(stored.getPasswordHash().substring(0, 12)),
                "读响应绝不夹带散列片段");

        invoke("PUT", "/api/vision/albums/{id}/password", Map.of("id", albumId),
                "{\"password\":\"new-secret-456\"}", "u1");
        ApiException relocked = assertThrows(ApiException.class,
                () -> invokeWithHeader("GET", "/api/vision/albums/{id}/photos",
                        Map.of("id", albumId), null, "u1", "X-Album-Unlock", token));
        assertEquals(ErrorCode.LOCKED, relocked.code());

        invoke("DELETE", "/api/vision/albums/{id}/password", Map.of("id", albumId), null, "u1");
        HttpExchange afterClear = invoke("GET", "/api/vision/albums/{id}/photos",
                Map.of("id", albumId), null, "u1");
        assertEquals(200, ((VisionTestExchange.CapturedResponse) afterClear.response()).status());
        assertFalse(data.mapper(AlbumMapper.class).findById(albumId).isPasswordEnabled());
    }

    @Test
    @DisplayName("弱口令 422；非属主设密 404（不暴露存在性）；查询只回布尔")
    void weakPasswordAndNonOwnerAndState() throws Exception {
        String albumId = insertAlbum("u1", "边界相册");

        ApiException weak = assertThrows(ApiException.class, () -> invoke(
                "PUT", "/api/vision/albums/{id}/password", Map.of("id", albumId),
                "{\"password\":\"123\"}", "u1"));
        assertEquals(ErrorCode.VALIDATION, weak.code());
        assertEquals(422, weak.httpStatus());

        ApiException foreign = assertThrows(ApiException.class, () -> invoke(
                "PUT", "/api/vision/albums/{id}/password", Map.of("id", albumId),
                "{\"password\":\"secret-123\"}", "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "非属主按不存在处理（不可见=不存在）");

        VisionTestExchange.CapturedResponse state = (VisionTestExchange.CapturedResponse) invoke(
                "GET", "/api/vision/albums/{id}/password", Map.of("id", albumId), null, "u1").response();
        assertEquals(200, state.status());
        assertTrue(Boolean.FALSE.equals(((Map<?, ?>) state.body()).get("hasPassword")));
        assertFalse(state.body().toString().contains("passwordHash"), "状态接口绝不回哈希字段");
    }

    private String insertAlbum(String userId, String name) {
        Album album = new Album();
        album.setId(UUID.randomUUID().toString());
        album.setUserId(userId);
        album.setName(name);
        album.setCreatedAt(LocalDateTime.now());
        data.mapper(AlbumMapper.class).insert(album);
        return album.getId();
    }

    private HttpExchange invoke(String method, String path, Map<String, String> pathVars,
                                String body, String userId) throws Exception {
        return invokeWithHeader(method, path, pathVars, body, userId, null, null);
    }

    private HttpExchange invokeWithHeader(String method, String path, Map<String, String> pathVars,
                                          String body, String userId, String header, String value) throws Exception {
        VisionTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        VisionTestExchange exchange = header == null
                ? new VisionTestExchange(method, path, pathVars, body)
                : new VisionTestExchange(method, path, pathVars, body, Map.of(header, value));
        exchange.attr(VisionGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private String gid() {
        return data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class).findDefault("u1").getId();
    }
}