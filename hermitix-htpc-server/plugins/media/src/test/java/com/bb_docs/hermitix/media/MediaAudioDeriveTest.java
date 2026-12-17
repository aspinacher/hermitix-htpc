package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaAudioPrefMapper;
import com.bb_docs.hermitix.media.mapper.MediaAudioTrackMapper;
import com.bb_docs.hermitix.media.mapper.TranscodeMapper;
import com.bb_docs.hermitix.media.model.MediaAudioTrack;
import com.bb_docs.hermitix.media.model.TranscodeTask;
import com.bb_docs.hermitix.media.service.MediaPluginConfig;
import com.bb_docs.hermitix.media.service.MediaTranscodeService;
import com.bb_docs.hermitix.media.service.TranscodeProfileService;
import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.LocalDateTime;
import java.util.Comparator;
import java.util.Map;
import java.util.stream.Stream;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 媒体域声道切换·路径A（转码派生单音轨产物）端到端（H2 真实 mapper + 内存存储替身 + 测试路由）：
 *
 * <ul>
 *   <li>transcode_task.audio_track_index：mapper 往返 / submit 校验（负数、非 hls → IAE）/ 落库；</li>
 *   <li>POST /api/transcode：audio_track_index 可选参校验（400）+ 201 回显；GET /api/transcode/{id} 回显；</li>
 *   <li>POST /api/media/{id}/play：用户偏好音轨 → proxy_url 指向派生产物（?profile=P&audio=N + 标签字段）；
 *       无偏好/偏好无序号 → 通用回落不选派生产物（派生产物只服务对应偏好）；</li>
 *   <li>GET /api/media/{id}/stream：audio 变体前缀读取 + m3u8 分片改写携带 audio/token + 分片字节中转；</li>
 *   <li>回归：无 audio 参数的普通转码代理行为逐字不变。</li>
 * </ul>
 */
class MediaAudioDeriveTest {

    private MediaPlayerTestFixture fx;
    private Path tempWorkdir;
    private MediaTranscodeService transcode;
    private MediaTestRouter router;

    @BeforeEach
    void setUp() throws Exception {
        fx = MediaPlayerTestFixture.start();
        tempWorkdir = Files.createTempDirectory("media-audio-derive");
        MediaPluginConfig cfg = MediaPluginConfig.of(Map.of("transcode.workdir", tempWorkdir.toString()));
        TranscodeProfileService profiles = new TranscodeProfileService(fx.data);
        transcode = new MediaTranscodeService(fx.data, cfg, fx.storage, profiles);
        MediaEndpoints.Ctx ctx = new MediaEndpoints.Ctx(fx.data, cfg, fx.storage, profiles,
                null, null, null, transcode, fx.auth, null, null, null);
        router = new MediaTestRouter();
        MediaPlayerFeatures.register(router, ctx);
        MediaEndpoints.register(router, ctx);
    }

    @AfterEach
    void tearDown() throws Exception {
        if (transcode != null) {
            transcode.close();
        }
        if (tempWorkdir != null && Files.exists(tempWorkdir)) {
            try (Stream<Path> walk = Files.walk(tempWorkdir)) {
                walk.sorted(Comparator.reverseOrder()).forEach(p -> {
                    try { Files.deleteIfExists(p); } catch (Exception ignored) { }
                });
            }
        }
        if (fx != null) {
            fx.close();
        }
    }

    // ---------------------------------------------------------------- 助手

    private MediaTestExchange call(String method, String path, Map<String, String> pathVars,
            String query, String bodyJson, String userId) throws Exception {
        MediaTestExchange ex = fx.exchange(method, path, pathVars, query, bodyJson)
                .withPrincipal(MediaPlayerTestFixture.principal(userId));
        router.dispatch(ex);
        return ex;
    }

    private MediaTestExchange call(String method, String path, String query, String bodyJson, String userId)
            throws Exception {
        return call(method, path, null, query, bodyJson, userId);
    }

    private String addTrack(String id, String itemId, Integer trackIndex, String label) {
        MediaAudioTrack track = new MediaAudioTrack();
        track.setId(id);
        track.setItemId(itemId);
        track.setTrackIndex(trackIndex);
        track.setLabel(label);
        fx.data.mapper(MediaAudioTrackMapper.class).insert(track);
        return id;
    }

    private TranscodeTask task(String id, String itemId, String profile, Integer audioIndex,
            String status, String outputKey) {
        TranscodeTask t = new TranscodeTask();
        t.setId(id);
        t.setUserId("u1");
        t.setItemId(itemId);
        t.setProfile(profile);
        t.setAudioTrackIndex(audioIndex);
        t.setStatus(status);
        t.setProgress(TranscodeTask.DONE.equals(status) ? 100 : 0);
        t.setOutputKey(outputKey);
        t.setCreatedAt(LocalDateTime.now());
        fx.data.mapper(TranscodeMapper.class).insert(t);
        // output_key/error_msg/finished_at 不在 INSERT 列内（生产形态：worker 完成后经 updateResult 回写）；
        // 测试造「已完成任务」必须补一次 updateResult，否则 outputKey 丢失、play 的 m3u8 判定看不到产物。
        fx.data.mapper(TranscodeMapper.class).updateResult(t);
        return t;
    }

