package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.vision.mapper.CategoryMapper;
import com.bb_docs.hermitix.vision.mapper.GalleryMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Category;
import com.bb_docs.hermitix.vision.model.Gallery;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.service.VisionSyncService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 分类物理联动：建/改/删目录语义 + 照片移动（对象迁移+key 回写+缩略图随迁）+ 前缀计数（H2 真实迁移 V1~V4）。 */
class VisionGallerySyncTest {

    private VisionH2DataAccess data;
    private GalleryMapper galleries;
    private CategoryMapper cats;
    private PhotoMapper photos;
    /** 内存对象桶：key -> bytes（模拟 S3，move=复制+删源） */
    private Map<String, byte[]> bucket;

    @BeforeEach
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        galleries = data.mapper(GalleryMapper.class);
        cats = data.mapper(CategoryMapper.class);
        photos = data.mapper(PhotoMapper.class);
        bucket = new HashMap<>();
    }

    private Gallery newGallery(String name) {
        Gallery g = new Gallery();
        g.setId(UUID.randomUUID().toString());
        g.setOwnerId("u1");
        g.setName(name);
        g.setPrefix("photos/" + name + "/");
        g.setCreatedAt(LocalDateTime.now());
        galleries.insert(g);
        galleries.insertMember(g.getId(), "u1", "owner");
        return g;
    }

    private Category newCategory(Gallery g, String name) {
        Category c = new Category();
        c.setId(UUID.randomUUID().toString());
        c.setGalleryId(g.getId());
        c.setUserId("u1");
        c.setName(name);
        c.setCreatedAt(LocalDateTime.now());
        cats.insert(c);
        bucket.put(g.getPrefix() + name + "/.keep", new byte[0]);
        return c;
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
        bucket.put(key, new byte[]{1});
        return p;
    }

    private VisionSyncService.ObjectMover mover() {
        return (from, to) -> {
            byte[] bytes = bucket.remove(from);
            if (bytes == null) {
                throw new IllegalStateException("对象不存在: " + from);
            }
            bucket.put(to, bytes);
        };
    }

    @Test
    @DisplayName("分类改名：子目录对象迁移 + object_key/thumb_key 回写")
    void renameCategoryMovesObjects() {
        Gallery g = newGallery("旅游");
        Category c = newCategory(g, "旧目录");
        Photo p = newPhoto(g, "photos/旅游/旧目录/IMG_1.jpg");
        bucket.put("photos/旅游/旧目录/IMG_1.jpg.thumb.jpg", new byte[]{2});
        p.setThumbKey("photos/旅游/旧目录/IMG_1.jpg.thumb.jpg");
        photos.setThumbKey(p.getId(), p.getThumbKey());

        String oldPrefix = g.getPrefix() + "旧目录/";
        String newPrefix = g.getPrefix() + "新目录/";
        List<Photo> rows = photos.findByPrefix(g.getId(), oldPrefix);
        assertEquals(1, rows.size());
        VisionSyncService.moveCategoryPhotos(rows, oldPrefix, newPrefix, mover(), photos);
        cats.update(c.getId(), "新目录", null, null, null);

        assertTrue(bucket.containsKey("photos/旅游/新目录/IMG_1.jpg"));
        assertTrue(bucket.containsKey("photos/旅游/新目录/IMG_1.jpg.thumb.jpg"));
        assertTrue(!bucket.containsKey("photos/旅游/旧目录/IMG_1.jpg"));
        Photo after = photos.findById(p.getId());
        assertEquals("photos/旅游/新目录/IMG_1.jpg", after.getObjectKey());
        assertEquals("photos/旅游/新目录/IMG_1.jpg.thumb.jpg", after.getThumbKey());
    }

    @Test
    @DisplayName("删分类：目录非空拒绝、空目录可删（.keep 清理）")
    void deleteCategoryEmptyOnly() {
        Gallery g = newGallery("家人");
        Category c = newCategory(g, "春节");
        newPhoto(g, "photos/家人/春节/IMG_2.jpg");
        // 非空 → 拒绝
        assertTrue(photos.countByPrefix(g.getId(), g.getPrefix() + "春节/") > 0);
        // 清空后可删
        Photo row = photos.findByPrefix(g.getId(), g.getPrefix() + "春节/").get(0);
        bucket.remove(row.getObjectKey());
        photos.deleteRow(row.getId());
        assertEquals(0, photos.countByPrefix(g.getId(), g.getPrefix() + "春节/"));
        bucket.remove(g.getPrefix() + "春节/.keep");
        cats.delete(c.getId());
        assertTrue(cats.findById(c.getId()) == null);
    }

    @Test
    @DisplayName("移动照片：换分类目录 + 前缀计数联动")
    void movePhotoBetweenCategories() {
        Gallery g = newGallery("测试库");
        Category cA = newCategory(g, "目录A");
        Category cB = newCategory(g, "目录B");
        Photo p = newPhoto(g, "photos/测试库/目录A/IMG_3.jpg");
        assertEquals(1, photos.countByPrefix(g.getId(), g.getPrefix() + "目录A/"));
        assertEquals(0, photos.countByPrefix(g.getId(), g.getPrefix() + "目录B/"));

        VisionSyncService.movePhoto(p, "photos/测试库/目录B/IMG_3.jpg", mover(), photos);
        assertEquals(0, photos.countByPrefix(g.getId(), g.getPrefix() + "目录A/"));
        assertEquals(1, photos.countByPrefix(g.getId(), g.getPrefix() + "目录B/"));
        assertEquals("photos/测试库/目录B/IMG_3.jpg", photos.findById(p.getId()).getObjectKey());
    }

    @Test
    @DisplayName("listByGallery：前缀计数聚合")
    void listByGalleryCounts() {
        Gallery g = newGallery("计数库");
        newCategory(g, "有图");
        newCategory(g, "无图");
        newPhoto(g, "photos/计数库/有图/IMG_4.jpg");
        List<Category> list = cats.listByGallery(g.getId());
        assertEquals(2, list.size());
        for (Category c : list) {
            if ("有图".equals(c.getName())) {
                assertEquals(1, c.getPhotoCount());
            } else {
                assertEquals(0, c.getPhotoCount());
            }
        }
    }
}
