package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.StorageProfiles;
import com.bb_docs.hermitix.server.api.storage.StorageAccess;
import com.bb_docs.hermitix.server.api.storage.StorageProfileView;
import com.bb_docs.hermitix.vision.mapper.AlbumMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Album;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionGuard;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * 第292轮（album-hub-fe live 探针实证缺口）：PUT /api/vision/albums/{id} 存储绑定改绑/清除。
 * 原缺口：端点只收 name，storageProfileId 被忽略（200 但回读 null）——管理页内联改绑永不生效。
 * 修法后口径：PUT 全量替换——缺失/null=清除绑定（回落域默认）；非空 profileId 校验存在性（400）
 * + enabled（422）；LOCAL 类型配置不特判（校验只看存在+enabled，与 S3 一致）。
 *
 * <p>夹具：H2 真迁移 + 端点 handler（VisionAlbumOwnershipTest 同款）+ StorageProfiles SPI 桩
 * （vision 测试库无 storage_profile 表；LOCAL 形态=endpoint/bucket 为 null 的视图——
 * SPI 契约不含 type 字段，端点对 LOCAL 与 S3 行为一致即本测钉死点）。
 */
class VisionAlbumStorageUpdateTest {

    private VisionH2DataAccess data;
    private VisionTestRouter router;
    private final Map<String, StorageProfileView> profileViews = new LinkedHashMap<>();

