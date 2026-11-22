package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.vision.mapper.GalleryMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.TagMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Gallery;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.model.Tag;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 标签（v2，一图多标签）：图库私有 CRUD、同名幂等、多标签/移除、按标签筛选时间线（H2 真实迁移 V1~V4）。 */
class VisionTagTest {

    private VisionH2DataAccess data;
    private TagMapper tags;
    private PhotoMapper photos;

    @BeforeEach
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        tags = data.mapper(TagMapper.class);
        photos = data.mapper(PhotoMapper.class);
    }

    private Gallery newGallery(String name) {
        Gallery g = new Gallery();
        g.setId(UUID.randomUUID().toString());
        g.setOwnerId("u1");
        g.setName(name);
        g.setPrefix("photos/" + name + "/");
        g.setCreatedAt(LocalDateTime.now());
        data.mapper(GalleryMapper.class).insert(g);
        data.mapper(GalleryMapper.class).insertMember(g.getId(), "u1", "owner");
        return g;
    }

    private Photo newPhoto(Gallery g, String key) {
        Photo p = new Photo();
        p.setId(UUID.randomUUID().toString());
        p.setGalleryId(g.getId());
        p.setUserId("u1");
        p.setObjectKey(key);
        p.setTakenAt(LocalDateTime.now());
        p.setCreatedAt(LocalDateTime.now());
        photos.insert(p);
        return p;
    }

    private Tag findOrCreate(String galleryId, String name) {
        Tag found = tags.findByName(galleryId, name);
        if (found != null) {
            return found;
        }
        Tag t = new Tag();
        t.setId(UUID.randomUUID().toString());
        t.setGalleryId(galleryId);
        t.setName(name);
        t.setCreatedAt(LocalDateTime.now());
        tags.insert(t);
        return t;
    }

    @Test
    @DisplayName("图库私有：同名标签按图库隔离，跨库不串")
    void galleryScoped() {
        Gallery g1 = newGallery("库一");
        Gallery g2 = newGallery("库二");
        Tag t1 = findOrCreate(g1.getId(), "精华");
        Tag t2 = findOrCreate(g2.getId(), "精华");
        assertEquals(1, tags.listByGallery(g1.getId()).size());
        assertEquals(1, tags.listByGallery(g2.getId()).size());
        assertTrue(t1.getId() != t2.getId() && !t1.getId().equals(t2.getId()));
    }

    @Test
    @DisplayName("同名创建幂等：findOrCreate 返回同一行")
    void sameNameIdempotent() {
        Gallery g = newGallery("幂等库");
        Tag a = findOrCreate(g.getId(), "旅行");
        Tag b = findOrCreate(g.getId(), "旅行");
        assertEquals(a.getId(), b.getId());
        assertEquals(1, tags.listByGallery(g.getId()).size());
    }

    @Test
    @DisplayName("一图多标签：打标/移除/按标签筛选时间线")
    void multiTagPerPhoto() {
        Gallery g = newGallery("标签库");
        Photo p1 = newPhoto(g, "photos/标签库/IMG_1.jpg");
        Photo p2 = newPhoto(g, "photos/标签库/IMG_2.jpg");
        Tag sunset = findOrCreate(g.getId(), "日落");
        Tag family = findOrCreate(g.getId(), "家人");

        tags.link(p1.getId(), sunset.getId());
        tags.link(p1.getId(), family.getId());
        tags.link(p2.getId(), family.getId());

        assertEquals(2, tags.listByPhoto(p1.getId()).size());
        assertEquals(1, tags.listByPhoto(p2.getId()).size());

        // 按标签筛选
        assertEquals(1, photos.timelineFiltered(g.getId(), null, null, null, null, null, null, null, sunset.getId(), null, 50, 0).size());
        assertEquals(2, photos.timelineFiltered(g.getId(), null, null, null, null, null, null, null, family.getId(), null, 50, 0).size());
        assertEquals(1, photos.datesFiltered(g.getId(), null, null, null, null, null, null, family.getId(), null).size());  // 两图同为今天，DISTINCT 日期=1

        // 计数聚合
        List<Tag> all = tags.listByGallery(g.getId());
        for (Tag t : all) {
            if ("日落".equals(t.getName())) {
                assertEquals(1, t.getPhotoCount());
            } else {
                assertEquals(2, t.getPhotoCount());
            }
        }

        // 移除单标签
        tags.unlink(p1.getId(), family.getId());
        assertEquals(1, tags.listByPhoto(p1.getId()).size());
        assertEquals(1, photos.timelineFiltered(g.getId(), null, null, null, null, null, null, null, family.getId(), null, 50, 0).size());
    }

    @Test
    @DisplayName("删标签：解绑全部照片归属")
    void deleteTagUnlinks() {
        Gallery g = newGallery("删除库");
        Photo p = newPhoto(g, "photos/删除库/IMG_3.jpg");
        Tag t = findOrCreate(g.getId(), "待删");
        tags.link(p.getId(), t.getId());
        assertEquals(1, tags.listByPhoto(p.getId()).size());
        tags.deletePhotoLinks(t.getId());
        tags.delete(t.getId());
        assertTrue(tags.listByPhoto(p.getId()).isEmpty());
        assertNull(tags.findById(t.getId()));
    }
}
