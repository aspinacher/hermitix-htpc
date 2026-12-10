package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.mapper.MediaMappers;
import com.bb_docs.hermitix.media.model.MediaItem;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * Q-P17b-meta: probe metadata persistence (media_item six columns).
 *
 * <p>Positive: probed duration / resolution / codecs / bitrate are stored.
 * <p>Negative: a null parameter means "do not change" (existing values are kept, never overwritten by null).
 *
 * <p>Note: ASCII-only on purpose (the media module does not pin the compiler encoding).
 */
class MediaProbeMetaMapperTest {

    private MediaH2DataAccess data;

    @BeforeEach
    void setUp() {
        data = MediaH2DataAccess.start();
        data.registerMappers(MediaMappers.all());
        data.assertMappersRegistered(MediaMappers.all());
        data.migrate(List.of(MediaH2DataAccess.MIGRATION_LOCATION), MediaH2DataAccess.HISTORY_TABLE);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private MediaItem insertItem(String id, String objectKey) {
        MediaItem item = new MediaItem();
        item.setId(id);
        item.setObjectKey(objectKey);
        item.setUserId("local");
        data.mapper(MediaItemMapper.class).insert(item);
        return item;
    }

    @Test
    void storesProbedMetadataColumns() {
        insertItem("i1", "movies/a.mkv");
        int updated = data.mapper(MediaItemMapper.class).updateProbeMeta(
                "i1", 120, 3840, 2160, "hevc", "eac3", 45000);
        assertEquals(1, updated, "one row must be updated");
        MediaItem row = data.mapper(MediaItemMapper.class).findById("i1");
        assertEquals(120, row.getDuration());
        assertEquals(3840, row.getWidth());
        assertEquals(2160, row.getHeight());
        assertEquals("hevc", row.getCodecVideo());
        assertEquals("eac3", row.getCodecAudio());
        assertEquals(45000, row.getBitrate());
    }

    @Test
    void nullParametersDoNotOverwriteExistingValues() {
        insertItem("i2", "movies/b.mkv");
        data.mapper(MediaItemMapper.class).updateProbeMeta("i2", 90, 1920, 1080, "h264", "aac", 8000);
        // A later probe that cannot read some fields must keep the stored values.
        data.mapper(MediaItemMapper.class).updateProbeMeta("i2", 95, null, null, null, null, null);
        MediaItem row = data.mapper(MediaItemMapper.class).findById("i2");
        assertEquals(95, row.getDuration(), "known field is refreshed");
        assertEquals(1920, row.getWidth(), "unknown field keeps the old value");
        assertEquals(1080, row.getHeight(), "unknown field keeps the old value");
        assertEquals("h264", row.getCodecVideo(), "unknown field keeps the old value");
        assertEquals("aac", row.getCodecAudio(), "unknown field keeps the old value");
        assertEquals(8000, row.getBitrate(), "unknown field keeps the old value");
    }

    @Test
    void untouchedItemKeepsNullColumns() {
        insertItem("i3", "movies/c.mkv");
        MediaItem row = data.mapper(MediaItemMapper.class).findById("i3");
        assertNull(row.getDuration(), "columns stay null until a probe provides values");
        assertNull(row.getWidth(), "columns stay null until a probe provides values");
        assertNull(row.getBitrate(), "columns stay null until a probe provides values");
    }
}
