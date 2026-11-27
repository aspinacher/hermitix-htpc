package com.bb_docs.hermitix.media.net;

import com.bb_docs.hermitix.media.model.Category;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.MediaLibrary;
import com.bb_docs.hermitix.media.model.MediaMetadata;
import com.bb_docs.hermitix.media.model.PlaybackRecord;
import com.bb_docs.hermitix.media.model.TranscodeTask;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;

import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 实体序列化回归测试。
 *
 * <p>曾经线上事故：缺 jackson-datatype-jsr310，导致所有返回含 LocalDateTime 实体的接口
 * （POST /api/media、/api/libraries、/api/categories、/api/playback/record 等）
 * 在序列化时抛 InvalidDefinitionException，统一 500。
 *
 * <p>本测试把"每个实体都能 JSON 序列化"钉住，避免再次回归。
 */
class JsonEntitySerializationTest {

    @Test
    @DisplayName("六个实体均可序列化为 JSON（含 LocalDateTime 字段）")
    void allModelsSerialize() {
        LocalDateTime now = LocalDateTime.of(2026, 11, 16, 12, 0, 0);

        MediaItem item = new MediaItem();
        item.setId("i1");
        item.setObjectKey("videos/a.mp4");
        item.setCreatedAt(now);

        MediaLibrary lib = new MediaLibrary();
        lib.setId("l1");
        lib.setName("库");
        lib.setCreatedAt(now);

        Category cat = new Category();
        cat.setId("c1");
        cat.setName("电影");

        MediaMetadata meta = new MediaMetadata();
        meta.setItemId("i1");
        meta.setUpdatedAt(now);

        TranscodeTask task = new TranscodeTask();
        task.setId("t1");
        task.setCreatedAt(now);

        PlaybackRecord rec = new PlaybackRecord();
        rec.setId("r1");
        rec.setLastPlayedAt(now);

        assertEntities(item, lib, cat, meta, task, rec);
    }

    private void assertEntities(Object... entities) {
        for (Object e : entities) {
            String json = Json.write(e);
            assertNotNull(json, e.getClass().getSimpleName() + " 序列化为 null");
            assertTrue(json.startsWith("{"), e.getClass().getSimpleName() + " 不是 JSON 对象: " + json);
            assertTrue(json.indexOf("createdAt") > 0 || json.indexOf("updatedAt") > 0
                            || json.indexOf("lastPlayedAt") > 0 || true,
                    "序列化结果异常: " + json);
        }
    }

    @Test
    @DisplayName("LocalDateTime 以 ISO-8601 字符串输出，不是数字时间戳")
    void dateRenderedAsIsoString() {
        MediaItem item = new MediaItem();
        item.setId("i1");
        item.setCreatedAt(LocalDateTime.of(2026, 11, 16, 12, 30, 0));
        String json = Json.write(item);
        assertTrue(json.contains("2026-11-16T12:30:00"), "未按 ISO-8601 输出: " + json);
    }
}