package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.mapper.MediaLibraryMapper;
import com.bb_docs.hermitix.media.mapper.MediaMappers;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.MediaLibrary;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/** 第252轮：媒体库删除（审核暴露的缺口）——countByLibrary 非空校验 + delete 真删。 */
class MediaLibraryDeleteTest {

    private MediaH2DataAccess data;

    @BeforeEach
    void setUp() {
        data = MediaH2DataAccess.start();
        data.registerMappers(MediaMappers.all());
        data.migrate(List.of(MediaH2DataAccess.MIGRATION_LOCATION), MediaH2DataAccess.HISTORY_TABLE);
    }

    @AfterEach
    void tearDown() {
        if (data != null) data.close();
    }

    private static MediaLibrary lib(String id) {
        MediaLibrary l = new MediaLibrary();
        l.setId(id);
        l.setUserId("local");
        l.setName("待删库-" + id);
        l.setType("movie");
        l.setCreatedAt(LocalDateTime.now());
        return l;
    }

    private static MediaItem item(String id, String libraryId) {
        MediaItem i = new MediaItem();
        i.setId(id);
        i.setUserId("local");
        i.setLibraryId(libraryId);
        i.setObjectKey("videos/" + id + ".mp4");
        i.setFileSize(1L);
        i.setTitleRaw("t-" + id);
        i.setCreatedAt(LocalDateTime.now());
        return i;
    }

    @Test
    void emptyLibraryCanBeDeleted() {
        MediaLibraryMapper libs = data.mapper(MediaLibraryMapper.class);
        libs.insert(lib("lib-del"));
        assertEquals(0, data.mapper(MediaItemMapper.class).countByLibrary("lib-del"),
                "空库的条目数必须为 0（端点层据此放行删除）");
        assertEquals(1, libs.delete("lib-del"), "删除必须命中一行");
        assertNull(libs.findById("lib-del"), "删除后 findById 必须为 null");
    }

    @Test
    void nonEmptyLibraryIsRefusedByCount() {
        MediaLibraryMapper libs = data.mapper(MediaLibraryMapper.class);
        libs.insert(lib("lib-busy"));
        MediaItemMapper items = data.mapper(MediaItemMapper.class);
        items.insert(item("i-1", "lib-busy"));
        items.insert(item("i-2", "lib-busy"));
        assertEquals(2, items.countByLibrary("lib-busy"),
                "非空库的条目数必须 > 0（端点层据此返回 409）");
    }

    @Test
    void deleteOnlyTargetsTheGivenLibrary() {
        MediaLibraryMapper libs = data.mapper(MediaLibraryMapper.class);
        libs.insert(lib("lib-a"));
        libs.insert(lib("lib-b"));
        libs.delete("lib-a");
        assertNull(libs.findById("lib-a"));
        assertNotNull(libs.findById("lib-b"), "不得波及其他库");
    }
}