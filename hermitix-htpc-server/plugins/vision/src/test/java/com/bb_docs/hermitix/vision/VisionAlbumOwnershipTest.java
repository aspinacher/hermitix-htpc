package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.vision.mapper.AlbumMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Album;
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
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

/** SEC-01：私有相册读写的属主边界（真实 H2 + 端点 handler）。 */
class VisionAlbumOwnershipTest {

    private VisionH2DataAccess data;
    private VisionTestRouter router;
    private String photoId;

    @BeforeEach
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        VisionScanService scan = new VisionScanService(
                VisionConfig.empty(), data,
                (prefix, limit) -> VisionScanServiceTest.objects("photos/2026/05/IMG_0001.jpg"),
                key -> new ByteArrayInputStream(new byte[0]));
        scan.scan(null, "u1");
        photoId = data.mapper(PhotoMapper.class).timeline(gid(), null, 10, 0).get(0).getId();
        router = new VisionTestRouter();
        VisionEndpoints.register(router, new VisionEndpoints.Ctx(
                data, VisionConfig.empty(), null, null, null, null, new VisionTestAuthService(), null, null));
    }

    @Test
    @DisplayName("SEC-01：非属主读相册照片 403；属主仍可读")
    void albumPhotosRejectNonOwner() throws Exception {
        String albumId = insertAlbum("u1", "私人相册");
        data.mapper(AlbumMapper.class).insertPhoto(UUID.randomUUID().toString(), albumId, photoId);

        ApiException failure = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/vision/albums/{id}/photos", Map.of("id", albumId), null, "u2"));
        assertEquals(ErrorCode.FORBIDDEN, failure.code());
        assertEquals(403, failure.httpStatus());

        HttpExchange owner = invoke("GET", "/api/vision/albums/{id}/photos",
                Map.of("id", albumId), null, "u1");
        VisionTestExchange.CapturedResponse response = (VisionTestExchange.CapturedResponse) owner.response();
        assertEquals(200, response.status());
        assertEquals(1, ((List<?>) response.body()).size());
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
        VisionTestRouter.Route route = router.route(method, path);
        assertNotNull(route, "路由必须注册: " + method + " " + path);
        VisionTestExchange exchange = new VisionTestExchange(method, path, pathVars, body);
        exchange.attr(VisionGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private String gid() {
        return data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class).findDefault("u1").getId();
    }
}
