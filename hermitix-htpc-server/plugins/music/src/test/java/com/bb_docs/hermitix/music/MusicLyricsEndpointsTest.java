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
import com.bb_docs.hermitix.server.api.security.Principal;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.Callable;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * MUS-15 歌词端点单测（真实 H2 + 端点 handler；夹具对齐 MusicOwnershipTest）。
 * 正反例覆盖：400 边界 / 404（非属主=不可见=不存在，music 契约无 403）/ 413 / 幂等 upsert /
 * 幂等删除 / LRC 非法格式 / 上传解码（UTF-8/GBK）/ 删曲级联。
 */
class MusicLyricsEndpointsTest {

    /** 测试断言用 mapper：注册 JavaTimeModule（LocalDateTime→ISO 字符串；宿主 JsonMapper 同口径，jsr310 经 server-api 传递在类路径）。 */
    private static final ObjectMapper JSON = new ObjectMapper()
            .registerModule(new com.fasterxml.jackson.datatype.jsr310.JavaTimeModule());
    private static final String LRC =
            "[ti:爱情悬崖]\n[ar:周杰伦]\n[00:00.00]作词:方文山\n[00:12.34]一次永远 两个世界\n[01:02.00]桥段\n";
    /** 1:N 多版本测试素材（媒体域批 V8）：原文行（lang=NULL）+ 译文行（lang=en）。 */
    private static final String ORIG_LRC = "[00:00.00]作词:方文山\n[00:12.34]一次永远 两个世界\n";
    private static final String EN_LRC = "[00:00.00]Lyricist: Vincent Fang\n[00:12.34]One forever, two worlds\n";

    private MusicH2DataAccess data;
    private MusicTestRouter router;
    private String trackId;
    private String foreignTrackId;