    private static final String M3U8 = "#EXTM3U\n#EXT-X-VERSION:3\n#EXTINF:6.0,\nseg_000.ts\n#EXTINF:6.0,\nseg_001.ts\n#EXT-X-ENDLIST\n";

    // ---------------------------------------------------------------- mapper / service 层

    @Test
    @DisplayName("mapper 往返：audio_track_index 落库可读；null 保持 null（V14 列）")
    void mapperRoundTripPersistsAudioTrackIndex() {
        task("tk-a1", "item-rt", "hls_720", 2, TranscodeTask.PENDING, null);
        task("tk-a0", "item-rt", "hls_720", null, TranscodeTask.PENDING, null);
        TranscodeMapper mapper = fx.data.mapper(TranscodeMapper.class);
        assertEquals(Integer.valueOf(2), mapper.findById("tk-a1").getAudioTrackIndex());
        assertNull(mapper.findById("tk-a0").getAudioTrackIndex(), "普通转码任务列保持 null");
    }

    @Test
    @DisplayName("submit 校验：负序号 / 非 hls profile → IllegalArgumentException（先于落库与投递）")
    void submitRejectsNegativeIndexAndNonHlsProfile() {
        assertThrows(IllegalArgumentException.class,
                () -> transcode.submit("u1", "item-x", "hls_720", -1),
                "负序号必须拒绝");
        assertThrows(IllegalArgumentException.class,
                () -> transcode.submit("u1", "item-x", "thumb", 0),
                "frames 类型无播放消费路径，必须拒绝音轨派生");
        assertThrows(IllegalArgumentException.class,
                () -> transcode.submit("u1", "item-x", "faststart", 1),
                "mp4 类型暂无派生产物消费路径（stream 只服务 m3u8），必须拒绝");
    }

    @Test
    @DisplayName("submit 正例：hls + 序号 → 任务落库带 audio_track_index（不可变列，异步结果不影响断言）")
    void submitWithAudioPersistsTaskRow() {
        TranscodeTask t = transcode.submit("u1", "item-derive-1", "hls_720", 1);
        assertEquals("hls_720", t.getProfile());
        assertEquals(Integer.valueOf(1), t.getAudioTrackIndex());
        assertEquals(TranscodeTask.PENDING, t.getStatus());
        TranscodeTask row = fx.data.mapper(TranscodeMapper.class).findById(t.getId());
        assertEquals(Integer.valueOf(1), row.getAudioTrackIndex(), "audio_track_index 必须随 insert 落库");
    }

    // ---------------------------------------------------------------- POST /api/transcode

    @Test
    @DisplayName("submitTranscode 校验：负数/非整数/非 hls → 400；条目缺失 → 404；profile 缺失 → 404")
    void submitTranscodeEndpointValidatesAudioTrackIndex() throws Exception {
        fx.seedItem("item-1", "u1", 7200);
        MediaTestExchange negative = call("POST", "/api/transcode", null,
                "{\"item_id\":\"item-1\",\"profile\":\"hls_720\",\"audio_track_index\":-1}", "u1");
        assertEquals(400, negative.captured().status(), "负序号 400: " + negative.captured().bodyText());
        MediaTestExchange badType = call("POST", "/api/transcode", null,
                "{\"item_id\":\"item-1\",\"profile\":\"hls_720\",\"audio_track_index\":\"abc\"}", "u1");
        assertEquals(400, badType.captured().status());
        MediaTestExchange frames = call("POST", "/api/transcode", null,
                "{\"item_id\":\"item-1\",\"profile\":\"thumb\",\"audio_track_index\":0}", "u1");
        assertEquals(400, frames.captured().status(), "frames profile 音轨派生 400");
        MediaTestExchange noItem = call("POST", "/api/transcode", null,
                "{\"item_id\":\"no-such\",\"profile\":\"hls_720\",\"audio_track_index\":0}", "u1");
        assertEquals(404, noItem.captured().status());
        MediaTestExchange noProfile = call("POST", "/api/transcode", null,
                "{\"item_id\":\"item-1\",\"profile\":\"no-such\",\"audio_track_index\":0}", "u1");
        assertEquals(404, noProfile.captured().status());
    }

