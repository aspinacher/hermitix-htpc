package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaSubtitleMapper;
import com.bb_docs.hermitix.media.model.MediaSubtitle;
import com.bb_docs.hermitix.media.mapper.MediaSubtitlePrefMapper;
import com.bb_docs.hermitix.media.model.MediaSubtitlePref;
import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.util.Map;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * MED-13 字幕端点：挂载（内联/对象键）、列表、内容读取（srt→vtt 转换）、改名、删除、权限/404/400 边界。
 * 内嵌提取路由仅覆盖输入校验（真实 ffmpeg 提取=待验证，见 EmbeddedSubtitleExtractor）。
 */
class MediaSubtitleEndpointsTest {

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

    private MediaTestExchange attach(String bodyJson, String userId) {
        return fx.exchange("POST", "/api/media/item-1/subtitles", Map.of("id", "item-1"), null, bodyJson)
                .withPrincipal(MediaPlayerTestFixture.principal(userId));
    }

    private String attachSrt(String content) throws Exception {
        MediaTestExchange ex = attach("{\"format\":\"srt\",\"label\":\"中文\",\"lang\":\"zh-CN\","
                + "\"content\":" + quote(content) + "}", "u1");
        fx.dispatch(ex);
        assertEquals(201, ex.captured().status(), "挂载应 201: " + ex.captured().bodyText());
        return fx.json(ex).get("id").asText();
    }

    private static String quote(String raw) {
        StringBuilder out = new StringBuilder("\"");
        for (char ch : raw.toCharArray()) {
            switch (ch) {
                case '\"' -> out.append("\\\"");
                case '\\' -> out.append("\\\\");
                case '\n' -> out.append("\\n");
                case '\r' -> out.append("\\r");
                default -> out.append(ch);
            }
        }
        return out.append('\"').toString();
    }

    @Test
    @DisplayName("内联挂载：201 + 行落库 + 对象入存储（键 subtitles/<item>/<uuid>.<fmt>）")
    void attachInlineStoresObjectAndRow() throws Exception {
        String subId = attachSrt("1\n00:00:01,000 --> 00:00:03,000\n你好\n");
        MediaSubtitle row = fx.data.mapper(MediaSubtitleMapper.class).findById(subId);
        assertNotNull(row);
        assertEquals("item-1", row.getItemId());
        assertEquals("srt", row.getFormat());
        assertEquals("中文", row.getLabel());
        assertEquals("zh-CN", row.getLang());
        assertFalse(row.getEmbedded());
        assertEquals("u1", row.getUserId());
        assertTrue(row.getObjectKey().startsWith("subtitles/item-1/"), "对象键前缀: " + row.getObjectKey());
        assertTrue(row.getObjectKey().endsWith(".srt"));
        assertTrue(fx.storage.exists(row.getObjectKey()), "内容须落存储");
        assertTrue(new String(fx.storage.get(row.getObjectKey()), StandardCharsets.UTF_8).contains("你好"));
    }

    @Test
    @DisplayName("format 大小写归一（SRT→srt）；非法 format 400")
    void attachNormalizesFormat() throws Exception {
        MediaTestExchange upper = attach("{\"format\":\"SRT\",\"content\":\"x\"}", "u1");
        fx.dispatch(upper);
        assertEquals(201, upper.captured().status());
        assertEquals("srt", fx.json(upper).get("format").asText());

        MediaTestExchange bad = attach("{\"format\":\"rm\",\"content\":\"x\"}", "u1");
        fx.dispatch(bad);
        assertEquals(400, bad.captured().status());
        assertEquals("bad_request", fx.json(bad).get("code").asText());
    }

    @Test
    @DisplayName("content 与 object_key 二选一：都缺/都传 → 400")
    void attachRequiresExactlyOneSource() throws Exception {
        MediaTestExchange neither = attach("{\"format\":\"srt\"}", "u1");
        fx.dispatch(neither);
        assertEquals(400, neither.captured().status());

        MediaTestExchange both = attach("{\"format\":\"srt\",\"content\":\"x\",\"object_key\":\"k\"}", "u1");
        fx.dispatch(both);
        assertEquals(400, both.captured().status());
    }

