package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.service.MediaPluginConfig;
import com.bb_docs.hermitix.media.service.MediaScanService;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import software.amazon.awssdk.services.s3.model.S3Object;

import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;

/**
 * 库扫描幂等（H2 + 真实 mapper XML + 内存 KeyLister 替身；不连 S3）。
 */
class MediaScanServiceTest {

    private MediaH2DataAccess data;

    @BeforeEach
    void setUp() {
        data = MediaH2DataAccess.start();
        data.registerMappers(com.bb_docs.hermitix.media.mapper.MediaMappers.all());
        data.assertMappersRegistered(com.bb_docs.hermitix.media.mapper.MediaMappers.all());
        data.migrate(List.of(MediaH2DataAccess.MIGRATION_LOCATION), MediaH2DataAccess.HISTORY_TABLE);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    private static S3Object object(String key, long size) {
        return S3Object.builder().key(key).size(size).build();
    }

    private static MediaScanService scanner(MediaH2DataAccess access, List<S3Object> objects) {
        MediaScanService.KeyLister lister = (prefix, limit) -> objects;
        return new MediaScanService(MediaPluginConfig.empty(), access, lister);
    }

    @Test
    void firstScanAddsOnlyVideoObjects() {
        List<S3Object> objects = List.of(
                object("videos/movie.mp4", 100),
                object("videos/clip.mkv", 200),
                object("videos/cover.jpg", 50),
                object("videos/thumbs/poster.jpg", 10));

        MediaScanService.Result result = scanner(data, objects).scan("lib-1", null, 100, "local");

        assertEquals(4, result.scanned());
        assertEquals(2, result.added());
        assertEquals(0, result.refreshed());
        assertEquals(2, result.skipped());
        assertEquals(2, data.mapper(MediaItemMapper.class).count());
    }

    @Test
    void repeatedScanIsIdempotent() {
        List<S3Object> objects = List.of(object("videos/movie.mp4", 100), object("videos/clip.mkv", 200));
        MediaScanService scan = scanner(data, objects);

        MediaScanService.Result first = scan.scan("lib-1", null, 100, "local");
        assertEquals(2, first.added());

        MediaScanService.Result second = scan.scan("lib-1", null, 100, "local");
        assertEquals(0, second.added(), "重复扫描不得新增");
        assertEquals(0, second.refreshed(), "信息齐全的行不得刷新");
        assertEquals(2, data.mapper(MediaItemMapper.class).count(), "重复扫描不得重复入库");
    }

    @Test
    void changedObjectSizeTriggersRefreshOnly() {
        List<S3Object> objects = new ArrayList<>();
        objects.add(object("videos/movie.mp4", 100));
        MediaScanService scan = scanner(data, objects);
        scan.scan("lib-1", null, 100, "local");

        objects.set(0, object("videos/movie.mp4", 999));
        MediaScanService.Result second = scan.scan("lib-1", null, 100, "local");
        assertEquals(0, second.added());
        assertEquals(1, second.refreshed(), "对象大小变化应刷新而非新增");

        MediaItem row = data.mapper(MediaItemMapper.class).findByObjectKey("videos/movie.mp4");
        assertNotNull(row);
        assertEquals(999L, row.getFileSize());
        assertEquals(1, data.mapper(MediaItemMapper.class).count());
    }
}
