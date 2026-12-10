package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaMappers;
import com.bb_docs.hermitix.media.mapper.MediaProbeCacheMapper;
import com.bb_docs.hermitix.media.model.MediaProbeCache;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * Q-P17c-C1: cross-process probe cache rows (media_probe_cache).
 *
 * <p>Positive: upsert then read back; Negative: expired rows are removed, absent key reads null.
 *
 * <p>Note: ASCII-only on purpose (the media module does not pin the compiler encoding).
 */
class MediaProbeCacheMapperTest {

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

    @Test
    void upsertThenReadBack() {
        long expiresAt = System.currentTimeMillis() + 60_000L;
        int written = data.mapper(MediaProbeCacheMapper.class).upsert("movies/a.mkv", "{\"chapters\":[]}", expiresAt);
        assertEquals(1, written, "one row must be written");
        MediaProbeCache row = data.mapper(MediaProbeCacheMapper.class).findByKey("movies/a.mkv");
        assertNotNull(row, "row must exist");
        assertEquals("{\"chapters\":[]}", row.getPayload());
        assertEquals(expiresAt, row.getExpiresAt().longValue());
    }

    @Test
    void upsertReplacesExistingRow() {
        MediaProbeCacheMapper mapper = data.mapper(MediaProbeCacheMapper.class);
        mapper.upsert("movies/b.mkv", "first", System.currentTimeMillis() + 60_000L);
        mapper.upsert("movies/b.mkv", "second", System.currentTimeMillis() + 60_000L);
        MediaProbeCache row = mapper.findByKey("movies/b.mkv");
        assertNotNull(row, "row must exist");
        assertEquals("second", row.getPayload(), "second upsert must win");
    }

    @Test
    void expiredRowsAreRemovedAndAbsentKeyIsNull() {
        MediaProbeCacheMapper mapper = data.mapper(MediaProbeCacheMapper.class);
        mapper.upsert("movies/old.mkv", "stale", System.currentTimeMillis() - 1_000L);
        mapper.upsert("movies/new.mkv", "fresh", System.currentTimeMillis() + 60_000L);
        int deleted = mapper.deleteExpired(System.currentTimeMillis());
        assertEquals(1, deleted, "only the expired row is removed");
        assertNull(mapper.findByKey("movies/old.mkv"), "expired row is gone");
        assertNotNull(mapper.findByKey("movies/new.mkv"), "fresh row stays");
        assertNull(mapper.findByKey("movies/missing.mkv"), "absent key reads null");
    }
}
