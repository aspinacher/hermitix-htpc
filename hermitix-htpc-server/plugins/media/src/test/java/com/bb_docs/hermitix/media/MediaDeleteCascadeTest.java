package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaAudioPrefMapper;
import com.bb_docs.hermitix.media.mapper.MediaAudioTrackMapper;
import com.bb_docs.hermitix.media.mapper.MediaFavoriteMapper;
import com.bb_docs.hermitix.media.mapper.MediaMetadataMapper;
import com.bb_docs.hermitix.media.mapper.MediaSkipMarkMapper;
import com.bb_docs.hermitix.media.mapper.MediaSubtitleMapper;
import com.bb_docs.hermitix.media.mapper.MediaSubtitlePrefMapper;
import com.bb_docs.hermitix.media.mapper.PlaybackMapper;
import com.bb_docs.hermitix.media.mapper.TranscodeMapper;
import com.bb_docs.hermitix.media.model.MediaAudioTrack;
import com.bb_docs.hermitix.media.model.MediaMetadata;
import com.bb_docs.hermitix.media.model.MediaSkipMark;
import com.bb_docs.hermitix.media.model.MediaSubtitle;
import com.bb_docs.hermitix.media.model.PlaybackRecord;
import com.bb_docs.hermitix.media.model.TranscodeTask;
import com.bb_docs.hermitix.media.service.MediaPluginConfig;
import com.bb_docs.hermitix.media.service.MediaTranscodeService;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.sql.Connection;
import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.time.LocalDateTime;
import java.util.Map;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * audit-286 I1-2 修复守护：DELETE /api/media/{id} 级联补齐八表
 * （media_favorite/media_subtitle/media_audio_track/media_audio_pref/media_skip_mark/
 * media_subtitle_pref/playback_record/media_metadata；V12+V1 实证无 FK 无级联）。
 *
 * <p>断言：删条目后八表+media_item 零残留；对照条目不受误伤；非属主非 admin → 403 且零删除；
 * SE-9 转码取消在级联重构后保持生效；purge_object=true 路径存储删除与级联并存。
 * 真实 H2 迁移（V1~V14）+ 生产 mapper XML（MediaPlayerTestFixture 同源）。
 */
class MediaDeleteCascadeTest {

    private MediaPlayerTestFixture fx;
    private MediaTranscodeService transcode;
    private MediaTestRouter router;

    @BeforeEach
    void setUp() {
        fx = MediaPlayerTestFixture.start();
        transcode = new MediaTranscodeService(fx.data, MediaPluginConfig.empty(), fx.storage, null);
        MediaEndpoints.Ctx ctx = new MediaEndpoints.Ctx(fx.data, MediaPluginConfig.empty(), fx.storage,
                null, null, null, null, transcode, fx.auth, null, null, null);
        router = new MediaTestRouter();
        MediaEndpoints.register(router, ctx);
        fx.seedItem("item-1", "u1", 7200);
        fx.seedItem("item-2", "u1", 3600); // 对照条目
        seedEightTables("item-1");
        seedEightTables("item-2");
        TranscodeTask pending = new TranscodeTask();
        pending.setId("task-1");
        pending.setUserId("u1");
        pending.setItemId("item-1");
        pending.setProfile("universal-mp4");
        pending.setStatus(TranscodeTask.PENDING);
        pending.setProgress(0);
        pending.setCreatedAt(LocalDateTime.now());
        fx.data.mapper(TranscodeMapper.class).insert(pending);
    }

    @AfterEach
    void tearDown() {
        if (transcode != null) {
            transcode.close();
        }
        if (fx != null) {
            fx.close();
        }
    }

    /** 八表关联行各一（收藏/字幕/音轨/音轨偏好/跳段/字幕偏好/播放记录/元数据）。 */
    private void seedEightTables(String itemId) {
        fx.data.mapper(MediaFavoriteMapper.class).insert(UUID.randomUUID().toString(), "u1", itemId);
        MediaSubtitle subtitle = new MediaSubtitle();
        subtitle.setId(UUID.randomUUID().toString());
        subtitle.setItemId(itemId);
        subtitle.setUserId("u1");
        subtitle.setObjectKey("subs/" + itemId + ".srt");
        subtitle.setFormat("srt");
        subtitle.setEmbedded(false);
        fx.data.mapper(MediaSubtitleMapper.class).insert(subtitle);
        MediaAudioTrack audioTrack = new MediaAudioTrack();
        audioTrack.setId(UUID.randomUUID().toString());
        audioTrack.setItemId(itemId);
        audioTrack.setTrackIndex(0);
        audioTrack.setSource("manual");
        fx.data.mapper(MediaAudioTrackMapper.class).insert(audioTrack);
        fx.data.mapper(MediaAudioPrefMapper.class).upsert("u1", itemId, audioTrack.getId());
        MediaSkipMark mark = new MediaSkipMark();
        mark.setItemId(itemId);
        mark.setIntroStart(5);
        mark.setIntroEnd(95);
        fx.data.mapper(MediaSkipMarkMapper.class).upsert(mark);
        fx.data.mapper(MediaSubtitlePrefMapper.class).upsert("u1", itemId, subtitle.getId());
        PlaybackRecord playback = new PlaybackRecord();
        playback.setId(UUID.randomUUID().toString());
        playback.setUserId("u1");
        playback.setItemId(itemId);
        playback.setPositionSeconds(60L);
        playback.setDurationSeconds(7200L);
        playback.setLastPlayedAt(LocalDateTime.now());
        fx.data.mapper(PlaybackMapper.class).insert(playback);
        MediaMetadata metadata = new MediaMetadata();
        metadata.setItemId(itemId);
        metadata.setTitleCn("测试条目");
        metadata.setUpdatedAt(LocalDateTime.now());
        fx.data.mapper(MediaMetadataMapper.class).insert(metadata);
    }