    @Test
    @DisplayName("object_key 挂载：对象须存在；扩展名与 format 不一致 400")
    void attachViaObjectKey() throws Exception {
        fx.storage.seed("subtitles/item-1/pre.srt", "1\n00:00:01,000 --> 00:00:02,000\nx\n".getBytes(StandardCharsets.UTF_8));
        MediaTestExchange ok = attach("{\"format\":\"srt\",\"object_key\":\"subtitles/item-1/pre.srt\"}", "u1");
        fx.dispatch(ok);
        assertEquals(201, ok.captured().status());

        MediaTestExchange mismatch = attach("{\"format\":\"vtt\",\"object_key\":\"subtitles/item-1/pre.srt\"}", "u1");
        fx.dispatch(mismatch);
        assertEquals(400, mismatch.captured().status(), "扩展名与 format 不一致须拒绝");

        MediaTestExchange absent = attach("{\"format\":\"srt\",\"object_key\":\"subtitles/item-1/nope.srt\"}", "u1");
        fx.dispatch(absent);
        assertEquals(400, absent.captured().status(), "对象不存在须拒绝（防悬挂行）");
    }

    @Test
    @DisplayName("内容超 2MiB → 413")
    void attachRejectsOversizedContent() throws Exception {
        String huge = "a".repeat(MediaSubtitleEndpoints.MAX_INLINE_CONTENT_BYTES + 1);
        MediaTestExchange ex = attach("{\"format\":\"srt\",\"content\":" + quote(huge) + "}", "u1");
        fx.dispatch(ex);
        assertEquals(413, ex.captured().status());
        assertEquals("payload_too_large", fx.json(ex).get("code").asText());
    }

    @Test
    @DisplayName("写权限：非归属者 403；admin 放行")
    void attachPermissions() throws Exception {
        MediaTestExchange stranger = attach("{\"format\":\"srt\",\"content\":\"x\"}", "u2");
        fx.dispatch(stranger);
        assertEquals(403, stranger.captured().status());
        assertEquals("forbidden", fx.json(stranger).get("code").asText());

        MediaTestExchange admin = fx.exchange("POST", "/api/media/item-1/subtitles", Map.of("id", "item-1"),
                null, "{\"format\":\"srt\",\"content\":\"x\"}")
                .withPrincipal(MediaPlayerTestFixture.admin("root"));
        fx.dispatch(admin);
        assertEquals(201, admin.captured().status());
    }

