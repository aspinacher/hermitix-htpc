package com.bb_docs.hermitix.media;

import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 路由顺序回归：功能点路由（含 GET /api/media/favorites）必须先于 MediaEndpoints 注册，
 * 否则静态段 favorites 会被 /api/media/{id} 吞掉（宿主 first-match-wins）。
 * 本测试按 MediaPlugin.start 的实际顺序装配并分发验证。
 */
class MediaPlayerRouteOrderTest {

    private MediaPlayerTestFixture fx;

    @BeforeEach
    void setUp() {
        fx = MediaPlayerTestFixture.start();
    }

    @AfterEach
    void tearDown() {
        if (fx != null) {
            fx.close();
        }
    }

    @Test
    @DisplayName("features 先注册：favorites 命中收藏端点而非 {id} 端点；{id} 路由不受影响")
    void favoritesWinsOverItemIdWhenFeaturesRegisteredFirst() throws Exception {
        // 按 MediaPlugin.start 顺序：先 features 后 MediaEndpoints
        MediaTestRouter router = new MediaTestRouter();
        MediaPlayerFeatures.register(router, fx.ctx);
        MediaEndpoints.register(router, fx.ctx);
        fx.seedItem("real-item", "u1", null);

        MediaTestExchange favorites = fx.exchange("GET", "/api/media/favorites", null, null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        router.dispatch(favorites);
        assertEquals(200, favorites.captured().status(), "favorites 必须命中收藏端点（200 数组）");
        assertTrue(fx.json(favorites).isArray());

        MediaTestExchange item = fx.exchange("GET", "/api/media/real-item", Map.of("id", "real-item"), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        router.dispatch(item);
        assertEquals(200, item.captured().status());
        assertEquals("real-item", fx.json(item).get("id").asText());

        MediaTestExchange missing = fx.exchange("GET", "/api/media/no-such", Map.of("id", "no-such"), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        router.dispatch(missing);
        assertEquals(404, missing.captured().status());
    }

    @Test
    @DisplayName("音轨 selection 静态段先于 {trackId} 注册（PUT 不被变量段吞掉）")
    void selectionWinsOverTrackId() throws Exception {
        MediaTestRouter router = new MediaTestRouter();
        MediaPlayerFeatures.register(router, fx.ctx);
        fx.seedItem("item-1", "u1", null);

        MediaTestExchange ex = fx.exchange("PUT", "/api/media/item-1/audio-tracks/selection",
                Map.of("id", "item-1"), null, "{\"track_id\":null}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        router.dispatch(ex);
        assertEquals(200, ex.captured().status(), "selection 静态路由必须可达");
        assertTrue(fx.json(ex).has("selected"));
    }
}