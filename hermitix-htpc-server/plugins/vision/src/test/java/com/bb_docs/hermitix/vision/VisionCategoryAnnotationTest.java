package com.bb_docs.hermitix.vision;

import com.bb_docs.hermitix.vision.mapper.AnnotationMapper;
import com.bb_docs.hermitix.vision.mapper.CategoryMapper;
import com.bb_docs.hermitix.vision.mapper.PhotoMapper;
import com.bb_docs.hermitix.vision.mapper.VisionMappers;
import com.bb_docs.hermitix.vision.model.Annotation;
import com.bb_docs.hermitix.vision.model.Category;
import com.bb_docs.hermitix.vision.model.Photo;
import com.bb_docs.hermitix.vision.service.VisionConfig;
import com.bb_docs.hermitix.vision.service.VisionScanService;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.io.ByteArrayInputStream;
import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** VI-5/6/9：分类 CRUD+幂等标记、批注 CRUD+区域往返、时间线组合筛选（H2 真实迁移 V1+V2）。 */
class VisionCategoryAnnotationTest {

    private VisionH2DataAccess data;
    private PhotoMapper photos;
    private CategoryMapper cats;
    private AnnotationMapper annos;
    private String p1;
    private String p2;

    @BeforeEach
    void setUp() {
        data = VisionH2DataAccess.start();
        data.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data.registerMappers(VisionMappers.all());
        VisionScanService scan = new VisionScanService(VisionConfig.empty(), data,
                (prefix, limit) -> VisionScanServiceTest.objects(
                        "photos/IMG_0001.jpg",
                        "photos/IMG_0002.png"),
                key -> new ByteArrayInputStream(new byte[0]));
        scan.scan(null, "u1");
        photos = data.mapper(PhotoMapper.class);
        cats = data.mapper(CategoryMapper.class);
        annos = data.mapper(AnnotationMapper.class);
        List<Photo> all = photos.timeline(gid(), null, 10, 0);
        p1 = all.stream().filter(p -> "jpg".equals(p.getFormat())).findFirst().orElseThrow().getId();
        p2 = all.stream().filter(p -> "png".equals(p.getFormat())).findFirst().orElseThrow().getId();
    }

    private Category newCategory(String name, String color) {
        Category cat = new Category();
        cat.setId(UUID.randomUUID().toString());
        cat.setUserId("u1");
        cat.setName(name);
        cat.setColor(color);
        cat.setCreatedAt(LocalDateTime.now());
        cats.insert(cat);
        return cat;
    }

    @Test
    @DisplayName("分类 CRUD：创建/列表计数/更新/删除解绑")
    void categoryLifecycle() {
        Category cat = newCategory("素材", "#4f8cff");
        // 自审：setup 用根级键（无子目录）→ 无自动分类；自动归分类行为由 scanLinksByDirectory 专项覆盖
        assertEquals(1, cats.listByUser("u1").size());
        assertEquals(0, byCatName("素材").getPhotoCount());
        assertEquals("#4f8cff", byCatName("素材").getColor());

        cats.insertPhotoLink(UUID.randomUUID().toString(), cat.getId(), p1);
        assertEquals(1, byCatName("素材").getPhotoCount());

        cats.update(cat.getId(), "精选", "#41ba41", null, null);
        Category updated = cats.findById(cat.getId());
        assertEquals("精选", updated.getName());
        assertEquals("#41ba41", updated.getColor());

        cats.deletePhotoLinks(cat.getId());
        cats.delete(cat.getId());
        assertNull(cats.findById(cat.getId()));
        assertTrue(cats.listByPhoto(p1).isEmpty(), "删除分类须解绑归属");
    }

