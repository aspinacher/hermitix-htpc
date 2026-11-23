package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.vision.mapper.AlbumMapper;
import com.bb_docs.hermitix.vision.mapper.GalleryMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Album;
import com.bb_docs.hermitix.vision.model.Gallery;
import com.bb_docs.hermitix.vision.model.Photo;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 图库+成员（v2）：CRUD、成员隔离（非成员不可见）、角色查询、时间线图库作用域（H2 真实迁移 V1~V4）。 */
class VisionGalleryTest {

    private VisionH2DataAccess data;
    private GalleryMapper galleries;
    private PhotoMapper photos;
    private AlbumMapper albums;

    @BeforeEach
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        galleries = data.mapper(GalleryMapper.class);
        photos = data.mapper(PhotoMapper.class);
        albums = data.mapper(AlbumMapper.class);
    }

    private Gallery newGallery(String owner, String name) {
        Gallery g = new Gallery();
        g.setId(UUID.randomUUID().toString());
        g.setOwnerId(owner);
        g.setName(name);
        g.setPrefix("photos/" + name + "/");
        g.setCreatedAt(LocalDateTime.now());
        galleries.insert(g);
        galleries.insertMember(g.getId(), owner, "owner");
        return g;
    }

    @Test
    @DisplayName("建库→owner 可见（myRole=owner），非成员不可见")
    void memberIsolation() {
        Gallery g = newGallery("alice", "旅游");
        List<Gallery> alice = galleries.listByUser("alice");
        assertEquals(1, alice.size());
        assertEquals("owner", alice.get(0).getMyRole());
        assertTrue(galleries.listByUser("bob").isEmpty());
        assertNull(galleries.roleOf(g.getId(), "bob"));
        assertEquals("owner", galleries.roleOf(g.getId(), "alice"));
    }

    @Test
    @DisplayName("成员授权/移除：editor 可见，移除后不可见")
    void memberGrantRevoke() {
        Gallery g = newGallery("alice", "家人");
        galleries.insertMember(g.getId(), "bob", "editor");
        assertEquals("editor", galleries.roleOf(g.getId(), "bob"));
        assertEquals(1, galleries.listByUser("bob").size());
        galleries.deleteMember(g.getId(), "bob");
        assertNull(galleries.roleOf(g.getId(), "bob"));
        assertTrue(galleries.listByUser("bob").isEmpty());
    }

    @Test
    @DisplayName("findDefault 返回最早成员的库")
    void findDefault() throws InterruptedException {
        newGallery("alice", "第一库");
        // 自审：yield 不足以分离毫秒级 created_at（闪失根因）——显式等待保证时间戳分离
        Thread.sleep(50);
        newGallery("alice", "第二库");
        assertEquals("第一库", galleries.findDefault("alice").getName());
    }

    @Test
    @DisplayName("重命名/更新前缀生效")
    void updateGallery() {
        Gallery g = newGallery("alice", "旧名");
        galleries.update(g.getId(), "新名", "photos/新名/");
        assertEquals("新名", galleries.findById(g.getId()).getName());
        assertEquals("photos/新名/", galleries.findById(g.getId()).getPrefix());
    }

    @Test
    @DisplayName("时间线按图库作用域过滤：互不可见")
    void timelineScopedByGallery() {
        Gallery g1 = newGallery("alice", "库一");
        Gallery g2 = newGallery("alice", "库二");
        photo(g1.getId(), "photos/库一/a.jpg");
        photo(g2.getId(), "photos/库二/b.jpg");
        List<Photo> inG1 = photos.timelineFiltered(g1.getId(), null, null, null, null, null, null, null, null, null, 50, 0);
        List<Photo> inG2 = photos.timelineFiltered(g2.getId(), null, null, null, null, null, null, null, null, null, 50, 0);
        assertEquals(1, inG1.size());
        assertEquals("photos/库一/a.jpg", inG1.get(0).getObjectKey());
        assertEquals(1, inG2.size());
        assertEquals("photos/库二/b.jpg", inG2.get(0).getObjectKey());
        assertEquals(1, photos.datesFiltered(g1.getId(), null, null, null, null, null, null, null, null).size());
    }

    private void photo(String galleryId, String key) {
        Photo p = new Photo();
        p.setId(UUID.randomUUID().toString());
        p.setUserId("alice");
        p.setGalleryId(galleryId);
        p.setObjectKey(key);
        p.setTakenAt(LocalDateTime.now());
        p.setCreatedAt(LocalDateTime.now());
        photos.insert(p);
    }

    @Test
    @DisplayName("VC-19：timelineFiltered albumId 过滤——仅命中相册内照片")
    void timelineFilteredByAlbum() {
        Gallery g = newGallery("carol", "相册库");
        Photo p1 = newPhoto(g.getId(), "photos/相册库/1.jpg");
        Photo p2 = newPhoto(g.getId(), "photos/相册库/2.jpg");
        Album a = new Album();
        a.setId(java.util.UUID.randomUUID().toString());
        a.setUserId("carol");
        a.setName("A1");
        a.setCreatedAt(java.time.LocalDateTime.now());
        albums.insert(a);
        albums.insertPhoto(java.util.UUID.randomUUID().toString(), a.getId(), p1.getId());
        var inAlbum = photos.timelineFiltered(g.getId(), null, null, null, null, null, null, null, null, a.getId(), 50, 0);
        assertEquals(1, inAlbum.size());
        assertEquals(p1.getId(), inAlbum.get(0).getId());
        var bogus = photos.timelineFiltered(g.getId(), null, null, null, null, null, null, null, null, "nope", 50, 0);
        assertEquals(0, bogus.size());
    }

    private Photo newPhoto(String galleryId, String objectKey) {
        Photo p = new Photo();
        p.setId(UUID.randomUUID().toString());
        p.setUserId("carol");
        p.setGalleryId(galleryId);
        p.setObjectKey(objectKey);
        p.setFormat("jpg");
        p.setFileSize(123L);
        p.setTakenAt(LocalDateTime.now());
        p.setCreatedAt(LocalDateTime.now());
        photos.insert(p);
        return p;
    }
}
