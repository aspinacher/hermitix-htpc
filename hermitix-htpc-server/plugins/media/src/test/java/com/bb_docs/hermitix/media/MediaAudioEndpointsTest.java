package com.bb_docs.hermitix.media;

import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * MED-14 音轨端点：登记/清单/更新/删除 + 用户级选择（upsert/清除/悬挂清理）+ 权限/404/400 边界。
 */
class MediaAudioEndpointsTest {

    private MediaPlayerTestFixture fx;

    @BeforeEach
    void setUp() {
        fx = MediaPlayerTestFixture.start();
        fx.seedItem("item-1", "u1", 7200);
    }

    @AfterEach
    void tearDown() {
        if (fx != null) {
            fx.close();
        }
    }

    private MediaTestExchange addTrack(String bodyJson, String userId) {
        return fx.exchange("POST", "/api/media/item-1/audio-tracks", Map.of("id", "item-1"), null, bodyJson)
                .withPrincipal(MediaPlayerTestFixture.principal(userId));
    }

    private String addAndId(String bodyJson) throws Exception {
        MediaTestExchange ex = addTrack(bodyJson, "u1");
        fx.dispatch(ex);
        assertEquals(201, ex.captured().status(), "登记应 201: " + ex.captured().bodyText());
        return fx.json(ex).get("id").asText();
    }