    @Test
    @DisplayName("属主删条目 → 200；八表+media_item 零残留；对照条目不受误伤；转码任务已取消")
    void deleteMediaCascadesAllEightTables() throws Exception {
        MediaTestExchange ex = fx.exchange("DELETE", "/api/media/item-1", Map.of("id", "item-1"), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        router.dispatch(ex);
        assertEquals(200, ex.captured().status());
        assertEquals("deleted", fx.json(ex).get("status").asText());

        assertEquals(0, count("media_item", "id", "item-1"), "条目本体已删");
        assertEquals(0, count("media_favorite", "item_id", "item-1"));
        assertEquals(0, count("media_subtitle", "item_id", "item-1"));
        assertEquals(0, count("media_audio_track", "item_id", "item-1"));
        assertEquals(0, count("media_audio_pref", "item_id", "item-1"));
        assertEquals(0, count("media_skip_mark", "item_id", "item-1"));
        assertEquals(0, count("media_subtitle_pref", "item_id", "item-1"));
        assertEquals(0, count("playback_record", "item_id", "item-1"));
        assertEquals(0, count("media_metadata", "item_id", "item-1"));

        // 对照条目：八表行都在（级联只清目标条目，不得误伤）
        assertEquals(1, count("media_favorite", "item_id", "item-2"));
        assertEquals(1, count("media_subtitle", "item_id", "item-2"));
        assertEquals(1, count("media_audio_track", "item_id", "item-2"));
        assertEquals(1, count("media_audio_pref", "item_id", "item-2"));
        assertEquals(1, count("media_skip_mark", "item_id", "item-2"));
        assertEquals(1, count("media_subtitle_pref", "item_id", "item-2"));
        assertEquals(1, count("playback_record", "item_id", "item-2"));
        assertEquals(1, count("media_metadata", "item_id", "item-2"));

        // SE-9：转码取消仍生效（cancelByItem 既有口径：pending/running → failed + 媒体已删原因；行保留）
        TranscodeTask task = fx.data.mapper(TranscodeMapper.class).findById("task-1");
        assertEquals(TranscodeTask.FAILED, task.getStatus());
        assertEquals("媒体已删除，任务取消", task.getErrorMsg());
    }

    @Test
    @DisplayName("非属主非 admin 删条目 → 403 且九项零删除（级联不得被越权触发）")
    void deleteMediaByNonOwnerIs403AndKeepsRows() throws Exception {
        MediaTestExchange ex = fx.exchange("DELETE", "/api/media/item-1", Map.of("id", "item-1"), null, null)
                .withPrincipal(MediaPlayerTestFixture.principal("u2"));
        router.dispatch(ex);
        assertEquals(403, ex.captured().status());
        assertEquals(1, count("media_item", "id", "item-1"));
        assertEquals(1, count("media_favorite", "item_id", "item-1"));
        assertEquals(1, count("media_subtitle", "item_id", "item-1"));
        assertEquals(1, count("media_audio_track", "item_id", "item-1"));
        assertEquals(1, count("media_audio_pref", "item_id", "item-1"));
        assertEquals(1, count("media_skip_mark", "item_id", "item-1"));
        assertEquals(1, count("media_subtitle_pref", "item_id", "item-1"));
        assertEquals(1, count("playback_record", "item_id", "item-1"));
        assertEquals(1, count("media_metadata", "item_id", "item-1"));
    }

    @Test
    @DisplayName("purge_object=true：存储对象删除与级联八表并存（200 purged=true）")
    void deleteMediaWithPurgeRemovesStorageAndCascade() throws Exception {
        fx.seedItem("item-3", "u1", 1800);
        fx.storage.seed("videos/item-3.mp4", "fake-video".getBytes(StandardCharsets.UTF_8));
        seedEightTables("item-3");
        MediaTestExchange ex = fx.exchange("DELETE", "/api/media/item-3", Map.of("id", "item-3"),
                "purge_object=true", null)
                .withPrincipal(MediaPlayerTestFixture.principal("u1"));
        router.dispatch(ex);
        assertEquals(200, ex.captured().status());
        assertEquals(true, fx.json(ex).get("purged").asBoolean());
        assertNull(fx.storage.get("videos/item-3.mp4"), "原对象已删");
        assertEquals(0, count("media_item", "id", "item-3"));
        assertEquals(0, count("media_favorite", "item_id", "item-3"));
        assertEquals(0, count("media_subtitle", "item_id", "item-3"));
        assertEquals(0, count("media_audio_track", "item_id", "item-3"));
        assertEquals(0, count("media_audio_pref", "item_id", "item-3"));
        assertEquals(0, count("media_skip_mark", "item_id", "item-3"));
        assertEquals(0, count("media_subtitle_pref", "item_id", "item-3"));
        assertEquals(0, count("playback_record", "item_id", "item-3"));
        assertEquals(0, count("media_metadata", "item_id", "item-3"));
    }

    /** 原生 JDBC 行数（零残留断言；表/列名为测试常量，非用户输入）。 */
    private int count(String table, String column, String value) throws Exception {
        try (Connection conn = fx.data.dataSource().getConnection();
             PreparedStatement ps = conn.prepareStatement(
                     "SELECT COUNT(*) FROM " + table + " WHERE " + column + " = ?")) {
            ps.setString(1, value);
            try (ResultSet rs = ps.executeQuery()) {
                rs.next();
                return rs.getInt(1);
            }
        }
    }
}