    @BeforeEach
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        profileViews.put("s3-profile", new StorageProfileView("s3-profile", "S3 配置", "global",
                "http://rustfs:9000", "http://pub:19000", "us-east-1", "hermitix-media", true, true));
        // LOCAL 形态：endpoint/bucket 为 null（storage-plugin V4 后 LOCAL 配置的 SPI 视图即此形状）
        profileViews.put("local-profile", new StorageProfileView("local-profile", "LOCAL 配置", "global",
                null, null, null, null, true, true));
        profileViews.put("disabled-profile", new StorageProfileView("disabled-profile", "停用配置", "global",
                "http://x:9000", "http://x:9000", null, "b", true, false));
        router = new VisionTestRouter();
        VisionEndpoints.register(router, new VisionEndpoints.Ctx(
                data, VisionConfig.empty(), null, null, null, null,
                new VisionTestAuthService(), null, stubSpi()));
    }

    private StorageProfiles stubSpi() {
        return new StorageProfiles() {
            @Override
            public Optional<StorageProfileView> find(String id) {
                return Optional.ofNullable(profileViews.get(id));
            }

            @Override
            public Optional<StorageProfileView> resolve(String pluginId) {
                return Optional.empty();
            }

            @Override
            public StorageAccess access(String pluginId, String profileId) {
                throw new UnsupportedOperationException("storage-update test needs no access");
            }
        };
    }

    // ---------------------------------------------------------------- cases

    @Test
    @DisplayName("建相册→改绑 SEED profile→回读=选中值→清除→回读 null（live 探针缺口主路径）")
    void rebindAndClearRoundTrip() throws Exception {
        String albumId = createAlbum("u1", "相册A");

        // 改绑：SEED 临时 profile + prefix
        HttpExchange rebind = invoke("PUT", "/api/vision/albums/{id}",
                Map.of("id", albumId),
                "{\"name\":\"相册A\",\"storageProfileId\":\"s3-profile\",\"storagePrefix\":\"album/x\"}",
                "u1");
        VisionTestExchange.CapturedResponse rebindResponse = (VisionTestExchange.CapturedResponse) rebind.response();
        assertEquals(200, rebindResponse.status());
        Album bound = (Album) rebindResponse.body();
        assertEquals("s3-profile", bound.getStorageProfileId(), "PUT 响应回读=选中值（原缺口：恒 null）");
        assertEquals("album/x", bound.getStoragePrefix());
        // 持久化核验（mapper 直读，排除响应层假象）
        Album persisted = data.mapper(AlbumMapper.class).findById(albumId);
        assertEquals("s3-profile", persisted.getStorageProfileId());
        assertEquals("album/x", persisted.getStoragePrefix());

        // 清除：仅 name（缺失=清除绑定，回落域默认）
        HttpExchange clear = invoke("PUT", "/api/vision/albums/{id}",
                Map.of("id", albumId), "{\"name\":\"相册A\"}", "u1");
        assertEquals(200, ((VisionTestExchange.CapturedResponse) clear.response()).status());
        Album cleared = data.mapper(AlbumMapper.class).findById(albumId);
        assertNull(cleared.getStorageProfileId(), "清除后回读 null（回落域默认语义）");
        assertNull(cleared.getStoragePrefix());
    }

    @Test
    @DisplayName("显式 null 同义清除；LOCAL 形态 profile 可绑（不特判，与 S3 行为一致）")
    void explicitNullClearsAndLocalBindsWithoutSpecialCase() throws Exception {
        String albumId = createAlbum("u1", "相册B");

        // 先绑 LOCAL 形态 profile（endpoint/bucket null 的视图）
        HttpExchange bindLocal = invoke("PUT", "/api/vision/albums/{id}",
                Map.of("id", albumId),
                "{\"name\":\"相册B\",\"storageProfileId\":\"local-profile\"}", "u1");
        assertEquals(200, ((VisionTestExchange.CapturedResponse) bindLocal.response()).status());
        assertEquals("local-profile", data.mapper(AlbumMapper.class).findById(albumId).getStorageProfileId());

        // 显式 null = 清除
        invoke("PUT", "/api/vision/albums/{id}", Map.of("id", albumId),
                "{\"name\":\"相册B\",\"storageProfileId\":null,\"storagePrefix\":null}", "u1");
        Album cleared = data.mapper(AlbumMapper.class).findById(albumId);
        assertNull(cleared.getStorageProfileId());
        assertNull(cleared.getStoragePrefix());
    }

    @Test
    @DisplayName("校验：profile 不存在 400；已停用 422；prefix 穿越 422；相册不存在 404；非属主 403")
    void validationAndOwnershipSemantics() throws Exception {
        String albumId = createAlbum("u1", "相册C");

        ApiException unknown = assertThrows(ApiException.class, () -> invoke("PUT", "/api/vision/albums/{id}",
                Map.of("id", albumId), "{\"name\":\"相册C\",\"storageProfileId\":\"no-such\"}", "u1"));
        assertEquals(ErrorCode.BAD_REQUEST, unknown.code());
        assertEquals(400, unknown.httpStatus());

        ApiException disabled = assertThrows(ApiException.class, () -> invoke("PUT", "/api/vision/albums/{id}",
                Map.of("id", albumId), "{\"name\":\"相册C\",\"storageProfileId\":\"disabled-profile\"}", "u1"));
        assertEquals(ErrorCode.VALIDATION, disabled.code());

        ApiException traversal = assertThrows(ApiException.class, () -> invoke("PUT", "/api/vision/albums/{id}",
                Map.of("id", albumId),
                "{\"name\":\"相册C\",\"storageProfileId\":\"s3-profile\",\"storagePrefix\":\"../evil\"}", "u1"));
        assertEquals(ErrorCode.VALIDATION, traversal.code());

        // 校验失败不得半途写库（绑定仍为 null）
        assertNull(data.mapper(AlbumMapper.class).findById(albumId).getStorageProfileId());

        ApiException missingAlbum = assertThrows(ApiException.class, () -> invoke("PUT", "/api/vision/albums/{id}",
                Map.of("id", "no-such-album"), "{\"name\":\"x\"}", "u1"));
        assertEquals(ErrorCode.NOT_FOUND, missingAlbum.code());

        ApiException nonOwner = assertThrows(ApiException.class, () -> invoke("PUT", "/api/vision/albums/{id}",
                Map.of("id", albumId),
                "{\"name\":\"相册C\",\"storageProfileId\":\"s3-profile\"}", "u2"));
        assertEquals(ErrorCode.FORBIDDEN, nonOwner.code());
    }

    // ---------------------------------------------------------------- helpers

    private String createAlbum(String userId, String name) throws Exception {
        HttpExchange exchange = invoke("POST", "/api/vision/albums", Map.of(),
                "{\"name\":\"" + name + "\"}", userId);
        VisionTestExchange.CapturedResponse response = (VisionTestExchange.CapturedResponse) exchange.response();
        assertEquals(200, response.status());
        Album created = (Album) response.body();
        assertNotNull(created.getId());
        return created.getId();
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
}