    @Test
    @DisplayName("submitTranscode 正例：201 回显 audio_track_index；任务状态查询同口径")
    void submitTranscodeEndpointReturnsAudioTrackIndex() throws Exception {
        fx.seedItem("item-1", "u1", 7200);
        MediaTestExchange ok = call("POST", "/api/transcode", null,
                "{\"item_id\":\"item-1\",\"profile\":\"hls_720\",\"audio_track_index\":1}", "u1");
        assertEquals(201, ok.captured().status(), "201: " + ok.captured().bodyText());
        JsonNode body = fx.json(ok);
        assertEquals("hls_720", body.get("profile").asText());
        assertEquals("pending", body.get("status").asText());
        assertEquals(1, body.get("audio_track_index").asInt());
        // 状态端点回显（直接落库任务，避开异步竞态）
        task("tk-status", "item-1", "hls_720", 2, TranscodeTask.RUNNING, null);
        MediaTestExchange status = call("GET", "/api/transcode/tk-status", null, null, "u1");
        assertEquals(200, status.captured().status());
        assertEquals(2, fx.json(status).get("audio_track_index").asInt());
    }

    // ---------------------------------------------------------------- POST /api/media/{id}/play

    @Test
    @DisplayName("play 偏好命中：proxy_url 指向派生产物（profile+audio），回显序号与标签；普通任务不得抢位")
    void playPrefPointsToDerivedArtifact() throws Exception {
        fx.seedItem("item-1", "u1", 7200);
        addTrack("trk-1", "item-1", 1, "英配");
        fx.data.mapper(MediaAudioPrefMapper.class).upsert("u1", "item-1", "trk-1");
        // 普通转码任务在前（created_at 同刻，findByItem DESC 序下也不得被选中——偏好只认派生产物）
        task("tk-plain", "item-1", "hls_1080", null, TranscodeTask.DONE,
                "transcode/item-1/hls_1080/master.m3u8");
        task("tk-derived", "item-1", "hls_720", 1, TranscodeTask.DONE,
                "transcode/item-1/hls_720@a1/master.m3u8");
        MediaTestExchange ex = call("POST", "/api/media/item-1/play", Map.of("id", "item-1"),
                null, null, "u1");
        assertEquals(200, ex.captured().status());
        JsonNode body = fx.json(ex);
        assertEquals("/api/media/item-1/stream?profile=hls_720&audio=1", body.get("proxy_url").asText());
        assertTrue(body.get("transcode_available").asBoolean());
        assertEquals("hls_720", body.get("transcode_profile").asText());
        assertEquals(1, body.get("audio_track_index").asInt());
        assertEquals("英配", body.get("audio_track_label").asText());
    }

    @Test
    @DisplayName("play 无偏好：通用回落跳过派生产物（只选普通 m3u8 任务）；无普通任务则不带转码字段")
    void playWithoutPrefSkipsDerivedArtifacts() throws Exception {
        fx.seedItem("item-1", "u1", 7200);
        addTrack("trk-1", "item-1", 1, "英配");
        task("tk-derived", "item-1", "hls_720", 1, TranscodeTask.DONE,
                "transcode/item-1/hls_720@a1/master.m3u8");
        // 仅有派生产物、无偏好 → 不指向任何转码产物（派生产物只服务对应偏好）
        MediaTestExchange derivedOnly = call("POST", "/api/media/item-1/play", Map.of("id", "item-1"),
                null, null, "u1");
        assertEquals("/api/media/item-1/stream", fx.json(derivedOnly).get("proxy_url").asText());
        assertFalse(fx.json(derivedOnly).has("transcode_available"));
        // 加入普通任务 → 通用回落恢复既有行为
        task("tk-plain", "item-1", "hls_1080", null, TranscodeTask.DONE,
                "transcode/item-1/hls_1080/master.m3u8");
        MediaTestExchange withPlain = call("POST", "/api/media/item-1/play", Map.of("id", "item-1"),
                null, null, "u2");
        assertEquals("/api/media/item-1/stream?profile=hls_1080", fx.json(withPlain).get("proxy_url").asText());
        assertFalse(fx.json(withPlain).has("audio_track_index"), "普通回落不得带音轨字段");
    }