    @Test
    @DisplayName("一键标记：批量归属幂等（重复标记不重复不报错）、单张取消")
    void markIsIdempotent() {
        Category cat = newCategory("素材", null);
        // 第一轮：p1+p2 标记
        List<String> first = List.of(p1, p2);
        List<String> existing1 = cats.existingPhotoIds(cat.getId(), first);
        assertEquals(0, existing1.size());
        for (String pid : first) {
            cats.insertPhotoLink(UUID.randomUUID().toString(), cat.getId(), pid);
        }
        assertEquals(2, cats.listByPhoto(p1).size() + cats.listByPhoto(p2).size());
        // 第二轮：同批再标记 → existing 判重后不插新行
        List<String> existing2 = cats.existingPhotoIds(cat.getId(), first);
        assertEquals(2, existing2.size(), "重复标记应被判重拦下");
        for (String pid : first) {
            if (!existing2.contains(pid)) {
                cats.insertPhotoLink(UUID.randomUUID().toString(), cat.getId(), pid);
            }
        }
        long total = byCatName("素材").getPhotoCount();
        assertEquals(2, total, "幂等：总数不变");
        // 单张取消
        cats.deletePhotoLink(cat.getId(), p1);
        assertTrue(cats.listByPhoto(p1).isEmpty());
        assertEquals(1, cats.listByPhoto(p2).size());
    }

    @Test
    @DisplayName("批注：区域归一化往返一致、整图批注区域为空、改正文、删除")
    void annotationLifecycle() {
        Annotation a = new Annotation();
        a.setId(UUID.randomUUID().toString());
        a.setPhotoId(p1);
        a.setUserId("u1");
        a.setBody("这里要裁掉");
        a.setRegionX(0.1f);
        a.setRegionY(0.2f);
        a.setRegionW(0.3f);
        a.setRegionH(0.4f);
        LocalDateTime now = LocalDateTime.now();
        a.setCreatedAt(now);
        a.setUpdatedAt(now);
        annos.insert(a);

        List<Annotation> roundtrip = annos.listByPhoto(p1);
        assertEquals(1, roundtrip.size());
        Annotation got = roundtrip.get(0);
        assertEquals("这里要裁掉", got.getBody());
        assertEquals(0.1f, got.getRegionX(), 1e-6);
        assertEquals(0.2f, got.getRegionY(), 1e-6);
        assertEquals(0.3f, got.getRegionW(), 1e-6);
        assertEquals(0.4f, got.getRegionH(), 1e-6);
        assertNotNull2(got.getUpdatedAt());

        annos.updateBody(a.getId(), "改成配色参考");
        assertEquals("改成配色参考", annos.findById(a.getId()).getBody());

        // 整图批注（区域全空）
        Annotation whole = new Annotation();
        whole.setId(UUID.randomUUID().toString());
        whole.setPhotoId(p1);
        whole.setUserId("u1");
        whole.setBody("整图说明");
        whole.setCreatedAt(LocalDateTime.now());
        whole.setUpdatedAt(LocalDateTime.now());
        annos.insert(whole);
        List<Annotation> two = annos.listByPhoto(p1);
        assertEquals(2, two.size());
        assertNull(two.get(1).getRegionX(), "整图批注区域应为空");

        annos.delete(a.getId());
        annos.delete(whole.getId());
        assertTrue(annos.listByPhoto(p1).isEmpty());
    }

    private static void assertNotNull2(Object v) {
        if (v == null) {
            throw new AssertionError("expected non-null");
        }
    }

