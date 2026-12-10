package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.mapper.MediaMappers;
import com.bb_docs.hermitix.media.mapper.MediaMetadataMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.MediaMetadata;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Q-P17b: media_item x media_metadata join —— 同影片（tmdb_id 相同）的版本列表。
 *
 * <p>正例：同 tmdb_id 的多条 -> 全部入列（按 file_size DESC）；
 * <p>反例：不同 tmdb_id -> 隔离；无 metadata -> 空（无分组依据）。
 */
class MediaVersionsMapperTest {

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

    private static MediaItem item(String id, String objectKey, long fileSize) {
        MediaItem item = new MediaItem();
        item.setId(id);
        item.setUserId("local");
        item.setLibraryId("lib-1");
        item.setObjectKey(objectKey);
        item.setFileSize(fileSize);
        item.setTitleRaw("title-" + id);
        item.setCreatedAt(LocalDateTime.now());
        return item;
    }

    private static MediaMetadata meta(String itemId, Long tmdbId) {
        MediaMetadata meta = new MediaMetadata();
        meta.setItemId(itemId);
        meta.setTmdbId(tmdbId);
        meta.setUpdatedAt(LocalDateTime.now());
        return meta;
    }

    @Test
    void sameTmdbIdItemsAreAllListed() {
        MediaItemMapper items = data.mapper(MediaItemMapper.class);
        MediaMetadataMapper metas = data.mapper(MediaMetadataMapper.class);
        items.insert(item("v-4k", "movies/a-4k.mkv", 4_000L));
        items.insert(item("v-720", "movies/a-720.mp4", 700L));
        items.insert(item("other", "movies/b.mp4", 900L));
        metas.insert(meta("v-4k", 42L));
        metas.insert(meta("v-720", 42L));
        metas.insert(meta("other", 77L));

        List<MediaItem> versions = items.listByTmdbId(42L);
        assertEquals(2, versions.size(), "同 tmdb_id 的两条应全部入列");
        assertEquals("v-4k", versions.get(0).getId(), "应按 file_size DESC 排序");
        assertEquals("v-720", versions.get(1).getId());
    }

    @Test
    void otherTmdbIdIsIsolated() {
        MediaItemMapper items = data.mapper(MediaItemMapper.class);
        MediaMetadataMapper metas = data.mapper(MediaMetadataMapper.class);
        items.insert(item("v-1", "movies/a.mkv", 100L));
        items.insert(item("v-2", "movies/b.mkv", 200L));
        metas.insert(meta("v-1", 42L));
        metas.insert(meta("v-2", 99L));
        assertEquals(1, items.listByTmdbId(42L).size(), "不同 tmdb_id 必须隔离");
    }

    @Test
    void itemsWithoutMetadataAreNotListed() {
        MediaItemMapper items = data.mapper(MediaItemMapper.class);
        items.insert(item("v-none", "movies/none.mp4", 100L));
        assertTrue(items.listByTmdbId(42L).isEmpty(), "无 metadata 的条目不入版本列表（无分组依据）");
    }
}