    @BeforeEach
    void setUp() {
        data = MusicH2DataAccess.start();
        data.migrate(List.of(MusicH2DataAccess.MIGRATION_LOCATION), MusicH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.music.mapper.MusicMappers.all());
        // 双用户各走真实扫描路径（同 MusicOwnershipTest 夹具）
        new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects("music/周杰伦/范特西/01 - 爱情悬崖.mp3")).scan(null, "u1");
        new MusicScanService(MusicConfig.empty(), data,
                (prefix, limit) -> MusicScanServiceTest.objects("music/孙燕姿/我要的幸福/01 - 开始懂了.mp3")).scan(null, "u2");
        trackId = data.mapper(TrackMapper.class).search("爱情悬崖", 10, 0).get(0).getId();
        foreignTrackId = data.mapper(TrackMapper.class).search("开始懂了", 10, 0).get(0).getId();
        router = new MusicTestRouter();
        MusicEndpoints.Ctx ctx = new MusicEndpoints.Ctx(data, MusicConfig.empty(),
                new MusicStorage(MusicConfig.empty()), null, new MusicTestAuthService(), null, key -> {
                });
        MusicLyricsEndpoints.register(router, ctx);
        MusicEndpoints.register(router, ctx);
    }

    // ---------- GET ----------

    @Test
    @DisplayName("GET 正例：原文 + 解析行数组（camelCase 键、timeMs 毫秒、按时间排序）")
    void getReturnsRawAndParsedLines() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", LRC, "zh", -200L), "u1");
        MusicTestExchange e = invoke("GET", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, null, "u1");
        MusicTestExchange.CapturedResponse ok = (MusicTestExchange.CapturedResponse) e.response();
        assertEquals(200, ok.status());
        JsonNode node = jsonOf(e);
        assertEquals(trackId, node.get("trackId").asText());
        assertEquals("lrc", node.get("format").asText());
        assertEquals("manual", node.get("source").asText());
        assertEquals("zh", node.get("lang").asText());
        assertEquals(-200, node.get("offsetMs").asInt());
        assertEquals(LRC, node.get("lyrics").asText());
        JsonNode lines = node.get("lines");
        assertTrue(lines.isArray());
        assertEquals(3, lines.size());
        assertEquals(0L, lines.get(0).get("timeMs").asLong());
        assertEquals("作词:方文山", lines.get(0).get("text").asText());
        assertEquals(12340L, lines.get(1).get("timeMs").asLong());
        assertEquals(62000L, lines.get(2).get("timeMs").asLong());
        assertTrue(node.has("createdAt") && node.has("updatedAt"));
    }

    @Test
    @DisplayName("GET 反例：无歌词 → 404（双轨兜底信号）；非属主曲目 → 404（music 契约无 403）")
    void getMissingAndForeignAre404() throws Exception {
        ApiException missing = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, missing.code());

        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, body(null, LRC, null, null), "u1");
        ApiException foreign = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "非属主=不可见=404");

        ApiException ownMissing = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/music/tracks/{id}/lyrics", Map.of("id", foreignTrackId), null, null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, ownMissing.code(), "自己的曲目无歌词亦 404（客户端走兜底）");
    }

    @Test
    @DisplayName("GET 边界：空 track id → 400")
    void getBlankTrackIdIs400() {
        ApiException failure = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/music/tracks/{id}/lyrics", Map.of("id", "  "), null, null, "u1"));
        assertEquals(ErrorCode.BAD_REQUEST, failure.code());
    }

    // ---------- 1:N 多版本（媒体域批 V8：唯一键 (track_id, lang)） ----------

    @Test
    @DisplayName("GET ?lang= 选单版本：缺省=原文优先；?lang=en=译文；?lang=（空串）=原文行")
    void getLangSelectsVersion() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", ORIG_LRC, null, null), "u1");
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", EN_LRC, "en", null), "u1");

        JsonNode def = jsonOf(invoke("GET", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, null, "u1"));
        assertTrue(def.get("lang").isNull(), "缺省 lang=原文（NULL lang）");
        assertEquals(ORIG_LRC, def.get("lyrics").asText());

        JsonNode en = jsonOf(invoke("GET", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), "lang=en", null, "u1"));
        assertEquals("en", en.get("lang").asText());
        assertEquals(EN_LRC, en.get("lyrics").asText());

        JsonNode orig = jsonOf(invoke("GET", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), "lang=", null, "u1"));
        assertTrue(orig.get("lang").isNull(), "?lang= 空串=原文行");
        assertEquals(ORIG_LRC, orig.get("lyrics").asText());
    }

    @Test
    @DisplayName("GET ?lang= 反例：不存在的语言版本 → 404（与无歌词同一兜底信号）")
    void getMissingLangVersionIs404() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", ORIG_LRC, null, null), "u1");
        ApiException failure = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), "lang=fr", null, "u1"));
        assertEquals(ErrorCode.NOT_FOUND, failure.code());
    }

    @Test
    @DisplayName("GET /lyrics/list：全版本清单（原文在前）；无歌词=200+空 items；非属主=404")
    void listReturnsAllVersions() throws Exception {
        MusicTestExchange empty = invoke("GET", "/api/music/tracks/{id}/lyrics/list", Map.of("id", trackId), null, null, "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) empty.response()).status(), "无歌词=空清单 200（集合语义）");
        assertEquals(0, jsonOf(empty).get("items").size());

        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", EN_LRC, "en", null), "u1");
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", ORIG_LRC, "", null), "u1");
        JsonNode items = jsonOf(invoke("GET", "/api/music/tracks/{id}/lyrics/list", Map.of("id", trackId), null, null, "u1")).get("items");
        assertEquals(2, items.size());
        assertTrue(items.get(0).get("lang").isNull(), "原文在前（清单首项）");
        assertEquals("en", items.get(1).get("lang").asText());

        ApiException foreign = assertThrows(ApiException.class,
                () -> invoke("GET", "/api/music/tracks/{id}/lyrics/list", Map.of("id", trackId), null, null, "u2"));
        assertEquals(ErrorCode.NOT_FOUND, foreign.code(), "非属主=不可见=404");
    }

    @Test
    @DisplayName("PUT 带 lang：同语言幂等 upsert 同一行；原文行唯一（不产生第二条 NULL lang）")
    void putLangIsIdempotentPerVersion() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", ORIG_LRC, "", null), "u1");
        String origId = data.mapper(TrackLyricMapper.class).findByTrackIdAndLang(trackId, null).getId();

        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", "[00:01.00]第二版", "", null), "u1");
        assertEquals(origId, data.mapper(TrackLyricMapper.class).findByTrackIdAndLang(trackId, null).getId(),
                "重复写原文不得产生第二行（原文版唯一）");

        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", EN_LRC, "en", null), "u1");
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", "[00:02.00]en v2", "en", null), "u1");
        assertEquals(2, data.mapper(TrackLyricMapper.class).listByTrackId(trackId).size(),
                "原文+译文=两行；同语言重复写 upsert 同一行");
    }

    @Test
    @DisplayName("PUT offsetMs（无内容）：曲目级校准——全版本 offset_ms 同步（Kodi/Navidrome 口径）")
    void offsetSyncsAcrossVersions() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", ORIG_LRC, "", null), "u1");
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", EN_LRC, "en", null), "u1");
        MusicTestExchange cal = invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                "{\"offsetMs\":-500}", "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) cal.response()).status());
        assertEquals(-500, jsonOf(cal).get("offsetMs").asInt(), "响应=主版本行视图");
        List<TrackLyric> rows = data.mapper(TrackLyricMapper.class).listByTrackId(trackId);
        assertEquals(2, rows.size());
        assertTrue(rows.stream().allMatch(r -> Long.valueOf(-500L).equals(r.getOffsetMs())),
                "全版本偏移须同步（曲目级校准）");
        assertEquals(ORIG_LRC, rows.stream().filter(r -> r.getLang() == null).findFirst().orElseThrow().getContent(),
                "校准不得改动内容");
    }

    @Test
    @DisplayName("DELETE ?lang=en：仅删译文版本原文无损；DELETE 无 lang 键=删全部（旧语义）")
    void deleteLangRemovesOnlyThatVersion() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", ORIG_LRC, "", null), "u1");
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", EN_LRC, "en", null), "u1");

        MusicTestExchange one = invoke("DELETE", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), "lang=en", null, "u1");
        assertEquals(204, ((MusicTestExchange.CapturedResponse) one.response()).status());
        TrackLyricMapper mapper = data.mapper(TrackLyricMapper.class);
        assertNull(mapper.findByTrackIdAndLang(trackId, "en"), "译文版本须被删");
        assertNotNull(mapper.findByTrackIdAndLang(trackId, null), "原文须存活");

        MusicTestExchange all = invoke("DELETE", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, null, "u1");
        assertEquals(204, ((MusicTestExchange.CapturedResponse) all.response()).status());
        assertNull(mapper.findByTrackId(trackId), "无 lang 键=删全部（旧语义保留）");
    }

    @Test
    @DisplayName("DELETE ?lang=（空串）：仅删原文行，译文存活")
    void deleteEmptyLangRemovesOnlyOriginal() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", ORIG_LRC, "", null), "u1");
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", EN_LRC, "en", null), "u1");
        MusicTestExchange ex = invoke("DELETE", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), "lang=", null, "u1");
        assertEquals(204, ((MusicTestExchange.CapturedResponse) ex.response()).status());
        TrackLyricMapper mapper = data.mapper(TrackLyricMapper.class);
        assertNull(mapper.findByTrackIdAndLang(trackId, null), "原文行须被删");
        assertNotNull(mapper.findByTrackIdAndLang(trackId, "en"), "译文须存活");
    }

    @Test
    @DisplayName("上传 ?lang=en：创建译文版本（曲目级偏移带入）；原文不受影响")
    void uploadLangTargetsVersion() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", ORIG_LRC, "", -300L), "u1");
        MusicTestExchange en = invokeBytes("POST", "/api/music/tracks/{id}/lyrics/upload", Map.of("id", trackId),
                "filename=translation.lrc&lang=en", EN_LRC.getBytes(StandardCharsets.UTF_8), "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) en.response()).status());
        JsonNode node = jsonOf(en);
        assertEquals("en", node.get("lang").asText());
        assertEquals("upload", node.get("source").asText());
        assertEquals(-300, node.get("offsetMs").asInt(), "曲目级偏移带入新版本");
        TrackLyricMapper mapper = data.mapper(TrackLyricMapper.class);
        assertEquals(ORIG_LRC, mapper.findByTrackIdAndLang(trackId, null).getContent(), "原文不受影响");
        assertEquals(EN_LRC, mapper.findByTrackIdAndLang(trackId, "en").getContent());
    }

    // ---------- PUT ----------

    @Test
    @DisplayName("PUT 正例 + 幂等：首写插入（source=manual、偏移默认 0），重复写 upsert 同一行")
    void putIsIdempotentUpsert() throws Exception {
        MusicTestExchange first = invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("lrc", LRC, "zh", null), "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) first.response()).status());
        TrackLyricMapper mapper = data.mapper(TrackLyricMapper.class);
        TrackLyric row = mapper.findByTrackId(trackId);
        assertNotNull(row);
        assertEquals("manual", row.getSource());
        assertEquals(Long.valueOf(0L), row.getOffsetMs(), "偏移默认 0");
        assertEquals("zh", row.getLang());

        String firstId = row.getId();
        MusicTestExchange second = invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body(null, "[00:01.00]第二版", null, null), "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) second.response()).status());
        TrackLyric after = mapper.findByTrackId(trackId);
        assertEquals(firstId, after.getId(), "upsert 不得产生第二行（track_id 唯一键）");
        assertEquals("[00:01.00]第二版", after.getContent());
        assertEquals("manual", after.getSource());
        assertEquals(Long.valueOf(0L), after.getOffsetMs(), "未传偏移时保留");
    }

    @Test
    @DisplayName("PUT 反例：无时间轴 / 非法标签 / 无标签文本 → 400（LRC 校验失败，写入边界严格）")
    void putRejectsInvalidLrc() throws Exception {
        assertApi(ErrorCode.BAD_REQUEST, "LRC 校验失败", () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body(null, "没有任何时间轴的纯文本", null, null), "u1"));
        assertApi(ErrorCode.BAD_REQUEST, "LRC 校验失败", () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body(null, "[1:99]甲", null, null), "u1"));
        assertApi(ErrorCode.BAD_REQUEST, "LRC 校验失败", () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body(null, "第一行\n[00:01.00]甲", null, null), "u1"));
        assertNull(data.mapper(TrackLyricMapper.class).findByTrackId(trackId), "非法歌词不得落库");
    }

    @Test
    @DisplayName("PUT format=plain：无时间轴校验，GET lines=null")
    void putPlainFormatSkipsTimeline() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("plain", "纯文本歌词\n无时间轴", null, null), "u1");
        MusicTestExchange e = invoke("GET", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, null, "u1");
        JsonNode node = jsonOf(e);
        assertEquals("plain", node.get("format").asText());
        assertTrue(node.get("lines").isNull());
        assertEquals("纯文本歌词\n无时间轴", node.get("lyrics").asText());
    }

    @Test
    @DisplayName("PUT 边界：format 仅 lrc/plain / content 类型 / 首写缺 content / 非法 JSON / 空 id → 400")
    void putValidatesFields() throws Exception {
        assertApi(ErrorCode.BAD_REQUEST, "format 仅支持", () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body("srt", "[00:01]甲", null, null), "u1"));
        assertApi(ErrorCode.BAD_REQUEST, "content 必填", () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body(null, null, null, null), "u1"));
        assertApi(ErrorCode.BAD_REQUEST, "content 必须为字符串", () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, "{\"content\":123}", "u1"));
        assertApi(ErrorCode.BAD_REQUEST, "不是合法 JSON", () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, "{坏 JSON", "u1"));
        assertApi(ErrorCode.BAD_REQUEST, "缺少 track id", () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", ""), null,
                body(null, LRC, null, null), "u1"));
    }

    @Test
    @DisplayName("PUT offsetMs：数字/数字串接受；非整数 / 超 ±1h → 400；仅校准更新保留内容与 source")
    void putOffsetValidation() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body(null, LRC, null, null), "u1");
        MusicTestExchange calibrated = invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                "{\"offsetMs\":\"-500\"}", "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) calibrated.response()).status());
        JsonNode node = jsonOf(calibrated);
        assertEquals(-500, node.get("offsetMs").asInt());
        assertEquals(LRC, node.get("lyrics").asText(), "仅校准更新不得改动内容");
        assertEquals("manual", node.get("source").asText(), "仅校准更新保留 source");

        assertApi(ErrorCode.BAD_REQUEST, "整数毫秒", () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, "{\"offsetMs\":\"abc\"}", "u1"));
        assertApi(ErrorCode.BAD_REQUEST, "超出范围", () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                "{\"offsetMs\":99999999999}", "u1"));
    }

    @Test
    @DisplayName("PUT 边界：content 超 256KiB → 413；lang 超 16 → 400")
    void putSizeAndLangLimits() throws Exception {
        String huge = "词".repeat(200_000); // 600KB UTF-8 > 256KiB
        assertApi(ErrorCode.PAYLOAD_TOO_LARGE, "超过上限", () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, body(null, huge, null, null), "u1"));
        assertApi(ErrorCode.BAD_REQUEST, "lang 长度", () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body(null, LRC, "x".repeat(17), null), "u1"));
    }

    @Test
    @DisplayName("PUT 反例：非属主曲目 → 404（而非 403）且不落库")
    void putRejectsForeignTrack() throws Exception {
        assertApi(ErrorCode.NOT_FOUND, null, () -> invoke("PUT",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body(null, LRC, null, null), "u2"));
        assertNull(data.mapper(TrackLyricMapper.class).findByTrackId(trackId), "不得为不可见曲目落歌词");
    }

    // ---------- DELETE ----------

    @Test
    @DisplayName("DELETE：属主删除 204 且行消失；重复删除仍 204（幂等）；非属主 → 404 数据无损")
    void deleteIsIdempotentForOwner() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, body(null, LRC, null, null), "u1");
        assertApi(ErrorCode.NOT_FOUND, null, () -> invoke("DELETE",
                "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, null, "u2"));
        assertNotNull(data.mapper(TrackLyricMapper.class).findByTrackId(trackId), "非属主操作后数据必须存活");

        MusicTestExchange gone = invoke("DELETE", "/api/music/tracks/{id}/lyrics",
                Map.of("id", trackId), null, null, "u1");
        assertEquals(204, ((MusicTestExchange.CapturedResponse) gone.response()).status());
        assertNull(data.mapper(TrackLyricMapper.class).findByTrackId(trackId));

        MusicTestExchange again = invoke("DELETE", "/api/music/tracks/{id}/lyrics",
                Map.of("id", trackId), null, null, "u1");
        assertEquals(204, ((MusicTestExchange.CapturedResponse) again.response()).status(), "幂等：重复删除亦 204");
    }

    @Test
    @DisplayName("删曲级联：DELETE /api/music/tracks/{id} 后歌词行一并清理（防孤儿）")
    void deleteTrackCascadesLyrics() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null, body(null, LRC, null, null), "u1");
        MusicTestExchange gone = invoke("DELETE", "/api/music/tracks/{id}", Map.of("id", trackId), null, null, "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) gone.response()).status(),
                "第292轮契约：删曲 200 {status/trackId/objectKey/purged}");
        assertNull(data.mapper(TrackLyricMapper.class).findByTrackId(trackId), "歌词须随曲目清理");
    }

    // ---------- 上传 ----------

    @Test
    @DisplayName("上传正例：裸字节 .lrc → source=upload；校准偏移跨内容替换保留")
    void uploadStoresWithUploadSource() throws Exception {
        invoke("PUT", "/api/music/tracks/{id}/lyrics", Map.of("id", trackId), null,
                body(null, LRC, null, -300L), "u1");
        MusicTestExchange e = invokeBytes("POST", "/api/music/tracks/{id}/lyrics/upload", Map.of("id", trackId),
                "filename=sidecar-song.lrc", LRC.getBytes(StandardCharsets.UTF_8), "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) e.response()).status());
        JsonNode node = jsonOf(e);
        assertEquals("upload", node.get("source").asText());
        assertEquals("lrc", node.get("format").asText());
        assertEquals(-300, node.get("offsetMs").asInt(), "校准偏移跨内容替换保留");
        assertEquals(LRC, node.get("lyrics").asText());
    }

    @Test
    @DisplayName("上传 GBK 旧编码回落解码；无 filename 默认 lrc；.txt → plain 免时间轴校验")
    void uploadDecodesGbkAndInfersFormat() throws Exception {
        String gbkLrc = "[00:01.00]中文歌词\n[00:02.00]第二行\n";
        MusicTestExchange e = invokeBytes("POST", "/api/music/tracks/{id}/lyrics/upload", Map.of("id", trackId),
                null, gbkLrc.getBytes("GBK"), "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) e.response()).status());
        assertEquals(gbkLrc, jsonOf(e).get("lyrics").asText());

        MusicTestExchange noName = invokeBytes("POST", "/api/music/tracks/{id}/lyrics/upload",
                Map.of("id", trackId), null, "[00:01.00]无文件名".getBytes(StandardCharsets.UTF_8), "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) noName.response()).status());

        MusicTestExchange txt = invokeBytes("POST", "/api/music/tracks/{id}/lyrics/upload",
                Map.of("id", trackId), "filename=song.txt",
                "纯文本无时间轴".getBytes(StandardCharsets.UTF_8), "u1");
        assertEquals(200, ((MusicTestExchange.CapturedResponse) txt.response()).status());
        assertEquals("plain", jsonOf(txt).get("format").asText());
    }

    @Test
    @DisplayName("上传反例：空体 400 / 超限 413 / 非法扩展名 400 / 路径穿越 422 / 非法 LRC 400 / 非属主 404")
    void uploadRejectsBadInput() throws Exception {
        assertApi(ErrorCode.BAD_REQUEST, "请求体为空", () -> invokeBytes("POST",
                "/api/music/tracks/{id}/lyrics/upload", Map.of("id", trackId), null, new byte[0], "u1"));
        assertApi(ErrorCode.PAYLOAD_TOO_LARGE, "超过上限", () -> invokeBytes("POST",
                "/api/music/tracks/{id}/lyrics/upload", Map.of("id", trackId), null,
                "词".repeat(200_000).getBytes(StandardCharsets.UTF_8), "u1"));
        assertApi(ErrorCode.BAD_REQUEST, ".lrc / .txt", () -> invokeBytes("POST",
                "/api/music/tracks/{id}/lyrics/upload", Map.of("id", trackId),
                "filename=song.srt", LRC.getBytes(StandardCharsets.UTF_8), "u1"));
        assertApi(ErrorCode.VALIDATION, "不能含", () -> invokeBytes("POST",
                "/api/music/tracks/{id}/lyrics/upload", Map.of("id", trackId),
                "filename=../evil.lrc", LRC.getBytes(StandardCharsets.UTF_8), "u1"));
        assertApi(ErrorCode.BAD_REQUEST, "LRC 校验失败", () -> invokeBytes("POST",
                "/api/music/tracks/{id}/lyrics/upload", Map.of("id", trackId),
                "filename=song.lrc", "无时间轴".getBytes(StandardCharsets.UTF_8), "u1"));
        assertApi(ErrorCode.NOT_FOUND, null, () -> invokeBytes("POST",
                "/api/music/tracks/{id}/lyrics/upload", Map.of("id", trackId), null,
                LRC.getBytes(StandardCharsets.UTF_8), "u2"));
    }

    // ---------- 工具 ----------

    private MusicTestExchange invoke(String method, String template, Map<String, String> pathVars,
                                     String query, String body, String userId) throws Exception {
        MusicTestRouter.Route route = router.route(method, template);
        assertNotNull(route, "路由必须注册: " + method + " " + template);
        MusicTestExchange exchange = new MusicTestExchange(method, template, pathVars, query, body);
        exchange.attr(MusicGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private MusicTestExchange invokeBytes(String method, String template, Map<String, String> pathVars,
                                         String query, byte[] body, String userId) throws Exception {
        MusicTestRouter.Route route = router.route(method, template);
        assertNotNull(route, "路由必须注册: " + method + " " + template);
        MusicTestExchange exchange = new MusicTestExchange(method, template, pathVars, query, body);
        exchange.attr(MusicGuard.PRINCIPAL_ATTR,
                new Principal(userId, userId, Set.of(), Set.of(), "test-device"));
        route.handler().handle(exchange);
        return exchange;
    }

    private void assertApi(ErrorCode expected, String messagePart, Callable<?> call) throws Exception {
        ApiException failure = assertThrows(ApiException.class, call::call);
        assertEquals(expected, failure.code(), String.valueOf(failure.getMessage()));
        if (messagePart != null) {
            assertTrue(failure.getMessage().contains(messagePart), failure.getMessage());
        }
    }

    private JsonNode jsonOf(MusicTestExchange e) {
        Object body = ((MusicTestExchange.CapturedResponse) e.response()).body();
        return JSON.valueToTree(body);
    }

    private String body(String format, String content, String lang, Long offsetMs) throws Exception {
        Map<String, Object> m = new LinkedHashMap<>();
        if (format != null) {
            m.put("format", format);
        }
        if (content != null) {
            m.put("content", content);
        }
        if (lang != null) {
            m.put("lang", lang);
        }
        if (offsetMs != null) {
            m.put("offsetMs", offsetMs);
        }
        return JSON.writeValueAsString(m);
    }
}