    @Test
    @DisplayName("时间线组合筛选：分类/未分类/格式/关键词/时间范围")
    void timelineFilters() {
        Category cat = newCategory("素材", null);
        cats.insertPhotoLink(UUID.randomUUID().toString(), cat.getId(), p1);

        // 分类过滤：只回 p1
        List<Photo> byCat = photos.timelineFiltered(gid(), null, cat.getId(), null, null, null, null, null, null, null, 10, 0);
        assertEquals(1, byCat.size());
        assertEquals(p1, byCat.get(0).getId());

        // 未分类过滤：只回 p2
        List<Photo> uncategorized = photos.timelineFiltered(gid(), null, null, true, null, null, null, null, null, null, 10, 0);
        assertEquals(1, uncategorized.size());
        assertEquals(p2, uncategorized.get(0).getId());

        // 分类+未分类 同时给 → 语义矛盾，应为空
        List<Photo> contradiction = photos.timelineFiltered(gid(), null, cat.getId(), true, null, null, null, null, null, null, 10, 0);
        assertEquals(0, contradiction.size());

        // 格式过滤
        List<Photo> byFormat = photos.timelineFiltered(gid(), null, null, null, null, null, "png", null, null, null, 10, 0);
        assertEquals(1, byFormat.size());
        assertEquals(p2, byFormat.get(0).getId());

        // 文件名关键词（object_key LIKE）
        List<Photo> byQ = photos.timelineFiltered(gid(), null, null, null, null, null, null, "0002", null, null, 10, 0);
        assertEquals(1, byQ.size());
        assertEquals(p2, byQ.get(0).getId());

        // 时间范围：两端都取到 → 全量；起点抬一天 → 空
        String date = photos.timeline(gid(), null, 10, 0).get(0).getTakenAt().toLocalDate().toString();
        List<Photo> inRange = photos.timelineFiltered(gid(), null, null, null, date, date, null, null, null, null, 10, 0);
        assertEquals(2, inRange.size());
        List<Photo> afterAll = photos.timelineFiltered(gid(), null, null, null, "2999-01-01", null, null, null, null, null, 10, 0);
        assertEquals(0, afterAll.size());

        // 筛选条件下的日期清单与网格一致
        List<String> dates = photos.datesFiltered(gid(), cat.getId(), null, null, null, null, null, null, null);
        assertEquals(1, dates.size());
    }

    /** 自审：扫描自动归分类（前缀即归属）——子目录照片入库即链接到同名目录分类。 */
    @Test
    @DisplayName("扫描将子目录照片自动链接到目录分类（物理联动）")
    void scanLinksByDirectory() {
        VisionH2DataAccess data2 = VisionH2DataAccess.start();
        data2.migrate(List.of(VisionH2DataAccess.MIGRATION_LOCATION), VisionH2DataAccess.HISTORY_TABLE);
        data2.registerMappers(VisionMappers.all());
        VisionScanService scan = new VisionScanService(VisionConfig.empty(), data2,
                (prefix, limit) -> VisionScanServiceTest.objects(
                        "photos/2026/05/IMG_0001.jpg"),
                key -> new ByteArrayInputStream(new byte[0]));
        scan.scan(null, "u1");
        PhotoMapper photos2 = data2.mapper(PhotoMapper.class);
        CategoryMapper cats2 = data2.mapper(CategoryMapper.class);
        String gid2 = data2.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class).findDefault("u1").getId();
        List<Photo> rows = photos2.timeline(gid2, null, 10, 0);
        assertEquals(1, rows.size());
        // 自动建分类 + 自动链接（此前只建分类不插链接——空壳分类）
        Category auto = cats2.findByName(gid2, "2026");
        assertNotNull(auto, "子目录应自动建分类");
        List<Category> byPhoto = cats2.listByPhoto(rows.get(0).getId());
        assertEquals(1, byPhoto.size(), "照片应自动链接到目录分类");
        assertEquals(auto.getId(), byPhoto.get(0).getId());
        // 分类筛选命中（此前不命中）
        List<Photo> byCat = photos2.timelineFiltered(gid2, null, auto.getId(), null, null, null, null, null, null, null, 10, 0);
        assertEquals(1, byCat.size());
    }

    /** v2：扫描自动创建的默认图库 id（图库作用域查询用） */
    private String gid() {
        return data.mapper(com.bb_docs.hermitix.vision.mapper.GalleryMapper.class).findDefault("u1").getId();
    }

    /** v2：按名取分类（扫描自动建的「2026」会混入列表，get(0) 语义失效） */
    private Category byCatName(String name) {
        return cats.listByUser("u1").stream().filter(c -> name.equals(c.getName())).findFirst().orElseThrow();
    }
}