    @Test
    @DisplayName("登记+清单：tracks 按 track_index 升序；selected 初始 null")
    void registrationAndList() throws Exception {
        addAndId("{\"track_index\":1,\"codec\":\"aac\",\"language\":\"en\",\"label\":\"英配\",\"channels\":2}");
        addAndId("{\"track_index\":0,\"codec\":\"eac3\",\"language\":\"zh\",\"label\":\"国配\",\"channels\":6,\"is_default\":true}");

        MediaTestExchange ex = fx.exchange("GET", "/api/media/item-1/audio-tracks", Map.of("id", "item-1"), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(ex);
        assertEquals(200, ex.captured().status());
        JsonNode body = fx.json(ex);
        assertEquals("item-1", body.get("item_id").asText());
        JsonNode tracks = body.get("tracks");
        assertEquals(2, tracks.size());
        assertEquals(0, tracks.get(0).get("trackIndex").asInt(), "trackIndex 升序（实体 camelCase 口径）");
        assertEquals("国配", tracks.get(0).get("label").asText());
        assertTrue(tracks.get(0).get("isDefault").asBoolean());
        assertTrue(body.get("selected").isNull());
    }

    @Test
    @DisplayName("登记校验：负 track_index/channels → 400；非归属 → 403；条目缺失 → 404")
    void registrationValidation() throws Exception {
        MediaTestExchange negative = addTrack("{\"track_index\":-1}", "u1");
        fx.dispatch(negative);
        assertEquals(400, negative.captured().status());

        MediaTestExchange badChannels = addTrack("{\"channels\":\"abc\"}", "u1");
        fx.dispatch(badChannels);
        assertEquals(400, badChannels.captured().status());

        MediaTestExchange stranger = addTrack("{\"track_index\":0}", "u2");
        fx.dispatch(stranger);
        assertEquals(403, stranger.captured().status());

        MediaTestExchange missingItem = fx.exchange("POST", "/api/media/no-such/audio-tracks",
                Map.of("id", "no-such"), null, "{\"track_index\":0}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(missingItem);
        assertEquals(404, missingItem.captured().status());
    }

    @Test
    @DisplayName("更新：出现的键才更新（label/is_default）")
    void updateKeepsAbsentKeys() throws Exception {
        String trackId = addAndId("{\"track_index\":0,\"label\":\"国配\",\"is_default\":true}");
        MediaTestExchange ex = fx.exchange("PUT", "/api/media/item-1/audio-tracks/" + trackId,
                Map.of("id", "item-1", "trackId", trackId), null, "{\"label\":\"国语\"}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(ex);
        assertEquals(200, ex.captured().status());
        JsonNode body = fx.json(ex);
        assertEquals("国语", body.get("label").asText());
        assertTrue(body.get("isDefault").asBoolean(), "未出现的 isDefault 保持原值");
    }

    @Test
    @DisplayName("选择：upsert/按用户隔离/清除；track_id 非法 → 400")
    void selectionLifecycle() throws Exception {
        String trackId = addAndId("{\"track_index\":0}");

        MediaTestExchange select = fx.exchange("PUT", "/api/media/item-1/audio-tracks/selection",
                Map.of("id", "item-1"), null, "{\"track_id\":\"" + trackId + "\"}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(select);
        assertEquals(200, select.captured().status());
        assertEquals(trackId, fx.json(select).get("selected").asText());

        // u1 视图带 selected；u2 视图 null（按用户隔离）
        MediaTestExchange u1View = fx.exchange("GET", "/api/media/item-1/audio-tracks", Map.of("id", "item-1"), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(u1View);
        assertEquals(trackId, fx.json(u1View).get("selected").asText());
        MediaTestExchange u2View = fx.exchange("GET", "/api/media/item-1/audio-tracks", Map.of("id", "item-1"), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u2"));
        fx.dispatch(u2View);
        assertTrue(fx.json(u2View).get("selected").isNull());

        // 清除选择
        MediaTestExchange clear = fx.exchange("PUT", "/api/media/item-1/audio-tracks/selection",
                Map.of("id", "item-1"), null, "{\"track_id\":null}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(clear);
        assertEquals(200, clear.captured().status());
        assertTrue(fx.json(clear).get("selected").isNull());

        // 非法 track_id
        MediaTestExchange bad = fx.exchange("PUT", "/api/media/item-1/audio-tracks/selection",
                Map.of("id", "item-1"), null, "{\"track_id\":\"no-such\"}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(bad);
        assertEquals(400, bad.captured().status());

        // 条目缺失
        MediaTestExchange missingItem = fx.exchange("PUT", "/api/media/no-such/audio-tracks/selection",
                Map.of("id", "no-such"), null, "{\"track_id\":null}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(missingItem);
        assertEquals(404, missingItem.captured().status());
    }

    @Test
    @DisplayName("删除音轨：级联清理选择偏好（悬挂引用 → selected null）；不存在 → 404")
    void removeTrackClearsSelection() throws Exception {
        String trackId = addAndId("{\"track_index\":0}");
        MediaTestExchange preselect = fx.exchange("PUT", "/api/media/item-1/audio-tracks/selection", Map.of("id", "item-1"),
                null, "{\"track_id\":\"" + trackId + "\"}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(preselect);
        assertEquals(200, preselect.captured().status(), "前置选择须成功");

        MediaTestExchange remove = fx.exchange("DELETE", "/api/media/item-1/audio-tracks/" + trackId,
                Map.of("id", "item-1", "trackId", trackId), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(remove);
        assertEquals(204, remove.captured().status());

        MediaTestExchange view = fx.exchange("GET", "/api/media/item-1/audio-tracks", Map.of("id", "item-1"), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(view);
        assertTrue(fx.json(view).get("selected").isNull(), "音轨删除后偏好不得悬挂");

        MediaTestExchange again = fx.exchange("DELETE", "/api/media/item-1/audio-tracks/" + trackId,
                Map.of("id", "item-1", "trackId", trackId), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(again);
        assertEquals(404, again.captured().status());
    }

    @Test
    @DisplayName("跨条目 trackId 探测 → 404（不泄露存在性）")
    void crossItemTrackProbe() throws Exception {
        fx.seedItem("item-2", "u1", null);
        String trackId = addAndId("{\"track_index\":0}");
        MediaTestExchange ex = fx.exchange("DELETE", "/api/media/item-2/audio-tracks/" + trackId,
                Map.of("id", "item-2", "trackId", trackId), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(ex);
        assertEquals(404, ex.captured().status());
    }
}