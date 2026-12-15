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
 * MED-25 跳片头片尾端点：GET 全 null 形态、PUT 部分更新/合并/清空、校验（非负/start<end/不超片长）、
 * DELETE 幂等、权限/404 边界。
 */
class MediaSkipMarkEndpointsTest {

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

    private MediaTestExchange put(String bodyJson, String userId) {
        return fx.exchange("PUT", "/api/media/item-1/skip-mark", Map.of("id", "item-1"), null, bodyJson)
                .withPrincipal(MediaPlayerTestFixture.principal(userId));
    }

    private MediaTestExchange get(String userId) {
        return fx.exchange("GET", "/api/media/item-1/skip-mark", Map.of("id", "item-1"), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal(userId));
    }

    @Test
    @DisplayName("未设置 → 200 全 null 平铺对象（含 item_id）")
    void getWithoutMarkReturnsNulls() throws Exception {
        MediaTestExchange ex = get("u1");
        fx.dispatch(ex);
        assertEquals(200, ex.captured().status());
        JsonNode body = fx.json(ex);
        assertEquals("item-1", body.get("item_id").asText());
        assertTrue(body.get("intro_start").isNull());
        assertTrue(body.get("intro_end").isNull());
        assertTrue(body.get("outro_start").isNull());
        assertTrue(body.get("outro_end").isNull());
    }

    @Test
    @DisplayName("PUT 部分更新 → 合并（intro 后再设 outro，intro 保持）")
    void putPartialUpsertMerges() throws Exception {
        MediaTestExchange intro = put("{\"intro_start\":10,\"intro_end\":90}", "u1");
        fx.dispatch(intro);
        assertEquals(200, intro.captured().status());
        assertEquals(10, fx.json(intro).get("intro_start").asInt());
        assertEquals(90, fx.json(intro).get("intro_end").asInt());

        MediaTestExchange outro = put("{\"outro_start\":7000,\"outro_end\":7150}", "u1");
        fx.dispatch(outro);
        assertEquals(200, outro.captured().status());
        JsonNode body = fx.json(outro);
        assertEquals(10, body.get("intro_start").asInt(), "未出现的键保持原值");
        assertEquals(7000, body.get("outro_start").asInt());
        assertEquals(7150, body.get("outro_end").asInt());
    }

    @Test
    @DisplayName("PUT 显式 null 清空单字段")
    void putExplicitNullClears() throws Exception {
        MediaTestExchange seed = put("{\"intro_start\":10,\"intro_end\":90,\"outro_start\":7000,\"outro_end\":7150}", "u1");
        fx.dispatch(seed);
        assertEquals(200, seed.captured().status());
        MediaTestExchange clear = put("{\"intro_end\":null}", "u1");
        fx.dispatch(clear);
        assertEquals(200, clear.captured().status());
        JsonNode body = fx.json(clear);
        assertTrue(body.get("intro_end").isNull());
        assertEquals(10, body.get("intro_start").asInt(), "其余字段不受影响");
    }

    @Test
    @DisplayName("校验：负值/start>=end/非法整数/超片长 → 400")
    void putValidation() throws Exception {
        MediaTestExchange negative = put("{\"intro_start\":-5}", "u1");
        fx.dispatch(negative);
        assertEquals(400, negative.captured().status());

        MediaTestExchange inverted = put("{\"intro_start\":90,\"intro_end\":10}", "u1");
        fx.dispatch(inverted);
        assertEquals(400, inverted.captured().status(), "start>=end 须拒绝");

        MediaTestExchange notInteger = put("{\"intro_start\":\"abc\"}", "u1");
        fx.dispatch(notInteger);
        assertEquals(400, notInteger.captured().status());

        fx.seedItem("item-short", "u1", 100);
        MediaTestExchange overDuration = fx.exchange("PUT", "/api/media/item-short/skip-mark",
                Map.of("id", "item-short"), null, "{\"outro_end\":200}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(overDuration);
        assertEquals(400, overDuration.captured().status(), "标记不得超过已知片长");
    }

    @Test
    @DisplayName("duration 未知的条目不做片长校验（禁猜）")
    void putWithoutDurationSkipsLengthCheck() throws Exception {
        fx.seedItem("item-nodur", "u1", null);
        MediaTestExchange ex = fx.exchange("PUT", "/api/media/item-nodur/skip-mark",
                Map.of("id", "item-nodur"), null, "{\"intro_start\":0,\"intro_end\":99999}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(ex);
        assertEquals(200, ex.captured().status());
    }

    @Test
    @DisplayName("DELETE 幂等；删后 GET 全 null")
    void deleteIsIdempotent() throws Exception {
        MediaTestExchange noop = fx.exchange("DELETE", "/api/media/item-1/skip-mark", Map.of("id", "item-1"),
                null, null).withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(noop);
        assertEquals(204, noop.captured().status());

        put("{\"intro_start\":10,\"intro_end\":90}", "u1");
        MediaTestExchange remove = fx.exchange("DELETE", "/api/media/item-1/skip-mark", Map.of("id", "item-1"),
                null, null).withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(remove);
        assertEquals(204, remove.captured().status());

        MediaTestExchange after = get("u1");
        fx.dispatch(after);
        assertEquals(200, after.captured().status());
        assertTrue(fx.json(after).get("intro_start").isNull());
    }

    @Test
    @DisplayName("权限：非归属 PUT/DELETE → 403；GET 共享可读；条目缺失 → 404")
    void permissions() throws Exception {
        MediaTestExchange strangerPut = put("{\"intro_start\":10}", "u2");
        fx.dispatch(strangerPut);
        assertEquals(403, strangerPut.captured().status());

        MediaTestExchange strangerGet = get("u2");
        fx.dispatch(strangerGet);
        assertEquals(200, strangerGet.captured().status(), "读为共享语义");

        MediaTestExchange missingItem = fx.exchange("GET", "/api/media/no-such/skip-mark",
                Map.of("id", "no-such"), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(missingItem);
        assertEquals(404, missingItem.captured().status());
    }
}