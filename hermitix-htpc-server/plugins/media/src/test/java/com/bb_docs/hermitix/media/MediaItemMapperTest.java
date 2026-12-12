package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.mapper.MediaMappers;
import com.bb_docs.hermitix.media.model.MediaItem;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

/** media_item mapper 的真实 XML CRUD / 判重（H2 + MyBatis）。 */
class MediaItemMapperTest {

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

    private static MediaItem sample(String id, String objectKey) {
        MediaItem item = new MediaItem();
        item.setId(id);
        item.setUserId("local");
        item.setLibraryId("lib-1");
        item.setObjectKey(objectKey);
        item.setFileSize(1024L);
        item.setTitleRaw("title-" + id);
        item.setCreatedAt(LocalDateTime.now());
        return item;
    }

    @Test
    void insertThenFindById() {
        MediaItemMapper mapper = data.mapper(MediaItemMapper.class);
        assertEquals(1, mapper.insert(sample("id-1", "videos/a.mp4")));

        MediaItem found = mapper.findById("id-1");
        assertNotNull(found, "insert 后 findById 必须命中");
        assertEquals("id-1", found.getId());
        assertEquals("videos/a.mp4", found.getObjectKey());
        assertEquals(1024L, found.getFileSize());
        assertEquals("lib-1", found.getLibraryId());
        assertEquals("local", found.getUserId());
        assertEquals("title-id-1", found.getTitleRaw());
    }

    @Test
    void updateLibraryMovesItemBetweenLibraries() {
        MediaItemMapper mapper = data.mapper(MediaItemMapper.class);
        mapper.insert(sample("id-a", "videos/a.mp4"));
        // ㊿+25轮：库归属分配（网页版上传后入库；updateLibrary 改 library_id）。
        assertEquals(1, mapper.updateLibrary("id-a", "lib-2"), "updateLibrary 应影响 1 行");
        assertEquals("lib-2", mapper.findById("id-a").getLibraryId(), "归属应更新为新库");
        assertEquals(1, mapper.listByLibrary("lib-2", 10, 0).size(), "新库列表应含该条目");
        assertEquals(0, mapper.listByLibrary("lib-1", 10, 0).size(), "旧库列表不应再含该条目");
    }

    @Test
    void findByObjectKeyDetectsExistingRow() {
        MediaItemMapper mapper = data.mapper(MediaItemMapper.class);
        mapper.insert(sample("id-2", "videos/b.mp4"));

        MediaItem found = mapper.findByObjectKey("videos/b.mp4");
        assertNotNull(found, "findByObjectKey 必须命中已存在行");
        assertEquals("id-2", found.getId());
        assertNull(mapper.findByObjectKey("videos/missing.mp4"), "未登记的 object_key 必须返回 null");
    }

    @Test
    void duplicateObjectKeyIsRejected() {
        MediaItemMapper mapper = data.mapper(MediaItemMapper.class);
        mapper.insert(sample("id-3", "videos/c.mp4"));
        assertThrows(RuntimeException.class, () -> mapper.insert(sample("id-4", "videos/c.mp4")),
                "object_key 唯一约束必须阻止重复插入");
        assertEquals(1, mapper.count());
    }

    @Test
    void countReflectsInserts() {
        MediaItemMapper mapper = data.mapper(MediaItemMapper.class);
        assertEquals(0, mapper.count());
        mapper.insert(sample("id-5", "videos/d.mp4"));
        mapper.insert(sample("id-6", "videos/e.mp4"));
        assertEquals(2, mapper.count());
        assertEquals(2, mapper.countByLibrary("lib-1"));
        assertEquals(0, mapper.countByLibrary("other-lib"));
    }
}