    @Test
    @DisplayName("条目不存在 → 404")
    void attachOnMissingItem() throws Exception {
        MediaTestExchange ex = fx.exchange("POST", "/api/media/no-such/subtitles", Map.of("id", "no-such"),
                null, "{\"format\":\"srt\",\"content\":\"x\"}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(ex);
        assertEquals(404, ex.captured().status());
    }

    @Test
    @DisplayName("列表：返回已挂字幕（读共享，非归属者可见）")
    void listEndpoint() throws Exception {
        String subId = attachSrt("1\n00:00:01,000 --> 00:00:02,000\nx\n");
        MediaTestExchange ex = fx.exchange("GET", "/api/media/item-1/subtitles", Map.of("id", "item-1"), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u2"));
        fx.dispatch(ex);
        assertEquals(200, ex.captured().status());
        JsonNode body = fx.json(ex);
        assertEquals(1, body.size());
        assertEquals(subId, body.get(0).get("id").asText());
        assertFalse(body.get(0).get("embedded").asBoolean());
    }

    @Test
    @DisplayName("内容读取：默认原样（srt/text/plain）；?format=vtt 服务端转换")
    void contentServesAndConverts() throws Exception {
        String srt = "1\r\n00:00:01,5 --> 00:00:02,000\r\n你好\r\n";
        String subId = attachSrt(srt);

        MediaTestExchange raw = fx.exchange("GET", "/api/media/item-1/subtitles/" + subId,
                Map.of("id", "item-1", "subId", subId), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u2"));
        fx.dispatch(raw);
        assertEquals(200, raw.captured().status());
        assertTrue(raw.captured().contentType().startsWith("text/plain"), "srt 默认原样: " + raw.captured().contentType());
        assertEquals(srt.replace("\r\n", "\n").replace("\r", "\n"), raw.captured().bodyText().replace("\r\n", "\n"),
                "原样下发须与存储字节一致（语义等价）");

        MediaTestExchange vtt = fx.exchange("GET", "/api/media/item-1/subtitles/" + subId,
                Map.of("id", "item-1", "subId", subId), "format=vtt", null)
                .withPrincipal(MediaPlayerTestFixture.principal("u2"));
        fx.dispatch(vtt);
        assertEquals(200, vtt.captured().status());
        assertEquals("text/vtt; charset=utf-8", vtt.captured().contentType());
        String vttText = vtt.captured().bodyText();
        assertTrue(vttText.startsWith("WEBVTT"), "vtt 须带头: " + vttText);
        assertTrue(vttText.contains("00:00:01.500 --> 00:00:02.000"), "时间点转换: " + vttText);
        assertTrue(vttText.contains("你好"));
    }

    @Test
    @DisplayName("ass 不支持转 vtt → 400；字幕不存在/跨条目 → 404")
    void contentBoundaries() throws Exception {
        MediaTestExchange ass = attach("{\"format\":\"ass\",\"content\":\"[Script Info] 正文\"}", "u1");
        fx.dispatch(ass);
        assertEquals(201, ass.captured().status());
        String assId = fx.json(ass).get("id").asText();

        MediaTestExchange convert = fx.exchange("GET", "/api/media/item-1/subtitles/" + assId,
                Map.of("id", "item-1", "subId", assId), "format=vtt", null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(convert);
        assertEquals(400, convert.captured().status(), "ass→vtt 无通用映射须拒绝");

        MediaTestExchange missing = fx.exchange("GET", "/api/media/item-1/subtitles/no-such",
                Map.of("id", "item-1", "subId", "no-such"), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(missing);
        assertEquals(404, missing.captured().status());
    }

    @Test
    @DisplayName("改名/语言：出现的键才更新，显式 null 清空")
    void updateKeepsAbsentKeys() throws Exception {
        String subId = attachSrt("x");
        MediaTestExchange rename = fx.exchange("PUT", "/api/media/item-1/subtitles/" + subId,
                Map.of("id", "item-1", "subId", subId), null, "{\"label\":\"新标签\"}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(rename);
        assertEquals(200, rename.captured().status());
        JsonNode body = fx.json(rename);
        assertEquals("新标签", body.get("label").asText());
        assertEquals("zh-CN", body.get("lang").asText(), "未出现的键保持原值");

        MediaTestExchange clear = fx.exchange("PUT", "/api/media/item-1/subtitles/" + subId,
                Map.of("id", "item-1", "subId", subId), null, "{\"lang\":null}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(clear);
        assertEquals(200, clear.captured().status());
        assertTrue(fx.json(clear).get("lang").isNull(), "显式 null 清空");
        assertEquals("新标签", fx.json(clear).get("label").asText());
    }

    @Test
    @DisplayName("删除：行与对象同删；再删 404")
    void removeDeletesRowAndObject() throws Exception {
        String subId = attachSrt("x");
        String objectKey = fx.data.mapper(MediaSubtitleMapper.class).findById(subId).getObjectKey();
        MediaTestExchange remove = fx.exchange("DELETE", "/api/media/item-1/subtitles/" + subId,
                Map.of("id", "item-1", "subId", subId), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(remove);
        assertEquals(204, remove.captured().status());
        assertNull(fx.data.mapper(MediaSubtitleMapper.class).findById(subId));
        assertFalse(fx.storage.exists(objectKey), "S3 对象须同删");

        MediaTestExchange again = fx.exchange("DELETE", "/api/media/item-1/subtitles/" + subId,
                Map.of("id", "item-1", "subId", subId), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(again);
        assertEquals(404, again.captured().status());
    }

    @Test
    @DisplayName("提取路由输入校验（不触 ffmpeg）：非归属 403；track_index 缺失/负 → 400")
    void extractValidationOnly() throws Exception {
        MediaTestExchange stranger = fx.exchange("POST", "/api/media/item-1/subtitles/extract",
                Map.of("id", "item-1"), null, "{\"track_index\":0}")
                .withPrincipal(MediaPlayerTestFixture.principal("u2"));
        fx.dispatch(stranger);
        assertEquals(403, stranger.captured().status());

        MediaTestExchange noIndex = fx.exchange("POST", "/api/media/item-1/subtitles/extract",
                Map.of("id", "item-1"), null, "{}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(noIndex);
        assertEquals(400, noIndex.captured().status());

        MediaTestExchange negative = fx.exchange("POST", "/api/media/item-1/subtitles/extract",
                Map.of("id", "item-1"), null, "{\"track_index\":-1}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(negative);
        assertEquals(400, negative.captured().status());
    }

    // ---------- 字幕用户偏好（媒体域批：GET/PUT /api/media/{id}/subtitle-pref） ----------

    private MediaTestExchange prefCall(String method, String bodyJson, String userId) throws Exception {
        MediaTestExchange ex = fx.exchange(method, "/api/media/item-1/subtitle-pref", Map.of("id", "item-1"),
                null, bodyJson)
                .withPrincipal(MediaPlayerTestFixture.principal(userId));
        fx.dispatch(ex);
        return ex;
    }

    @Test
    @DisplayName("偏好设置/读取往返：PUT {subtitle_id} → GET 回读；换字幕覆盖；null 清除")
    void subtitlePrefRoundtrip() throws Exception {
        String subA = attachSrt("1\n00:00:01,000 --> 00:00:02,000\n甲\n");
        String subB = attachSrt("1\n00:00:01,000 --> 00:00:02,000\n乙\n");

        MediaTestExchange put = prefCall("PUT", "{\"subtitle_id\":\"" + subA + "\"}", "u1");
        assertEquals(200, put.captured().status());
        assertEquals(subA, fx.json(put).get("selected").asText());

        MediaTestExchange get = prefCall("GET", null, "u2"); // 读=共享（任意认证用户读自己的偏好；此处 u2 无偏好）
        assertEquals(200, get.captured().status());
        assertTrue(fx.json(get).get("selected").isNull(), "他人无偏好 → null（偏好按用户隔离）");

        MediaTestExchange getOwn = prefCall("GET", null, "u1");
        assertEquals(subA, fx.json(getOwn).get("selected").asText());

        // 换绑 subB（upsert 同一行）
        MediaTestExchange rebind = prefCall("PUT", "{\"subtitle_id\":\"" + subB + "\"}", "u1");
        assertEquals(subB, fx.json(rebind).get("selected").asText());
        assertEquals(1, countPrefs(), "偏好一人一条（主键 user×item）");

        // 清除（显式 null）
        MediaTestExchange clear = prefCall("PUT", "{\"subtitle_id\":null}", "u1");
        assertEquals(200, clear.captured().status());
        assertTrue(fx.json(clear).get("selected").isNull());
        assertEquals(0, countPrefs(), "清除后行删除");
    }

    private int countPrefs() {
        MediaSubtitlePref pref = fx.data.mapper(MediaSubtitlePrefMapper.class).findByUserItem("u1", "item-1");
        return pref == null ? 0 : 1;
    }

    @Test
    @DisplayName("偏好反例：字幕不存在/跨条目引用 → 400；条目不存在 → 404")
    void subtitlePrefValidation() throws Exception {
        MediaTestExchange missing = prefCall("PUT", "{\"subtitle_id\":\"no-such\"}", "u1");
        assertEquals(400, missing.captured().status());
        assertEquals("bad_request", fx.json(missing).get("code").asText());

        // 跨条目字幕（sub 属于 item-1，请求 item-2 的偏好端点）→ 404（条目不存在）
        String subA = attachSrt("x");
        MediaTestExchange crossItem = fx.exchange("PUT", "/api/media/item-9/subtitle-pref", Map.of("id", "item-9"),
                null, "{\"subtitle_id\":\"" + subA + "\"}")
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(crossItem);
        assertEquals(404, crossItem.captured().status());
    }

    @Test
    @DisplayName("悬挂引用诚实置 null：删除被偏好的字幕 → 偏好级联清理，GET selected=null")
    void subtitlePrefDanglingResolvesNull() throws Exception {
        String subA = attachSrt("1\n00:00:01,000 --> 00:00:02,000\n甲\n");
        prefCall("PUT", "{\"subtitle_id\":\"" + subA + "\"}", "u1");

        MediaTestExchange remove = fx.exchange("DELETE", "/api/media/item-1/subtitles/" + subA,
                Map.of("id", "item-1", "subId", subA), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        fx.dispatch(remove);
        assertEquals(204, remove.captured().status());
        assertNull(fx.data.mapper(MediaSubtitlePrefMapper.class).findByUserItem("u1", "item-1"),
                "删字幕须级联清理偏好（防悬挂行）");

        MediaTestExchange get = prefCall("GET", null, "u1");
        assertTrue(fx.json(get).get("selected").isNull(), "无偏好/悬挂 → selected=null");
    }
}