    @Test
    @DisplayName("play 偏好诚实降级：音轨无序号 / 派生产物未就绪 → 不指向转码产物")
    void playPrefWithoutIndexOrArtifactHonestFallback() throws Exception {
        fx.seedItem("item-1", "u1", 7200);
        // ① 偏好音轨未登记轨道序号（track_index null）→ 无法派生 → 回落
        addTrack("trk-noidx", "item-1", null, "无序号轨");
        fx.data.mapper(MediaAudioPrefMapper.class).upsert("u1", "item-1", "trk-noidx");
        task("tk-derived", "item-1", "hls_720", 1, TranscodeTask.DONE,
                "transcode/item-1/hls_720@a1/master.m3u8");
        MediaTestExchange noIdx = call("POST", "/api/media/item-1/play", Map.of("id", "item-1"),
                null, null, "u1");
        assertEquals("/api/media/item-1/stream", fx.json(noIdx).get("proxy_url").asText());
        assertFalse(fx.json(noIdx).has("transcode_available"));
        // ② 偏好有序号但派生产物未就绪 → 回落
        fx.data.mapper(MediaAudioPrefMapper.class).delete("u1", "item-1");
        // 序号 2 无对应派生产物（①的 tk-derived 是序号 1）——「偏好有序号但产物未就绪」不得误指他轨产物
        addTrack("trk-idx2", "item-1", 2, "待派生轨");
        fx.data.mapper(MediaAudioPrefMapper.class).upsert("u1", "item-1", "trk-idx2");
        MediaTestExchange noArtifact = call("POST", "/api/media/item-1/play", Map.of("id", "item-1"),
                null, null, "u1");
        assertEquals("/api/media/item-1/stream", fx.json(noArtifact).get("proxy_url").asText());
        assertFalse(fx.json(noArtifact).has("transcode_available"));
        // ③ 其他用户的偏好不得串扰（u2 无偏好 → 回落）
        MediaTestExchange otherUser = call("POST", "/api/media/item-1/play", Map.of("id", "item-1"),
                null, null, "u2");
        assertEquals("/api/media/item-1/stream", fx.json(otherUser).get("proxy_url").asText());
    }

    // ---------------------------------------------------------------- GET /api/media/{id}/stream

    @Test
    @DisplayName("stream 派生变体：m3u8 改写携带 audio/token，分片按派生前缀中转")
    void streamServesDerivedArtifactWithRewrite() throws Exception {
        fx.seedItem("item-1", "u1", 7200);
        task("tk-derived", "item-1", "hls_720", 1, TranscodeTask.DONE,
                "transcode/item-1/hls_720@a1/master.m3u8");
        fx.storage.seed("transcode/item-1/hls_720@a1/master.m3u8", M3U8.getBytes(StandardCharsets.UTF_8));
        fx.storage.seed("transcode/item-1/hls_720@a1/seg_000.ts", new byte[]{1, 2, 3});
        MediaTestExchange m3u8 = call("GET", "/api/media/item-1/stream",
                "profile=hls_720&audio=1&token=tok123", null, "u1");
        assertEquals(200, m3u8.captured().status(), "派生 m3u8 必须可读: " + m3u8.captured().bodyText());
        String text = m3u8.captured().bodyText();
        assertTrue(text.contains("/api/media/item-1/stream?profile=hls_720&audio=1&seg=seg_000.ts&token=tok123"),
                "分片 URI 必须携带 audio 与 token（hls.js 分片 fetch 无 Authorization 头）: " + text);
        assertTrue(text.contains("#EXT-X-ENDLIST"), "# 行原样保留");
        MediaTestExchange seg = call("GET", "/api/media/item-1/stream",
                "profile=hls_720&audio=1&seg=seg_000.ts", null, "u1");
        assertEquals(200, seg.captured().status());
        assertEquals("video/mp2t", seg.captured().contentType());
        assertEquals(3, seg.captured().bodyBytes().length);
    }

    @Test
    @DisplayName("stream 回归：无 audio 参数的普通转码代理行为不变；派生产物缺失 → 404；audio 非法 → 400")
    void streamPlainRegressionAndValidation() throws Exception {
        fx.seedItem("item-1", "u1", 7200);
        fx.storage.seed("transcode/item-1/hls_1080/master.m3u8", M3U8.getBytes(StandardCharsets.UTF_8));
        MediaTestExchange plain = call("GET", "/api/media/item-1/stream",
                "profile=hls_1080", null, "u1");
        assertEquals(200, plain.captured().status());
        String text = plain.captured().bodyText();
        assertTrue(text.contains("/api/media/item-1/stream?profile=hls_1080&seg=seg_000.ts"),
                "普通变体分片 URI 不得带 audio: " + text);
        assertFalse(text.contains("&audio="));
        assertFalse(text.contains("&token="), "请求无 token 时不得凭空编造");
        // 派生产物缺失（worker 未完成/已清理）→ 404
        MediaTestExchange missing = call("GET", "/api/media/item-1/stream",
                "profile=hls_720&audio=1", null, "u1");
        assertEquals(404, missing.captured().status());
        // audio 非法 → 400（不得静默忽略）
        MediaTestExchange badAudio = call("GET", "/api/media/item-1/stream",
                "profile=hls_720&audio=abc", null, "u1");
        assertEquals(400, badAudio.captured().status());
        MediaTestExchange negativeAudio = call("GET", "/api/media/item-1/stream",
                "profile=hls_720&audio=-1", null, "u1");
        assertEquals(400, negativeAudio.captured().status());
    }
}
